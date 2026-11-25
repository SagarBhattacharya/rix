use crate::ast::{
	BinaryOp, EnumInitPayload, Expr, ExprKind,
	FieldInit, MatchArm, UnaryOp,
};
use crate::lexer::Token;
use crate::parser::{unescape_literal, Literal, Parser, IdentHead};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum Prec {
	Lowest = 0,
	Or = 1,
	And = 2,
	Equality = 3,
	Comparison = 4,
	Term = 5,
	Factor = 6,
	Unary = 7,
	Try = 8,
	Postfix = 9,
}

impl Prec {
	#[inline]
	const fn left_bp(self) -> u8 {
		(self as u8) * 2 - 1
	}

	#[inline]
	const fn right_bp(self) -> u8 {
		(self as u8) * 2
	}
}

fn infix_op(tok: Token) -> Option<(BinaryOp, Prec)> {
	match tok {
		Token::OrOr => Some((BinaryOp::Or, Prec::Or)),
		Token::AndAnd => Some((BinaryOp::And, Prec::And)),
		Token::EqEq => Some((BinaryOp::Eq, Prec::Equality)),
		Token::BangEq => Some((BinaryOp::Neq, Prec::Equality)),
		Token::Lt => Some((BinaryOp::Lt, Prec::Comparison)),
		Token::LtEq => Some((BinaryOp::Lte, Prec::Comparison)),
		Token::Gt => Some((BinaryOp::Gt, Prec::Comparison)),
		Token::GtEq => Some((BinaryOp::Gte, Prec::Comparison)),
		Token::Plus => Some((BinaryOp::Add, Prec::Term)),
		Token::Minus => Some((BinaryOp::Sub, Prec::Term)),
		Token::Star => Some((BinaryOp::Mul, Prec::Factor)),
		Token::Slash => Some((BinaryOp::Div, Prec::Factor)),
		Token::Percent => Some((BinaryOp::Mod, Prec::Factor)),
		_ => None,
	}
}

impl<'src> Parser<'src> {
	pub(crate) fn parse_expr(&mut self) -> Result<Expr, ()> {
		self.parse_bp(Prec::Lowest as u8)
	}

	pub(crate) fn parse_expr_no_struct(&mut self) -> Result<Expr, ()> {
		let prev = self.allow_struct_init;
		self.allow_struct_init = false;
		let res = self.parse_bp(Prec::Lowest as u8);
		self.allow_struct_init = prev;
		res
	}

	fn parse_bp(&mut self, min_bp: u8) -> Result<Expr, ()> {
		let mut lhs = self.parse_prefix()?;

		loop {
			if self.at(Token::Question) {
				if Prec::Try.left_bp() < min_bp {
					break;
				}
				let q = self.bump();
				let span = lhs.span.start..q.span.end;
				lhs = Expr {
					kind: ExprKind::Try(Box::new(lhs)),
					span,
				};
				continue;
			}

			if matches!(self.curr(), Token::LParen | Token::Dot | Token::LBracket) {
				if Prec::Postfix.left_bp() < min_bp {
					break;
				}
				lhs = self.parse_postfix(lhs)?;
				continue;
			}

			let Some((op, prec)) = infix_op(self.curr()) else {
				break;
			};
			if prec.left_bp() < min_bp {
				break;
			}

			self.bump();
			let rhs = self.parse_bp(prec.right_bp())?;
			let span = lhs.span.start..rhs.span.end;
			lhs = Expr {
				kind: ExprKind::Binary {
					lhs: Box::new(lhs),
					op,
					rhs: Box::new(rhs),
				},
				span,
			};
		}

		Ok(lhs)
	}

	fn parse_prefix(&mut self) -> Result<Expr, ()> {
		let start = self.span().start;

		let unary_op = match self.curr() {
			Token::Minus => Some(UnaryOp::Neg),
			Token::Bang => Some(UnaryOp::Not),
			Token::Move => Some(UnaryOp::Move),
			_ => None,
		};

		if let Some(op) = unary_op {
			self.bump();
			let expr = self.parse_bp(Prec::Unary.right_bp())?;
			let span = start..expr.span.end;
			return Ok(Expr {
				kind: ExprKind::Unary {
					op,
					expr: Box::new(expr),
				},
				span,
			});
		}

		self.parse_primary()
	}

	fn parse_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
		let start = lhs.span.start;

