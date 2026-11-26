use crate::frontend::ast::{EnumPatternPayload, FieldPattern, Pattern, PatternKind, Span};
use crate::frontend::lexer::Token;
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::shared::{IdentHead, Literal};

impl<'src> Parser<'src> {
	/// `Pattern = "_" | Literal | "-" ( INT | FLOAT ) | EnumPattern | StructPattern | IDENT ;`
	pub fn parse_pattern(&mut self) -> Result<Pattern, ()> {
		if let Some((lit, span)) = self.try_parse_literal() {
			let kind = match lit {
				Literal::Int(v) => PatternKind::Int(v),
				Literal::Float(v) => PatternKind::Float(v),
				Literal::Bool(b) => PatternKind::Bool(b),
				Literal::Str(s) => PatternKind::Str(s),
			};
			return Ok(Pattern { kind, span });
		}

		match self.curr() {
			Token::Underscore => {
				let tok = self.bump();
				Ok(Pattern {
					kind: PatternKind::Wildcard,
					span: tok.span,
				})
			}
			Token::Minus => self.parse_negative_pattern(),
			Token::Ident => self.parse_ident_pattern(),
			_ => {
				self.error_here("expected pattern");
				Err(())
			}
		}
	}

	fn parse_negative_pattern(&mut self) -> Result<Pattern, ()> {
		let start = self.bump().span;
		match self.curr() {
			Token::Int(v) => {
				let tok = self.bump();
				Ok(Pattern {
					kind: PatternKind::Int(-v),
					span: start.merge(tok.span),
				})
			}
			Token::Float(v) => {
				let tok = self.bump();
				Ok(Pattern {
					kind: PatternKind::Float(-v),
					span: start.merge(tok.span),
				})
			}
			_ => {
				self.error_here("expected number after `-` in pattern");
				Err(())
			}
		}
	}

	fn parse_ident_pattern(&mut self) -> Result<Pattern, ()> {
		let start = self.span().start;
		match self.parse_ident_head(true, Self::parse_pattern, Self::parse_field_pattern)? {
			IdentHead::Plain { name, span } => Ok(Pattern {
				kind: PatternKind::Ident(name),
				span,
			}),
			IdentHead::Struct { name, fields, end } => Ok(Pattern {
				kind: PatternKind::Struct { name, fields },
				span: Span::new(start, end),
			}),
			IdentHead::EnumUnit {
				enum_name,
				variant,
				end,
			} => Ok(Pattern {
				kind: PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Unit,
				},
				span: Span::new(start, end),
			}),
			IdentHead::EnumTuple {
				enum_name,
				variant,
				items,
				end,
			} => Ok(Pattern {
				kind: PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Tuple(items),
				},
				span: Span::new(start, end),
			}),
			IdentHead::EnumStruct {
				enum_name,
				variant,
				fields,
				end,
			} => Ok(Pattern {
				kind: PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Struct(fields),
				},
				span: Span::new(start, end),
			}),
		}
	}

	/// `FieldPattern = IDENT [ ":" Pattern ] ;`
	fn parse_field_pattern(&mut self) -> Result<FieldPattern, ()> {
		let (name, name_span) = self.expect_ident("expected field name in pattern")?;
		let pattern = self
			.eat(Token::Colon)
			.then(|| self.parse_pattern())
			.transpose()?;
		let end = pattern.as_ref().map_or(name_span.end, |pat| pat.span.end);

		Ok(FieldPattern {
			name,
			pattern,
			span: Span::new(name_span.start, end),
		})
	}
}