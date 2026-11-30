use super::Parser;
use crate::parser::ast::{Span, Symbol, TypeAnn, TypeAnnKind, TypeParam};
use crate::parser::lexer::Token;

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
	TurbofishCall {
		name: Symbol,
		type_args: Vec<TypeAnn>,
		args: Vec<T>,
		end: u32,
	},
	Struct {
		name: Symbol,
		type_args: Vec<TypeAnn>,
		fields: Vec<F>,
		end: u32,
	},
	EnumUnit {
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
		variant: Symbol,
		end: u32,
	},
	EnumTuple {
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
		variant: Symbol,
		items: Vec<T>,
		end: u32,
	},
	EnumStruct {
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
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

	/// `TypeArgs = "<" TypeList ">" ;`
	pub(crate) fn parse_type_args(&mut self) -> Result<(Vec<TypeAnn>, u32), ()> {
		self.expect(Token::Lt, "expected `<` to start type arguments")?;
		self.parse_delimited(
			Token::Gt,
			"expected `>` after type arguments",
			Self::parse_type_ann,
		)
	}

	/// `TypeParams = [ "<" TypeParam { "," TypeParam } [ "," ] ">" ] ;`
	/// `TypeParam  = IDENT [ ":" Type { "+" Type } ] ;`
	pub(crate) fn parse_type_params(&mut self) -> Result<Vec<TypeParam>, ()> {
		if !self.eat(Token::Lt) {
			return Ok(Vec::new());
		}
		let (params, _) = self.parse_delimited(
			Token::Gt,
			"expected `>` after type parameters",
			Self::parse_type_param,
		)?;
		Ok(params)
	}

	fn parse_type_param(&mut self) -> Result<TypeParam, ()> {
		let (name, name_span) = self.expect_ident("expected type parameter name")?;
		let mut bounds = Vec::new();
		let mut end = name_span.end;

		if self.eat(Token::Colon) {
			loop {
				let bound = self.parse_type_ann()?;
				end = bound.span.end;
				bounds.push(bound);
				if !self.eat(Token::Plus) {
					break;
				}
			}
		}

		Ok(TypeParam {
			name,
			bounds,
			span: Span::new(name_span.start, end),
		})
	}

	/// Parses `::<TypeList>` when `::` is immediately followed by `<`.
	pub(crate) fn try_parse_turbofish(&mut self) -> Result<Option<(Vec<TypeAnn>, u32)>, ()> {
		if self.at(Token::ColonColon)
			&& self
				.tokens
				.get(self.pos + 1)
				.is_some_and(|t| t.kind == Token::Lt)
		{
			self.bump();
			Ok(Some(self.parse_type_args()?))
		} else {
			Ok(None)
		}
	}

	/// Parses `IDENT`, `IDENT { ... }`, `IDENT::<T>(...)`, or `IDENT [ "::" "<" ... ">" ] "::" IDENT ...`
	/// for both patterns and expressions.
	pub(crate) fn parse_ident_head<T, F, PT, PF>(
		&mut self,
		allow_struct: bool,
		allow_turbofish: bool,
		parse_item: PT,
		parse_field: PF,
	) -> Result<IdentHead<T, F>, ()>
	where
		PT: FnMut(&mut Self) -> Result<T, ()>,
		PF: FnMut(&mut Self) -> Result<F, ()>,
	{
		let (name, span) = self.expect_ident("expected identifier")?;

		if allow_turbofish && let Some((type_args, _)) = self.try_parse_turbofish()? {
			if self.eat(Token::ColonColon) {
				return self.parse_enum_head(name, type_args, parse_item, parse_field);
			}
			if allow_struct && self.eat(Token::LBrace) {
				let (fields, end) = self.parse_delimited(
					Token::RBrace,
					"expected `}` after struct fields",
					parse_field,
				)?;
				return Ok(IdentHead::Struct {
					name,
					type_args,
					fields,
					end,
				});
			}
			self.expect(
				Token::LParen,
				"expected `(`, `{`, or `::` after type arguments",
			)?;
			let (args, end) =
				self.parse_delimited(Token::RParen, "expected `)` after arguments", parse_item)?;
			return Ok(IdentHead::TurbofishCall {
				name,
				type_args,
				args,
				end,
			});
		}

		if self.eat(Token::ColonColon) {
			return self.parse_enum_head(name, Vec::new(), parse_item, parse_field);
		}

		if allow_struct && self.eat(Token::LBrace) {
			let (fields, end) = self.parse_delimited(
				Token::RBrace,
				"expected `}` after struct fields",
				parse_field,
			)?;
			return Ok(IdentHead::Struct {
				name,
				type_args: Vec::new(),
				fields,
				end,
			});
		}

		Ok(IdentHead::Plain { name, span })
	}

	fn parse_enum_head<T, F, PT, PF>(
		&mut self,
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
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
				type_args,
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
				type_args,
				variant,
				fields,
				end,
			});
		}

		Ok(IdentHead::EnumUnit {
			enum_name,
			type_args,
			variant,
			end: var_span.end,
		})
	}

	/// `Type = IDENT [ "<" TypeList ">" ] { "?" } ;`
	pub(crate) fn parse_type_ann(&mut self) -> Result<TypeAnn, ()> {
		let (name, name_span) = self.expect_ident("expected type name")?;
		let (args, base_end) = if self.at(Token::Lt) {
			self.parse_type_args()?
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
