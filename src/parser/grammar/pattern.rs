use crate::diagnostics::ParseError;
use crate::parser::engine::Parser;
use crate::parser::engine::shared::{IdentHead, Literal};
use crate::parser::frontend::ast::{EnumPatternPayload, FieldPattern, PatternId, PatternKind, Span};
use crate::parser::frontend::lexer::Token;

impl Parser<'_, '_> {
	/// `Pattern = "_" | Literal | "-" ( INT | FLOAT ) | EnumPattern | StructPattern | IDENT ;`
	pub fn parse_pattern(&mut self) -> Result<PatternId, ()> {
		if let Some((lit, span)) = self.try_parse_literal() {
			let kind = match lit {
				Literal::Int(v) => PatternKind::Int(v),
				Literal::Float(v) => PatternKind::Float(v),
				Literal::Bool(b) => PatternKind::Bool(b),
				Literal::Str(s) => PatternKind::Str(s),
			};
			return Ok(self.alloc_pattern(kind, span));
		}

		match self.curr() {
			Token::Underscore => {
				let tok = self.bump();
				Ok(self.alloc_pattern(PatternKind::Wildcard, tok.span))
			}
			Token::Minus => self.parse_negative_pattern(),
			Token::Ident => self.parse_ident_pattern(),
			_ => {
				self.error_here("expected pattern");
				Err(())
			}
		}
	}

	fn parse_negative_pattern(&mut self) -> Result<PatternId, ()> {
		let start = self.bump().span;
		match self.curr() {
			Token::Int(v) => {
				let tok = self.bump();
				Ok(self.alloc_pattern(PatternKind::Int(-v), start.merge(tok.span)))
			}
			Token::Float(v) => {
				let tok = self.bump();
				Ok(self.alloc_pattern(PatternKind::Float(-v), start.merge(tok.span)))
			}
			_ => {
				self
					.diag
					.emit(ParseError::InvalidNegativePattern { span: self.span() });
				Err(())
			}
		}
	}

	fn parse_ident_pattern(&mut self) -> Result<PatternId, ()> {
		let start = self.span().start;
		match self.parse_ident_head(true, false, Self::parse_pattern, Self::parse_field_pattern)? {
			IdentHead::Plain { name, span } => Ok(self.alloc_pattern(PatternKind::Ident(name), span)),
			IdentHead::TurbofishCall { .. } => {
				unreachable!("turbofish is disabled in patterns")
			}
			IdentHead::Struct {
				name, fields, end, ..
			} => Ok(self.alloc_pattern(PatternKind::Struct { name, fields }, Span::new(start, end))),
			IdentHead::EnumUnit {
				enum_name,
				variant,
				end,
				..
			} => Ok(self.alloc_pattern(
				PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Unit,
				},
				Span::new(start, end),
			)),
			IdentHead::EnumTuple {
				enum_name,
				variant,
				items,
				end,
				..
			} => Ok(self.alloc_pattern(
				PatternKind::Enum {
					enum_name,
					variant,
					payload: EnumPatternPayload::Tuple(items),
				},
				Span::new(start, end),
			)),
			IdentHead::EnumStruct {
				enum_name,
				variant,
				fields,
				end,
				..
			} => Ok(self.alloc_pattern(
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
	fn parse_field_pattern(&mut self) -> Result<FieldPattern, ()> {
		let (name, name_span) = self.expect_ident("expected field name in pattern")?;
		let pattern = self
			.eat(Token::Colon)
			.then(|| self.parse_pattern())
			.transpose()?;
		let end = pattern.map_or(name_span.end, |pat| self.ast[pat].span.end);

		Ok(FieldPattern {
			name,
			pattern,
			span: Span::new(name_span.start, end),
		})
	}
}
