pub mod expr;
pub mod item;
pub mod patt;
pub mod stmt;

use crate::ast::{Program, Span};
use crate::lexer::Token;
use logos::Logos;

pub(crate) enum Literal {
	Int(i64),
	Float(f64),
	Bool(bool),
	Str(String),
}

pub(crate) enum IdentHead<T, F> {
	Plain {
		name: String,
		span: Span,
	},
	Struct {
		name: String,
		fields: Vec<F>,
		end: usize,
	},
	EnumUnit {
		enum_name: String,
		variant: String,
		end: usize,
	},
	EnumTuple {
		enum_name: String,
		variant: String,
		items: Vec<T>,
		end: usize,
	},
	EnumStruct {
		enum_name: String,
		variant: String,
		fields: Vec<F>,
		end: usize,
	},
}

#[derive(Debug, Clone)]
pub struct SpannedToken {
	pub kind: Token,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ParseError {
	pub message: String,
	pub span: Span,
}

#[derive(Debug)]
pub struct Parser<'src> {
	pub(crate) src: &'src str,
	tokens: Vec<SpannedToken>,
	pos: usize,
	pub(crate) allow_struct_init: bool,
	pub errors: Vec<ParseError>,
}

impl<'src> Parser<'src> {
	pub fn from_source(src: &'src str) -> Self {
		let mut tokens = Vec::new();
		let mut errors = Vec::new();

		for (tok, span) in Token::lexer(src).spanned() {
			match tok {
				Ok(kind) => tokens.push(SpannedToken { kind, span }),
				Err(()) => errors.push(ParseError {
					message: format!("unexpected token `{}`", &src[span.clone()]),
					span,
				}),
			}
		}

		let eof = src.len();
		tokens.push(SpannedToken {
			kind: Token::Eof,
			span: eof..eof,
		});

		Self {
			src,
			tokens,
			pos: 0,
			allow_struct_init: true,
			errors,
		}
	}

	#[inline]
	pub(crate) fn curr(&self) -> Token {
		self.tokens[self.pos].kind
	}

	#[inline]
	pub(crate) fn peek(&self, offset: usize) -> Token {
		self.tokens
			.get(self.pos + offset)
			.map(|t| t.kind)
			.unwrap_or(Token::Eof)
	}

	#[inline]
	pub(crate) fn at(&self, kind: Token) -> bool {
		self.curr() == kind
	}

	#[inline]
	pub(crate) fn span(&self) -> Span {
		self.tokens[self.pos].span.clone()
	}

	#[inline]
	pub(crate) fn prev_span(&self) -> Span {
		if self.pos > 0 {
			self.tokens[self.pos - 1].span.clone()
		} else {
			0..0
		}
	}