		match self.curr() {
			Token::LParen => {
				self.bump();
				let (args, end) = self.parse_delimited(
					Token::RParen,
					"expected `)` after arguments",
					Self::parse_expr
				)?;

				Ok(Expr {
					kind: ExprKind::Call {
						callee: Box::new(lhs),
						args,
					},
					span: start..end,
				})
			}

			Token::Dot => {
				self.bump();
				let (member, member_span) =
					self.expect_ident("expected field or method name after `.`")?;

				if self.eat(Token::LParen) {
					let args = self.parse_arg_list(Token::RParen)?;
					let close =
						self.expect(Token::RParen, "expected `)` after method arguments")?;
					Ok(Expr {
						kind: ExprKind::MethodCall {
							receiver: Box::new(lhs),
							method: member,
							args,
						},
						span: start..close.span.end,
					})
				} else {
					Ok(Expr {
						kind: ExprKind::FieldAccess {
							object: Box::new(lhs),
							field: member,
						},
						span: start..member_span.end,
					})
				}
			}

			Token::LBracket => {
				self.bump();
				let index = self.parse_expr()?;
				let close = self.expect(Token::RBracket, "expected `]` after index")?;
				Ok(Expr {
					kind: ExprKind::Index {
						object: Box::new(lhs),
						index: Box::new(index),
					},
					span: start..close.span.end,
				})
			}

			_ => unreachable!(),
		}
	}

	fn parse_primary(&mut self) -> Result<Expr, ()> {
		// String literals may contain $ident or ${expr} interpolation
		if self.at(Token::Str) {
			return self.parse_string_expr();
		}

		if let Some((lit, span)) = self.try_parse_literal() {
			let kind = match lit {
				Literal::Int(v) => ExprKind::Int(v),
				Literal::Float(v) => ExprKind::Float(v),
				Literal::Bool(b) => ExprKind::Bool(b),
				Literal::Str(s) => ExprKind::Str(s),
			};
			return Ok(Expr { kind, span });
		}

		let start = self.span().start;

		match self.curr() {
			Token::LParen => {
				self.bump();
				let inner = self.parse_expr()?;
				let close = self.expect(Token::RParen, "expected `)`")?;
				Ok(Expr {
					kind: inner.kind,
					span: start..close.span.end,
				})
			}

			Token::LBracket => {
				self.bump();
				let (items, end) =
					self.parse_delimited(Token::RBracket, "expected `]` after list literal", Self::parse_expr)?;
				Ok(Expr {
					kind: ExprKind::List(items),
					span: start..end,
				})
			}

			Token::Ident => match self.parse_ident_head(
				self.allow_struct_init,
				Self::parse_expr,
				Self::parse_field_init,
			)? {
				IdentHead::Plain { name, span } => Ok(Expr {
					kind: ExprKind::Ident(name),
					span,
				}),
				IdentHead::Struct { name, fields, end } => Ok(Expr {
					kind: ExprKind::StructInit { name, fields },
					span: start..end,
				}),
				IdentHead::EnumUnit {
					enum_name,
					variant,
					end,
				} => Ok(Expr {
					kind: ExprKind::EnumInit {
						enum_name,
						variant,
						payload: EnumInitPayload::Unit,
					},
					span: start..end,
				}),
				IdentHead::EnumTuple {
					enum_name,
					variant,
					items,
					end,
				} => Ok(Expr {
					kind: ExprKind::EnumInit {
						enum_name,
						variant,
						payload: EnumInitPayload::Tuple(items),
					},
					span: start..end,
				}),
				IdentHead::EnumStruct {
					enum_name,
					variant,
					fields,
					end,
				} => Ok(Expr {
					kind: ExprKind::EnumInit {
						enum_name,
						variant,
						payload: EnumInitPayload::Struct(fields),
					},
					span: start..end,
				}),
			},

			Token::LBrace => {
				let block = self.parse_block()?;
				let span = block.span.clone();
				Ok(Expr {
					kind: ExprKind::Block(block),
					span,
				})
			}

			Token::If => self.parse_if_expr(),
			Token::Match => self.parse_match_expr(),

			Token::SelfLower => {
				let tok = self.bump();
				Ok(Expr {
					kind: ExprKind::Ident("self".to_string()),
					span: tok.span,
				})
			}

			_ => {
				self.error_here("expected expression");
				Err(())
			}
		}
	}

	fn parse_field_init(&mut self) -> Result<FieldInit, ()> {
		let (name, name_span) = self.expect_ident("expected field name")?;
		self.expect(Token::Colon, "expected `:` after field name")?;
		let value = self.parse_expr()?;
		let end = value.span.end;
		Ok(FieldInit {
			name,
			value,
			span: name_span.start..end,
		})
	}

	fn parse_if_expr(&mut self) -> Result<Expr, ()> {
		let start = self.expect(Token::If, "expected `if`")?.span.start;
		let cond = self.parse_expr_no_struct()?;
		let then_branch = self.parse_block()?;
		let mut end = then_branch.span.end;

		let else_branch = if self.eat(Token::Else) {
			let else_expr = if self.at(Token::If) {
				self.parse_if_expr()?
			} else {
				let block = self.parse_block()?;
				let span = block.span.clone();
				Expr {
					kind: ExprKind::Block(block),
					span,
				}
			};
			end = else_expr.span.end;
			Some(Box::new(else_expr))
		} else {
			None
		};

		Ok(Expr {
			kind: ExprKind::If {
				cond: Box::new(cond),
				then_branch,
				else_branch,
			},
			span: start..end,
		})
	}

	fn parse_match_expr(&mut self) -> Result<Expr, ()> {
		let start = self.expect(Token::Match, "expected `match`")?.span.start;
		let scrutinee = self.parse_expr_no_struct()?;
		self.expect(Token::LBrace, "expected `{` after match target")?;

		let mut arms = Vec::new();
		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			let arm_start = self.span().start;
			let pattern = self.parse_pattern()?;
			self.expect(Token::FatArrow, "expected `=>` after match pattern")?;

			let body = if self.at(Token::LBrace) {
				let block = self.parse_block()?;
				let span = block.span.clone();
				Expr {
					kind: ExprKind::Block(block),
					span,
				}
			} else {
				self.parse_expr()?
			};

			let arm_end = body.span.end;
			arms.push(MatchArm {
				pattern,
				body,
				span: arm_start..arm_end,
			});

			if !self.eat(Token::Comma) {
				break;
			}
		}

		let close = self.expect(Token::RBrace, "expected `}` after match arms")?;
		Ok(Expr {
			kind: ExprKind::Match {
				scrutinee: Box::new(scrutinee),
				arms,
			},
			span: start..close.span.end,
		})
	}

	fn parse_arg_list(&mut self, terminator: Token) -> Result<Vec<Expr>, ()> {
		let mut args = Vec::new();
		if !self.at(terminator) {
			loop {
				args.push(self.parse_expr()?);
				if !self.eat(Token::Comma) || self.at(terminator) {
					break;
				}
			}
		}
		Ok(args)
	}

	/// Parses `"..."` and desugars `$ident` / `${expr}` segments into `+` concatenations.
	fn parse_string_expr(&mut self) -> Result<Expr, ()> {
		let tok = self.bump();
		let span = tok.span;
		let raw = self.slice(&span);
		let inner = &raw[1..raw.len() - 1];

		let mut parts: Vec<Expr> = Vec::new();
		let mut text_buf = String::new();
		let bytes = inner.as_bytes();
		let mut i = 0;

		while i < bytes.len() {
			if bytes[i] == b'\\' && i + 1 < bytes.len() {
				// Keep escape sequence intact for unescape_literal
				text_buf.push('\\');
				let ch = inner[i + 1..].chars().next().unwrap();
				text_buf.push(ch);
				i += 1 + ch.len_utf8();
				continue;
			}

			if bytes[i] == b'$' && i + 1 < bytes.len() {
				if !text_buf.is_empty() {
					parts.push(Expr {
						kind: ExprKind::Str(unescape_literal(&text_buf)),
						span: span.clone(),
					});
					text_buf.clear();
				}

				if bytes[i + 1] == b'{' {
					// Scan matching `}` accounting for nested braces and quotes
					let expr_start = i + 2;
					let mut j = expr_start;
					let mut depth = 1usize;
					let mut in_quotes = false;

					while j < bytes.len() && depth > 0 {
						if bytes[j] == b'\\' && in_quotes {
							j += 2;
							continue;
						}
						if bytes[j] == b'"' {
							in_quotes = !in_quotes;
						} else if !in_quotes {
							if bytes[j] == b'{' {
								depth += 1;
							} else if bytes[j] == b'}' {
								depth -= 1;
							}
						}
						j += 1;
					}

					if depth != 0 {
						self.errors.push(crate::parser::ParseError {
							message: "unclosed `${` in string interpolation".to_string(),
							span: span.clone(),
						});
						return Err(());
					}

					let expr_src = &inner[expr_start..j - 1];
					let mut sub_parser = Parser::from_source(expr_src);
					let sub_expr = sub_parser.parse_expr();
					let sub_err = !sub_parser.errors.is_empty();
					for mut err in sub_parser.errors {
						err.span = span.clone();
						self.errors.push(err);
					}
					if sub_err {
						return Err(());
					}
					let mut expr = sub_expr?;
					expr.span = span.clone();
					parts.push(expr);
					i = j;
					continue;
				} else if is_ident_start(bytes[i + 1]) {
					let id_start = i + 1;
					let mut j = id_start + 1;
					while j < bytes.len() && is_ident_continue(bytes[j]) {
						j += 1;
					}
					parts.push(Expr {
						kind: ExprKind::Ident(inner[id_start..j].to_string()),
						span: span.clone(),
					});
					i = j;
					continue;
				}
			}

			let ch = inner[i..].chars().next().unwrap();
			text_buf.push(ch);
			i += ch.len_utf8();
		}

		if !text_buf.is_empty() || parts.is_empty() {
			parts.push(Expr {
				kind: ExprKind::Str(unescape_literal(&text_buf)),
				span: span.clone(),
			});
		}

		let mut iter = parts.into_iter();
		let mut acc = iter.next().unwrap();
		for next in iter {
			acc = Expr {
				kind: ExprKind::Binary {
					lhs: Box::new(acc),
					op: BinaryOp::Add,
					rhs: Box::new(next),
				},
				span: span.clone(),
			};
		}

		Ok(acc)
	}
}

