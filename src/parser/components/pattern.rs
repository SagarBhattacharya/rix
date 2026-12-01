use crate::diagnostics::ParseError;
use crate::parser::components::{IdentifierConstruct, IdentifierContext, IdentifierParser, Literal, LiteralParser};
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{EnumPatternPayload, FieldPattern, PatternId, PatternKind, Span};
use crate::parser::frontend::lexer::Token;

pub struct PatternParser;

impl PatternParser {
	/// `Pattern = "_" | Literal | "-" ( INT | FLOAT ) | EnumPattern | StructPattern | IDENT ;`
	pub fn parse(ctx: &mut ParseContext) -> Result<PatternId, ()> {
		if let Some((lit, span)) = LiteralParser::parse(ctx)? {
			let kind = match lit {
				Literal::Int(v) => PatternKind::Int(v),
				Literal::Float(v) => PatternKind::Float(v),
				Literal::Bool(b) => PatternKind::Bool(b),
				Literal::Str(s) => PatternKind::Str(s),
			};
			return Ok(ctx.ast.alloc_pattern(kind, span));
		}

		match ctx.curr() {
			Token::Underscore => {
				let tok = ctx.cursor.bump();
				Ok(ctx.ast.alloc_pattern(PatternKind::Wildcard, tok.span))
			}
			Token::Minus => Self::parse_negative_pattern(ctx),
			Token::Ident => Self::parse_ident_pattern(ctx),
			_ => {
				ctx.error_here("expected pattern");
				Err(())
			}
		}
	}

	fn parse_negative_pattern(ctx: &mut ParseContext) -> Result<PatternId, ()> {
		let start = ctx.cursor.bump().span;
		match ctx.curr() {
			Token::Int(v) => {
				let tok = ctx.cursor.bump();
				Ok(ctx.ast.alloc_pattern(
					PatternKind::Int(-v),
					start.merge(tok.span)
				))
			}
			Token::Float(v) => {
				let tok = ctx.cursor.bump();
				Ok(ctx.ast.alloc_pattern(
					PatternKind::Float(-v),
					start.merge(tok.span)
				))
			}
			_ => {
				ctx.diag.emit(ParseError::InvalidNegativePattern {
					span: ctx.cursor.span()
				});
				Err(())
			}
		}
	}

	fn parse_ident_pattern(ctx: &mut ParseContext) -> Result<PatternId, ()> {
		let start = ctx.cursor.span().start;
		let form = IdentifierParser::parse_ident_form(
			ctx,
			IdentifierContext::Pattern,
			Self::parse,
			Self::parse_field_pattern
		)?;

		match form {
			IdentifierConstruct::Plain { name, span } => Ok(ctx.ast.alloc_pattern(
				PatternKind::Ident(name),
				span
			)),

			IdentifierConstruct::TurbofishCall { .. } => {
				unreachable!("turbofish is disabled in patterns")
			}

			IdentifierConstruct::Struct {
				name, fields, end, ..
			} => Ok(ctx.ast.alloc_pattern(
				PatternKind::Struct { name, fields },
				Span::new(start, end)
			)),

			IdentifierConstruct::EnumUnit {
				enum_name, variant, end, ..
			} => Ok(ctx.ast.alloc_pattern(
				PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Unit,
				},
				Span::new(start, end),
			)),

			IdentifierConstruct::EnumTuple {
				enum_name, variant, items, end, ..
			} => Ok(ctx.ast.alloc_pattern(
				PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Tuple(items),
				},
				Span::new(start, end),
			)),

			IdentifierConstruct::EnumStruct {
				enum_name, variant, fields, end, ..
			} => Ok(ctx.ast.alloc_pattern(
				PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Struct(fields),
				},
				Span::new(start, end),
			)),
		}
	}

	/// `FieldPattern = IDENT [ ":" Pattern ] ;`
	fn parse_field_pattern(ctx: &mut ParseContext) -> Result<FieldPattern, ()> {
		let (name, name_span) = ctx.expect_ident(
			"expected field name in pattern"
		)?;

		let pattern = ctx
			.cursor
			.eat(Token::Colon)
			.then(|| Self::parse(ctx))
			.transpose()?;

		let end = pattern.map_or(
			name_span.end,
			|pat| ctx.ast[pat].span.end
		);

		Ok(FieldPattern {
			name,
			pattern,
			span: Span::new(name_span.start, end),
		})
	}
}