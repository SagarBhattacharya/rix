use crate::frontend::ast::{EnumInitPayload, Expr, ExprKind, FieldInit, Span};
use crate::frontend::lexer::Token;
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::shared::{IdentHead, Literal};
use crate::frontend::parser::expression::pratt::ExprCtx;

impl<'src> Parser<'src> {
	/// `PostfixOp = "(" [ ArgList ] ")" | "." IDENT [ "(" [ ArgList ] ")" ] | "[" Expr "]" ;`
	pub(crate) fn parse_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
		match self.curr() {
			Token::LParen => self.parse_call_postfix(lhs),
			Token::Dot => self.parse_dot_postfix(lhs),
			Token::LBracket => self.parse_index_postfix(lhs),
			_ => unreachable!("parse_postfix called on non-postfix token"),
		}
	}

	fn parse_call_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
		let start = lhs.span.start;
		self.bump();
		let (args, end) = self.parse_delimited(
			Token::RParen,
			"expected `)` after arguments",
			Self::parse_expr,
		)?;
		Ok(Expr {
			kind: ExprKind::Call {
				callee: Box::new(lhs),
				args,
			},
			span: Span::new(start, end),
		})
	}

	fn parse_dot_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
		let start = lhs.span.start;
		self.bump();
		let (member, member_span) =
			self.expect_ident("expected field or method name after `.`")?;

		if !self.eat(Token::LParen) {
			return Ok(Expr {
				kind: ExprKind::FieldAccess {
					object: Box::new(lhs),
					field: member,
				},
				span: Span::new(start, member_span.end),
			});
		}

		let (args, end) = self.parse_delimited(
			Token::RParen,
			"expected `)` after method arguments",
			Self::parse_expr,
		)?;
		Ok(Expr {
			kind: ExprKind::MethodCall {
				receiver: Box::new(lhs),
				method: member,
				args,
			},
			span: Span::new(start, end),
		})
	}

	fn parse_index_postfix(&mut self, lhs: Expr) -> Result<Expr, ()> {
		self.bump();
		let index = self.parse_expr()?;
		let close = self.expect(Token::RBracket, "expected `]` after index")?;
		Ok(Expr {
			span: lhs.span.merge(close.span),
			kind: ExprKind::Index {
				object: Box::new(lhs),
				index: Box::new(index),
			},
		})
	}

	/// `PrimaryExpr = Literal | "(" Expr ")" | ListLit | IdentInit | Block | IfExpr | MatchExpr | "self" ;`
	pub(crate) fn parse_primary(&mut self, ctx: ExprCtx) -> Result<Expr, ()> {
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

		match self.curr() {
			Token::LParen => {
				let open = self.bump();
				// Parentheses create a clear delimiter, so struct literals are allowed inside.
				let inner = self.parse_expr()?;
				let close = self.expect(Token::RParen, "expected `)`")?;
				Ok(Expr {
					kind: inner.kind,
					span: open.span.merge(close.span),
				})
			}
			Token::LBracket => {
				let start = self.bump().span.start;
				let (items, end) = self.parse_delimited(
					Token::RBracket,
					"expected `]` after list literal",
					Self::parse_expr,
				)?;
				Ok(Expr {
					kind: ExprKind::List(items),
					span: Span::new(start, end),
				})
			}
			Token::Ident => self.parse_ident_expr(ctx),
			Token::LBrace => {
				let block = self.parse_block()?;
				let span = block.span;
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

	fn parse_ident_expr(&mut self, ctx: ExprCtx) -> Result<Expr, ()> {
		let start = self.span().start;
		match self.parse_ident_head(ctx.allow_struct, Self::parse_expr, Self::parse_field_init)? {
			IdentHead::Plain { name, span } => Ok(Expr {
				kind: ExprKind::Ident(name),
				span,
			}),
			IdentHead::Struct { name, fields, end } => Ok(Expr {
				kind: ExprKind::StructInit { name, fields },
				span: Span::new(start, end),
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
				span: Span::new(start, end),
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
				span: Span::new(start, end),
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
				span: Span::new(start, end),
			}),
		}
	}

	/// `FieldInit = IDENT ":" Expr ;`
	fn parse_field_init(&mut self) -> Result<FieldInit, ()> {
		let (name, name_span) = self.expect_ident("expected field name")?;
		self.expect(Token::Colon, "expected `:` after field name")?;
		let value = self.parse_expr()?;
		let span = name_span.merge(value.span);
		Ok(FieldInit { name, value, span })
	}
}