#[inline]
fn is_ident_start(b: u8) -> bool {
	b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
	b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::parser::test_util::{assert_has_errors, assert_no_errors};

	fn parse_e(src: &str) -> Result<Expr, Parser<'_>> {
		let mut parser = Parser::from_source(src);
		match parser.parse_expr() {
			Ok(expr) => {
				assert_no_errors(&parser);
				Ok(expr)
			}
			Err(()) => Err(parser),
		}
	}

	#[test]
	fn respects_operator_precedence() {
		// 1 + 2 * 3 == 7  -->  ((1 + (2 * 3)) == 7)
		let expr = parse_e("1 + 2 * 3 == 7").unwrap();
		match expr.kind {
			ExprKind::Binary {
				op: BinaryOp::Eq,
				lhs,
				..
			} => match lhs.kind {
				ExprKind::Binary {
					op: BinaryOp::Add,
					rhs,
					..
				} => assert!(matches!(
					rhs.kind,
					ExprKind::Binary {
						op: BinaryOp::Mul,
						..
					}
				)),
				other => panic!("expected Add on lhs, got {other:?}"),
			},
			other => panic!("expected Eq at root, got {other:?}"),
		}
	}

	#[test]
	fn parses_chained_postfix_and_try() {
		let expr = parse_e(r#"handler.handle(move req)?.headers["auth"]?"#).unwrap();
		assert!(matches!(expr.kind, ExprKind::Try(_)));
	}

	#[test]
	fn disambiguate_if_condition_from_struct_init() {
		let expr = parse_e("if ready { Point { x: 1, y: 2 } } else { Point { x: 0, y: 0 } }")
			.unwrap();
		match expr.kind {
			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => {
				assert!(matches!(cond.kind, ExprKind::Ident(ref s) if s == "ready"));
				assert!(matches!(
					then_branch.tail_expr.unwrap().kind,
					ExprKind::StructInit { ref name, .. } if name == "Point"
				));
				assert!(else_branch.is_some());
			}
			other => panic!("expected If expr, got {other:?}"),
		}
	}

	#[test]
	fn parses_match_and_enum_inits() {
		let expr = parse_e(
			r#"match res {
				Result::Ok(val) => val,
				Result::Err(msg) => { msg },
				_ => "fallback",
			}"#,
		)
			.unwrap();
		match expr.kind {
			ExprKind::Match { arms, .. } => assert_eq!(arms.len(), 3),
			other => panic!("expected Match expr, got {other:?}"),
		}
	}

	#[test]
	fn desugars_string_interpolation() {
		let expr = parse_e(r#""HTTP/1.1 ${res.status} $label\r\n""#).unwrap();
		// Should desugar into Binary(Add, ...) chain
		match expr.kind {
			ExprKind::Binary {
				op: BinaryOp::Add,
				rhs,
				..
			} => assert!(matches!(rhs.kind, ExprKind::Str(ref s) if s == "\r\n")),
			other => panic!("expected concatenated Add chain, got {other:?}"),
		}
	}

	#[test]
	fn rejects_unclosed_interpolation() {
		let parser = parse_e(r#""hello ${name""#).unwrap_err();
		assert_has_errors(&parser);
	}
}