	#[inline]
	pub(crate) fn slice(&self, span: &Span) -> &'src str {
		&self.src[span.clone()]
	}

	pub(crate) fn bump(&mut self) -> SpannedToken {
		let tok = self.tokens[self.pos].clone();
		if tok.kind != Token::Eof {
			self.pos += 1;
		}
		tok
	}

	pub(crate) fn eat(&mut self, expected: Token) -> bool {
		if self.curr() == expected {
			self.bump();
			true
		} else {
			false
		}
	}

	pub(crate) fn expect(&mut self, expected: Token, msg: &str) -> Result<SpannedToken, ()> {
		if self.curr() == expected {
			Ok(self.bump())
		} else {
			self.error_here(msg);
			Err(())
		}
	}

	pub(crate) fn expect_ident(&mut self, msg: &str) -> Result<(String, Span), ()> {
		if self.curr() == Token::Ident {
			let tok = self.bump();
			Ok((self.slice(&tok.span).to_string(), tok.span))
		} else {
			self.error_here(msg);
			Err(())
		}
	}

	pub(crate) fn error_here(&mut self, msg: impl Into<String>) {
		self.errors.push(ParseError {
			message: msg.into(),
			span: self.span(),
		});
	}

	/// Skip tokens until the next safe statement or top-level boundary.
	pub(crate) fn synchronize(&mut self) {
		while !self.at(Token::Eof) {
			if self.eat(Token::Semi) {
				return;
			}
			match self.curr() {
				Token::RBrace
				| Token::Var
				| Token::Final
				| Token::Fn
				| Token::Struct
				| Token::Enum
				| Token::Trait
				| Token::Impl
				| Token::While
				| Token::For
				| Token::Return => return,
				_ => {
					self.bump();
				}
			}
		}
	}

	/// Attempts to consume a primitive literal without emitting an error on mismatch.
	pub(crate) fn try_parse_literal(&mut self) -> Option<(Literal, Span)> {
		let lit = match self.curr() {
			Token::Int(v) => Literal::Int(v),
			Token::Float(v) => Literal::Float(v),
			Token::True => Literal::Bool(true),
			Token::False => Literal::Bool(false),
			Token::Str => {
				let raw = self.slice(&self.span());
				Literal::Str(unescape_literal(&raw[1..raw.len() - 1]))
			}
			_ => return None,
		};
		let tok = self.bump();
		Some((lit, tok.span))
	}

	/// Parses comma-separated items with optional trailing comma until `terminator`,
	/// consuming `terminator` and returning `(items, end_byte_offset)`.
	pub(crate) fn parse_delimited<T, F>(
		&mut self,
		terminator: Token,
		close_msg: &str,
		mut parse_item: F,
	) -> Result<(Vec<T>, usize), ()>
	where
		F: FnMut(&mut Self) -> Result<T, ()>,
	{
		let mut items = Vec::new();
		if !self.at(terminator) {
			loop {
				items.push(parse_item(self)?);
				if !self.eat(Token::Comma) || self.at(terminator) {
					break;
				}
			}
		}
		let close = self.expect(terminator, close_msg)?;
		Ok((items, close.span.end))
	}

	/// Parses `Ident`, `Ident { ... }`, `Ident::Variant`, `Ident::Variant(...)`,
	/// or `Ident::Variant { ... }` for both patterns and expressions.
	pub(crate) fn parse_ident_head<T, F, PT, PF>(
		&mut self,
		allow_struct: bool,
		parse_item: PT,
		parse_field: PF,
	) -> Result<IdentHead<T, F>, ()>
	where
		PT: FnMut(&mut Self) -> Result<T, ()>,
		PF: FnMut(&mut Self) -> Result<F, ()>,
	{
		let (name, span) = self.expect_ident("expected identifier")?;

		if self.eat(Token::ColonColon) {
			let (variant, var_span) = self.expect_ident("expected variant name after `::`")?;

			if self.eat(Token::LParen) {
				let (items, end) =
					self.parse_delimited(Token::RParen, "expected `)` after arguments", parse_item)?;
				return Ok(IdentHead::EnumTuple {
					enum_name: name,
					variant,
					items,
					end,
				});
			}

			if self.eat(Token::LBrace) {
				let (fields, end) =
					self.parse_delimited(Token::RBrace, "expected `}` after fields", parse_field)?;
				return Ok(IdentHead::EnumStruct {
					enum_name: name,
					variant,
					fields,
					end,
				});
			}

			return Ok(IdentHead::EnumUnit {
				enum_name: name,
				variant,
				end: var_span.end,
			});
		}

		if allow_struct && self.eat(Token::LBrace) {
			let (fields, end) =
				self.parse_delimited(Token::RBrace, "expected `}` after struct fields", parse_field)?;
			return Ok(IdentHead::Struct { name, fields, end });
		}

		Ok(IdentHead::Plain { name, span })
	}
}

pub(crate) fn unescape_literal(s: &str) -> String {
	let mut out = String::with_capacity(s.len());
	let mut chars = s.chars();
	while let Some(c) = chars.next() {
		if c == '\\' {
			match chars.next() {
				Some('n') => out.push('\n'),
				Some('r') => out.push('\r'),
				Some('t') => out.push('\t'),
				Some('\\') => out.push('\\'),
				Some('"') => out.push('"'),
				Some('$') => out.push('$'),
				Some('0') => out.push('\0'),
				Some(other) => {
					out.push('\\');
					out.push(other);
				}
				None => out.push('\\'),
			}
		} else {
			out.push(c);
		}
	}
	out
}

#[cfg(test)]
pub(crate) mod test_util {
	use super::*;

	pub fn assert_no_errors(parser: &Parser<'_>) {
		assert!(
			parser.errors.is_empty(),
			"expected no parse errors, got: {:#?}",
			parser.errors
		);
	}

	pub fn assert_has_errors(parser: &Parser<'_>) {
		assert!(
			!parser.errors.is_empty(),
			"expected parse errors, but parsing succeeded"
		);
	}
}