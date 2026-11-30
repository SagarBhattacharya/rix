pub mod recovery;
pub mod shared;

#[cfg(test)]
mod tests;

use crate::diagnostics::{DiagBag, ParseError};
use crate::parser::ast::{
	AstRepo, ExprId, ExprKind, ItemId, ItemKind,
	PatternId, PatternKind, Span, StmtId, StmtKind,
	Symbol,
};
use crate::parser::lexer::Token;
use logos::Logos;
use recovery::TokenSet;
use std::cell::Cell;
use lasso::Rodeo;

#[derive(Debug, Clone, Copy)]
pub struct SpannedToken {
	pub kind: Token,
	pub span: Span,
}

#[derive(Debug)]
pub struct Parser<'src, 'a> {
	pub(crate) src: &'src str,
	pub(crate) ast: &'a mut AstRepo,
	pub(crate) interner: &'a mut Rodeo,
	pub(crate) diag: &'a mut DiagBag,
	pub(crate) base_offset: u32,
	pub(crate) tokens: Vec<SpannedToken>,
	pub(crate) pos: usize,
	steps: Cell<usize>,
}

impl<'src, 'a> Parser<'src, 'a> {
	pub fn from_source(
		src: &'src str,
		ast: &'a mut AstRepo,
		interner: &'a mut Rodeo,
		diag: &'a mut DiagBag,
	) -> Self {
		Self::with_offset(src, 0, ast, interner, diag)
	}

	pub fn with_offset(
		src: &'src str,
		base_offset: u32,
		ast: &'a mut AstRepo,
		interner: &'a mut Rodeo,
		diag: &'a mut DiagBag,
	) -> Self {
		let mut tokens = Vec::new();

		for (tok, raw_span) in Token::lexer(src).spanned() {
			let span = Span::new(
				raw_span.start as u32 + base_offset,
				raw_span.end as u32 + base_offset,
			);
			match tok {
				Ok(kind) => tokens.push(SpannedToken { kind, span }),
				Err(()) => diag.emit(ParseError::UnexpectedToken {
					raw: src[raw_span].to_string(),
					span,
				}),
			}
		}

		let eof = src.len() as u32 + base_offset;
		tokens.push(SpannedToken {
			kind: Token::Eof,
			span: Span::new(eof, eof),
		});

		Self {
			src,
			ast,
			interner,
			diag,
			base_offset,
			tokens,
			pos: 0,
			steps: Cell::new(0),
		}
	}

	#[inline]
	pub(crate) fn intern(&mut self, text: impl AsRef<str>) -> Symbol {
		self.interner.get_or_intern(text)
	}

	#[inline]
	pub(crate) fn alloc_item(&mut self, is_pub: bool, kind: ItemKind, span: Span) -> ItemId {
		self.ast.alloc_item(is_pub, kind, span)
	}

	#[inline]
	pub(crate) fn alloc_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
		self.ast.alloc_stmt(kind, span)
	}

	#[inline]
	pub(crate) fn alloc_expr(&mut self, kind: ExprKind, span: Span) -> ExprId {
		self.ast.alloc_expr(kind, span)
	}

	#[inline]
	pub(crate) fn alloc_pattern(&mut self, kind: PatternKind, span: Span) -> PatternId {
		self.ast.alloc_pattern(kind, span)
	}

	#[inline]
	pub(crate) fn curr(&self) -> Token {
		let steps = self.steps.get() + 1;
		assert!(
			steps <= self.tokens.len() * 16,
			"parser exceeded step budget at token index {} ({:?})",
			self.pos,
			self.tokens[self.pos].kind
		);
		self.steps.set(steps);
		self.tokens[self.pos].kind
	}

	#[inline]
	pub(crate) fn at(&self, kind: Token) -> bool {
		self.curr() == kind
	}

	#[inline]
	pub(crate) fn span(&self) -> Span {
		self.tokens[self.pos].span
	}

	#[inline]
	pub(crate) fn prev_span(&self) -> Span {
		if self.pos > 0 {
			self.tokens[self.pos - 1].span
		} else {
			Span::new(self.base_offset, self.base_offset)
		}
	}

	#[inline]
	pub(crate) fn slice(&self, span: Span) -> &'src str {
		let start = (span.start - self.base_offset) as usize;
		let end = (span.end - self.base_offset) as usize;
		&self.src[start..end]
	}

	#[inline]
	pub(crate) fn bump(&mut self) -> SpannedToken {
		let tok = self.tokens[self.pos];
		if tok.kind != Token::Eof {
			self.pos += 1;
		}
		tok
	}

	#[inline]
	pub(crate) fn eat(&mut self, expected: Token) -> bool {
		if self.at(expected) {
			self.bump();
			true
		} else {
			false
		}
	}

	pub(crate) fn expect(
		&mut self,
		expected: Token,
		message: &'static str,
	) -> Result<SpannedToken, ()> {
		if self.at(expected) {
			Ok(self.bump())
		} else {
			self.error_here(message);
			Err(())
		}
	}

	pub(crate) fn expect_ident(&mut self, message: &'static str) -> Result<(Symbol, Span), ()> {
		let tok = self.expect(Token::Ident, message)?;
		let sym = self.intern(self.slice(tok.span));
		Ok((sym, tok.span))
	}

	pub(crate) fn error_here(&mut self, message: &'static str) {
		self.error_at(message, self.span());
	}

	pub(crate) fn error_at(&mut self, message: &'static str, span: Span) {
		self.diag.emit(ParseError::ExpectedSyntax { message, span });
	}

	/// Advances until any token in `stop_set` or `Eof` is reached.
	/// If `consume_semi` is true and `Token::Semi` is hit, consumes it.
	pub(crate) fn advance_until(&mut self, stop_set: TokenSet, consume_semi: bool) {
		while !self.at(Token::Eof) {
			if consume_semi && self.eat(Token::Semi) {
				return;
			}
			if stop_set.contains(self.curr().kind()) {
				return;
			}
			self.bump();
		}
	}

	/// Synchronizes after a parse error and guarantees at least one token is consumed
	/// when stuck at `start_pos`.
	pub(crate) fn recover_from(&mut self, start_pos: usize, stop_set: TokenSet, consume_semi: bool) {
		self.advance_until(stop_set, consume_semi);
		if self.pos == start_pos && !self.at(Token::Eof) {
			self.bump();
		}
	}
}
