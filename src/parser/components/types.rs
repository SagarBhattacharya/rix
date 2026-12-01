use crate::parser::components::collections::{CollectionParser, Delimited};
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{Span, TypeAnn, TypeAnnKind, TypeParam};
use crate::parser::frontend::lexer::Token;

pub struct TypeParser;

impl TypeParser {
	/// `TypeArgs = "<" TypeList ">" ;`
	pub fn parse_type_args(
		ctx: &mut ParseContext
	) -> Result<Delimited<TypeAnn>, ()> {
		ctx.expect(Token::Lt, "expected `<` to start type arguments")?;
		CollectionParser::parse_delimited(
			ctx,
			Token::Gt,
			"expected `>` after type arguments",
			Self::parse_type_ann,
		)
	}

	/// `TypeParams = [ "<" TypeParam { "," TypeParam } [ "," ] ">" ] ;`
	/// `TypeParam  = IDENT [ ":" Type { "+" Type } ] ;`
	pub fn parse_type_params(
		ctx: &mut ParseContext
	) -> Result<Vec<TypeParam>, ()> {
		if !ctx.cursor.eat(Token::Lt) {
			return Ok(Vec::new());
		}

		let delimited = CollectionParser::parse_delimited(
			ctx,
			Token::Gt,
			"expected `>` after type parameters",
			Self::parse_type_param,
		)?;
		Ok(delimited.items)
	}
	
	/// `Type = IDENT [ "<" TypeList ">" ] { "?" } ;`
	pub fn parse_type_ann(
		ctx: &mut ParseContext
	) -> Result<TypeAnn, ()> {

		let (name, name_span) = ctx.expect_ident("expected type name")?;
		let delimited = if ctx.at(Token::Lt) {
			Self::parse_type_args(ctx)?
		} else {
			Delimited::empty(name_span.end)
		};

		let mut ty = TypeAnn {
			kind: TypeAnnKind::Named { name, args: delimited.items },
			span: Span::new(name_span.start, delimited.end),
		};

		while ctx.cursor.eat(Token::Question) {
			let span = ty.span.merge(ctx.cursor.prev_span());
			ty = TypeAnn {
				kind: TypeAnnKind::Optional(Box::new(ty)),
				span,
			};
		}

		Ok(ty)
	}

	fn parse_type_param(ctx: &mut ParseContext) -> Result<TypeParam, ()> {
		let (name, name_span) = ctx.expect_ident(
			"expected type parameter name"
		)?;

		let mut bounds = Vec::new();
		let mut end = name_span.end;

		if ctx.cursor.eat(Token::Colon) {
			loop {
				let bound = Self::parse_type_ann(ctx)?;
				end = bound.span.end;
				bounds.push(bound);
				if !ctx.cursor.eat(Token::Plus) {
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
}