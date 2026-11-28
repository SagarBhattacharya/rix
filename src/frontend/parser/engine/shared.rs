use super::Parser;
use crate::frontend::ast::{Span, Symbol, TypeAnn, TypeAnnKind};
use crate::frontend::lexer::Token;

pub(crate) enum Literal {
	Int(i64),
	Float(f64),
	Bool(bool),
	Str(String),
}

pub(crate) enum IdentHead<T, F> {
	Plain {
		name: Symbol,
		span: Span,
	},
	Struct {
		name: Symbol,
		fields: Vec<F>,
		end: u32,
	},
	EnumUnit {
		enum_name: Symbol,
		variant: Symbol,
		end: u32,
	},
	EnumTuple {
		enum_name: Symbol,
		variant: Symbol,
		items: Vec<T>,
		end: u32,
	},
	EnumStruct {
		enum_name: Symbol,
		variant: Symbol,
		fields: Vec<F>,
		end: u32,
	},
}

impl Parser<'_, '_> {
	/// Attempts to consume a primitive literal (`INT | FLOAT | BOOL | STR`).
	pub(crate) fn try_parse_literal(&mut self) -> Option<(Literal, Span)> {
		let lit = match self.curr() {
			Token::Int(v) => Literal::Int(v),
			Token::Float(v) => Literal::Float(v),
			Token::True => Literal::Bool(true),
			Token::False => Literal::Bool(false),
			Token::Str => {
				let raw = self.slice(self.span());
				Literal::Str(unescape_literal(&raw[1..raw.len() - 1]))
			}
			_ => return None,
		};
		let tok = self.bump();
		Some((lit, tok.span))
	}

	/// Parses comma-separated items with optional trailing comma until `terminator`:
	/// `ItemList = [ Item { "," Item } [ "," ] ] terminator`
	pub(crate) fn parse_delimited<T, F>(
		&mut self,
		terminator: Token,
		close_msg: &'static str,
		mut parse_item: F,
	) -> Result<(Vec<T>, u32), ()>
	where
		F: FnMut(&mut Self) -> Result<T, ()>,
	{
		let mut items = Vec::new();
		while !self.at(terminator) {
			items.push(parse_item(self)?);
			if !self.eat(Token::Comma) {
				break;
			}
		}
		let close = self.expect(terminator, close_msg)?;
		Ok((items, close.span.end))
	}

	/// Parses `IDENT`, `IDENT { ... }`, or `IDENT "::" IDENT [ "(" ... ")" | "{" ... "}" ]`
	/// for both patterns and expressions.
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
			return self.parse_enum_head(name, parse_item, parse_field);
		}

		if allow_struct && self.eat(Token::LBrace) {
			let (fields, end) = self.parse_delimited(
				Token::RBrace,
				"expected `}` after struct fields",
				parse_field,
			)?;
			return Ok(IdentHead::Struct { name, fields, end });
		}

		Ok(IdentHead::Plain { name, span })
	}

	fn parse_enum_head<T, F, PT, PF>(
		&mut self,
		enum_name: Symbol,
		parse_item: PT,
		parse_field: PF,
	) -> Result<IdentHead<T, F>, ()>
	where
		PT: FnMut(&mut Self) -> Result<T, ()>,
		PF: FnMut(&mut Self) -> Result<F, ()>,
	{
		let (variant, var_span) = self.expect_ident("expected variant name after `::`")?;

		if self.eat(Token::LParen) {
			let (items, end) =
				self.parse_delimited(Token::RParen, "expected `)` after arguments", parse_item)?;
			return Ok(IdentHead::EnumTuple {
				enum_name,
				variant,
				items,
				end,
			});
		}

		if self.eat(Token::LBrace) {
			let (fields, end) =
				self.parse_delimited(Token::RBrace, "expected `}` after fields", parse_field)?;
			return Ok(IdentHead::EnumStruct {
				enum_name,
				variant,
				fields,
				end,
			});
		}

		Ok(IdentHead::EnumUnit {
			enum_name,
			variant,
			end: var_span.end,
		})
	}

	/// `Type = IDENT [ "[" TypeList "]" ] { "?" } ;`
	pub(crate) fn parse_type_ann(&mut self) -> Result<TypeAnn, ()> {
		let (name, name_span) = self.expect_ident("expected type name")?;
		let (args, base_end) = if self.eat(Token::LBracket) {
			self.parse_delimited(
				Token::RBracket,
				"expected `]` after type arguments",
				Self::parse_type_ann,
			)?
		} else {
			(Vec::new(), name_span.end)
		};

		let mut ty = TypeAnn {
			kind: TypeAnnKind::Named { name, args },
			span: Span::new(name_span.start, base_end),
		};

		while self.eat(Token::Question) {
			let span = ty.span.merge(self.prev_span());
			ty = TypeAnn {
				kind: TypeAnnKind::Optional(Box::new(ty)),
				span,
			};
		}

		Ok(ty)
	}
}

pub(crate) fn unescape_literal(s: &str) -> String {
	let mut out = String::with_capacity(s.len());
	let mut chars = s.chars();
	while let Some(c) = chars.next() {
		if c != '\\' {
			out.push(c);
			continue;
		}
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
	}
	out
}
