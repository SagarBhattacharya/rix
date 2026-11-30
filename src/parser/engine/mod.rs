pub mod recovery;
pub mod shared;
pub(crate) mod cursor;

#[cfg(test)]
mod tests;

use crate::diagnostics::{DiagBag, ParseError};
use crate::parser::engine::recovery::{RecoveryMode, should_consume};
use crate::parser::frontend::ast::{
	AstRepo, ExprId, ExprKind, ItemId, ItemKind, PatternId, PatternKind, Span, StmtId, StmtKind,
	Symbol,
};
use crate::parser::frontend::lexer::Token;
use cursor::{Cursor, SpannedToken};
use lasso::Rodeo;
use logos::Logos;
use std::cell::Cell;

#[derive(Debug)]
pub struct Parser<'src, 'a> {
	pub(crate) ast: &'a mut AstRepo,
	pub(crate) interner: &'a mut Rodeo,
	pub(crate) diag: &'a mut DiagBag,

	cursor: Cursor<'src>,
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
			ast, interner, diag,
			cursor: Cursor::new(src, base_offset, tokens),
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
			steps <= self.cursor.token_count() * 16,
			"parser exceeded step budget at token index {} ({:?})",
			self.cursor.position(),
			self.cursor.current()
		);

		self.steps.set(steps);
		self.cursor.current()
	}

	#[inline]
	pub(crate) fn peek(&self, offset: usize) -> Token {
		self.cursor.peek(offset)
	}

	#[inline]
	pub(crate) fn at(&self, kind: Token) -> bool {
		self.curr() == kind
	}

	#[inline]
	pub(crate) fn position(&self) -> usize {
		self.cursor.position()
	}

	#[inline]
	pub(crate) fn span(&self) -> Span {
		self.cursor.span()
	}

	#[inline]
	pub(crate) fn prev_span(&self) -> Span {
		self.cursor.prev_span()
	}

	#[inline]
	pub(crate) fn slice(&self, span: Span) -> &'src str {
		self.cursor.slice(span)
	}

	#[inline]
	pub(crate) fn bump(&mut self) -> SpannedToken {
		self.cursor.bump()
	}

	#[inline]
	pub(crate) fn eat(&mut self, expected: Token) -> bool {
		self.cursor.eat(expected)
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

	/// Advances until a synchronization token or EOF is reached.
	///
	/// Synchronization tokens are preserved unless the recovery mode
	/// explicitly requests consuming a semicolon.
	pub(crate) fn advance_until(
		&mut self,
		stop_tokens: &[Token],
		mode: RecoveryMode,
	) {
		while !self.at(Token::Eof) {
			let token = self.curr();

			if stop_tokens.contains(&token) {
				if should_consume(token, mode) {
					self.bump();
				}
				return;
			}

			self.bump();
		}
	}

	/// Synchronizes after a parse error.
	///
	/// If parsing failed without consuming input, one token is consumed
	/// to guarantee progress in the enclosing parsing loop.
	pub(crate) fn recover_from(
		&mut self,
		start_pos: usize,
		stop_tokens: &[Token],
		mode: RecoveryMode,
	) {
		self.advance_until(stop_tokens, mode);

		if self.cursor.position() == start_pos && !self.at(Token::Eof) {
			self.bump();
		}
	}
}
