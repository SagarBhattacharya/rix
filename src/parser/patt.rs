use crate::ast::{EnumPatternPayload, FieldPattern, Pattern, PatternKind};
use crate::lexer::Token;
use crate::parser::{Literal, Parser};

impl<'src> Parser<'src> {
	pub(crate) fn parse_pattern(&mut self) -> Result<Pattern, ()> {
		if let Some((lit, span)) = self.try_parse_literal() {
			let kind = match lit {
				Literal::Int(v) => PatternKind::Int(v),
				Literal::Float(v) => PatternKind::Float(v),
				Literal::Bool(b) => PatternKind::Bool(b),
				Literal::Str(s) => PatternKind::Str(s),
			};
			return Ok(Pattern { kind, span });
		}

		let start = self.span().start;

		match self.curr() {
			Token::Underscore => {
				let tok = self.bump();
				Ok(Pattern {
					kind: PatternKind::Wildcard,
					span: tok.span,
				})
			}

			Token::Minus => {
				self.bump();
				match self.curr() {
					Token::Int(v) => {
						let tok = self.bump();
						Ok(Pattern {
							kind: PatternKind::Int(-v),
							span: start..tok.span.end,
						})
					}
					Token::Float(v) => {
						let tok = self.bump();
						Ok(Pattern {
							kind: PatternKind::Float(-v),
							span: start..tok.span.end,
						})
					}
					_ => {
						self.error_here("expected number after `-` in pattern");
						Err(())
					}
				}
			}

			Token::Ident => {
				let (name, name_span) = self.expect_ident("expected identifier in pattern")?;

				// Enum::Variant(...) | Enum::Variant { ... } | Enum::Variant
				if self.eat(Token::ColonColon) {
					let (variant, var_span) =
						self.expect_ident("expected variant name after `::`")?;

					if self.eat(Token::LParen) {
						let mut sub_pats = Vec::new();
						if !self.at(Token::RParen) {
							loop {
								sub_pats.push(self.parse_pattern()?);
								if !self.eat(Token::Comma) || self.at(Token::RParen) {
									break;
								}
							}
						}
						let end_tok = self.expect(Token::RParen, "expected `)` after variant pattern")?;
						return Ok(Pattern {
							kind: PatternKind::Enum {
								enum_name: name,
								variant,
								payload: EnumPatternPayload::Tuple(sub_pats),
							},
							span: start..end_tok.span.end,
						});
					}

					if self.eat(Token::LBrace) {
						let (fields, end) = self.parse_field_patterns()?;
						return Ok(Pattern {
							kind: PatternKind::Enum {
								enum_name: name,
								variant,
								payload: EnumPatternPayload::Struct(fields),
							},
							span: start..end,
						});
					}

					return Ok(Pattern {
						kind: PatternKind::Enum {
							enum_name: name,
							variant,
							payload: EnumPatternPayload::Unit,
						},
						span: start..var_span.end,
					});
				}

				// Struct { x, y: 0 }
				if self.eat(Token::LBrace) {
					let (fields, end) = self.parse_field_patterns()?;
					return Ok(Pattern {
						kind: PatternKind::Struct { name, fields },
						span: start..end,
					});
				}

				// Variable binding: `x`
				Ok(Pattern {
					kind: PatternKind::Ident(name),
					span: name_span,
				})
			}

			_ => {
				self.error_here("expected pattern");
				Err(())
			}
		}
	}

	fn parse_field_patterns(&mut self) -> Result<(Vec<FieldPattern>, usize), ()> {
		let mut fields = Vec::new();

		if !self.at(Token::RBrace) {
			loop {
				let (field_name, field_span) =
					self.expect_ident("expected field name in pattern")?;

				let (pattern, end) = if self.eat(Token::Colon) {
					let pat = self.parse_pattern()?;
					let end = pat.span.end;
					(Some(pat), end)
				} else {
					(None, field_span.end)
				};

				fields.push(FieldPattern {
					name: field_name,
					pattern,
					span: field_span.start..end,
				});

				if !self.eat(Token::Comma) || self.at(Token::RBrace) {
					break;
				}
			}
		}

		let end_tok = self.expect(Token::RBrace, "expected `}` after field patterns")?;
		Ok((fields, end_tok.span.end))
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::parser::test_util::{assert_has_errors, assert_no_errors};

	fn parse_pat(src: &str) -> Result<Pattern, Parser<'_>> {
		let mut parser = Parser::from_source(src);
		match parser.parse_pattern() {
			Ok(pat) => {
				assert_no_errors(&parser);
				Ok(pat)
			}
			Err(()) => Err(parser),
		}
	}

	#[test]
	fn parses_wildcard_and_literals() {
		let pat = parse_pat("_").unwrap();
		assert!(matches!(pat.kind, PatternKind::Wildcard));

		let pat = parse_pat("-42").unwrap();
		assert!(matches!(pat.kind, PatternKind::Int(-42)));

		let pat = parse_pat("true").unwrap();
		assert!(matches!(pat.kind, PatternKind::Bool(true)));

		let pat = parse_pat(r#""GET\n""#).unwrap();
		assert!(matches!(pat.kind, PatternKind::Str(ref s) if s == "GET\n"));
	}

	#[test]
	fn parses_variable_binding() {
		let pat = parse_pat("req").unwrap();
		assert!(matches!(pat.kind, PatternKind::Ident(ref name) if name == "req"));
	}

	#[test]
	fn parses_enum_variants() {
		let unit = parse_pat("Method::Get").unwrap();
		assert!(matches!(
			unit.kind,
			PatternKind::Enum {
				ref enum_name,
				ref variant,
				payload: EnumPatternPayload::Unit
			} if enum_name == "Method" && variant == "Get"
		));

		let tuple = parse_pat("Result::Ok(val)").unwrap();
		assert!(matches!(
			tuple.kind,
			PatternKind::Enum {
				payload: EnumPatternPayload::Tuple(ref items),
				..
			} if items.len() == 1
		));

		let struct_var = parse_pat("Command::Set { key, val: \"abc\" }").unwrap();
		assert!(matches!(
			struct_var.kind,
			PatternKind::Enum {
				payload: EnumPatternPayload::Struct(ref fields),
				..
			} if fields.len() == 2 &&
					 fields[0].pattern.is_none() &&
					 fields[1].pattern.is_some()
		));
	}

	#[test]
	fn parses_struct_pattern_with_shorthand() {
		let pat = parse_pat("Point { x, y: 0, }").unwrap();
		match pat.kind {
			PatternKind::Struct { name, fields } => {
				assert_eq!(name, "Point");
				assert_eq!(fields.len(), 2);
				assert_eq!(fields[0].name, "x");
				assert!(fields[0].pattern.is_none());
				assert_eq!(fields[1].name, "y");
				assert!(matches!(fields[1].pattern.as_ref().unwrap().kind, PatternKind::Int(0)));
			}
			other => panic!("expected struct pattern, got {other:?}"),
		}
	}

	#[test]
	fn rejects_invalid_patterns() {
		let parser = parse_pat("Method::").unwrap_err();
		assert_has_errors(&parser);

		let parser = parse_pat("Point { x: }").unwrap_err();
		assert_has_errors(&parser);
	}
}