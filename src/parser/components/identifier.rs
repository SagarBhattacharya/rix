use crate::parser::components::collections::{CollectionParser, Delimited};
use crate::parser::components::types::TypeParser;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{Span, Symbol, TypeAnn};
use crate::parser::frontend::lexer::Token;

#[derive(Debug, Clone, Copy)]
pub enum IdentifierContext {
	Expression {
		allow_struct: bool,
	},
	Pattern,
}

impl IdentifierContext {
	#[inline]
	const fn allows_struct(self) -> bool {
		match self {
			Self::Expression { allow_struct } => allow_struct,
			Self::Pattern => true,
		}
	}

	#[inline]
	const fn allows_turbofish(self) -> bool {
		matches!(self, Self::Expression { .. })
	}
}

pub enum IdentifierConstruct<T, F> {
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

pub struct IdentifierParser;

impl IdentifierParser {
	pub fn parse_ident_form<T, F, PT, PF>(
		ctx: &mut ParseContext,
		id_ctx: IdentifierContext,
		parse_item: PT,
		parse_field: PF,
	) -> Result<IdentifierConstruct<T, F>, ()>
	where
		PT: FnMut(&mut ParseContext) -> Result<T, ()>,
		PF: FnMut(&mut ParseContext) -> Result<F, ()>,
	{
		let (name, span) = ctx.expect_ident("expected identifier")?;

		// Only expression contexts support explicit generic arguments here.
		let turbofish = if id_ctx.allows_turbofish() {
			Self::parse_turbofish(ctx)?
		} else {
			None
		};

		if let Some(turbo) = turbofish {
			if ctx.cursor.eat(Token::ColonColon) {
				return Self::parse_enum_head(
					ctx,
					name,
					turbo.items,
					parse_item,
					parse_field,
				);
			}

			if id_ctx.allows_struct() && ctx.cursor.eat(Token::LBrace) {
				let fields = CollectionParser::parse_delimited(
					ctx,
					Token::RBrace,
					"expected `}` after struct fields",
					parse_field,
				)?;

				return Ok(IdentifierConstruct::Struct {
					name,
					type_args: turbo.items,
					fields: fields.items,
					end: fields.end,
				});
			}

			ctx.expect(
				Token::LParen,
				"expected `(`, `{`, or `::` after type arguments",
			)?;

			let call = CollectionParser::parse_delimited(
				ctx,
				Token::RParen,
				"expected `)` after arguments",
				parse_item,
			)?;

			return Ok(IdentifierConstruct::TurbofishCall {
				name,
				type_args: turbo.items,
				args: call.items,
				end: call.end,
			});
		}

		if ctx.cursor.eat(Token::ColonColon) {
			return Self::parse_enum_head(
				ctx,
				name,
				vec![],
				parse_item,
				parse_field,
			);
		}

		if id_ctx.allows_struct() && ctx.cursor.eat(Token::LBrace) {
			let fields = CollectionParser::parse_delimited(
				ctx,
				Token::RBrace,
				"expected `}` after struct fields",
				parse_field,
			)?;

			return Ok(IdentifierConstruct::Struct {
				name,
				type_args: vec![],
				fields: fields.items,
				end: fields.end,
			});
		}

		Ok(IdentifierConstruct::Plain { name, span })
	}

	fn parse_enum_head<T, F, PT, PF>(
		ctx: &mut ParseContext,
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
		parse_item: PT,
		parse_field: PF,
	) -> Result<IdentifierConstruct<T, F>, ()>
	where
		PT: FnMut(&mut ParseContext) -> Result<T, ()>,
		PF: FnMut(&mut ParseContext) -> Result<F, ()>,
	{
		let (variant, var_span) =
			ctx.expect_ident("expected variant name after `::`")?;

		if ctx.cursor.eat(Token::LParen) {
			let delimited = CollectionParser::parse_delimited(
				ctx,
				Token::RParen,
				"expected `)` after arguments",
				parse_item,
			)?;

			return Ok(IdentifierConstruct::EnumTuple {
				enum_name,
				type_args,
				variant,
				items: delimited.items,
				end: delimited.end,
			});
		}

		if ctx.cursor.eat(Token::LBrace) {
			let delimited = CollectionParser::parse_delimited(
				ctx,
				Token::RBrace,
				"expected `}` after fields",
				parse_field,
			)?;

			return Ok(IdentifierConstruct::EnumStruct {
				enum_name,
				type_args,
				variant,
				fields: delimited.items,
				end: delimited.end,
			});
		}

		Ok(IdentifierConstruct::EnumUnit {
			enum_name,
			type_args,
			variant,
			end: var_span.end,
		})
	}

	/// Parses `::<TypeList>` when `::` is immediately followed by `<`.
	pub fn parse_turbofish(
		ctx: &mut ParseContext,
	) -> Result<Option<Delimited<TypeAnn>>, ()> {
		if ctx.at(Token::ColonColon)
			&& ctx.cursor.peek(1) == Token::Lt
		{
			ctx.cursor.bump();
			Ok(Some(TypeParser::parse_type_args(ctx)?))
		} else {
			Ok(None)
		}
	}
}