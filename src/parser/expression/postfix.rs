use crate::parser::engine::Parser;
use crate::parser::engine::shared::{IdentHead, Literal};
use crate::parser::expression::pratt::ExprCtx;
use crate::parser::frontend::ast::{EnumInitPayload, ExprId, ExprKind, FieldInit, Span};
use crate::parser::frontend::lexer::Token;

impl Parser<'_, '_> {
	/// `PostfixOp = "(" [ ArgList ] ")" | "." IDENT [ "::" "<" TypeList ">" ] [ "(" [ ArgList ] ")" ] | "[" Expr "]" ;`
	pub(crate) fn parse_postfix(&mut self, lhs: ExprId) -> Result<ExprId, ()> {
		match self.curr() {
			Token::LParen => self.parse_call_postfix(lhs),
			Token::Dot => self.parse_dot_postfix(lhs),
			Token::LBracket => self.parse_index_postfix(lhs),
			_ => unreachable!("parse_postfix called on non-postfix token"),
		}
	}

	fn parse_call_postfix(&mut self, lhs: ExprId) -> Result<ExprId, ()> {
		let start = self.ast[lhs].span.start;
		self.bump();
		let (args, end) = self.parse_delimited(
			Token::RParen,
			"expected `)` after arguments",
			Self::parse_expr,
		)?;
		Ok(self.alloc_expr(
			ExprKind::Call {
				callee: lhs,
				type_args: Vec::new(),
				args,
			},
			Span::new(start, end),
		))
	}

	fn parse_dot_postfix(&mut self, lhs: ExprId) -> Result<ExprId, ()> {
		let start = self.ast[lhs].span.start;
		self.bump();
		let (member, member_span) = self.expect_ident("expected field or method name after `.`")?;

		if let Some((type_args, _)) = self.try_parse_turbofish()? {
			self.expect(Token::LParen, "expected `(` after method type arguments")?;
			let (args, end) = self.parse_delimited(
				Token::RParen,
				"expected `)` after method arguments",
				Self::parse_expr,
			)?;
			return Ok(self.alloc_expr(
				ExprKind::MethodCall {
					receiver: lhs,
					method: member,
					type_args,
					args,
				},
				Span::new(start, end),
			));
		}

		if !self.eat(Token::LParen) {
			return Ok(self.alloc_expr(
				ExprKind::FieldAccess {
					object: lhs,
					field: member,
				},
				Span::new(start, member_span.end),
			));
		}

		let (args, end) = self.parse_delimited(
			Token::RParen,
			"expected `)` after method arguments",
			Self::parse_expr,
		)?;
		Ok(self.alloc_expr(
			ExprKind::MethodCall {
				receiver: lhs,
				method: member,
				type_args: Vec::new(),
				args,
			},
			Span::new(start, end),
		))
	}

	fn parse_index_postfix(&mut self, lhs: ExprId) -> Result<ExprId, ()> {
		self.bump();
		let index = self.parse_expr()?;
		let close = self.expect(Token::RBracket, "expected `]` after index")?;
		let span = self.ast[lhs].span.merge(close.span);
		Ok(self.alloc_expr(ExprKind::Index { object: lhs, index }, span))
	}

	/// `PrimaryExpr = Literal | "(" Expr ")" | ListLit | IdentInit | Block | IfExpr | MatchExpr | "self" ;`
	pub(crate) fn parse_primary(&mut self, ctx: ExprCtx) -> Result<ExprId, ()> {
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
			return Ok(self.alloc_expr(kind, span));
		}

		match self.curr() {
			Token::LParen => {
				let open = self.bump();
				let inner = self.parse_expr()?;
				let close = self.expect(Token::RParen, "expected `)`")?;
				let kind = self.ast[inner].kind.clone();
				Ok(self.alloc_expr(kind, open.span.merge(close.span)))
			}
			Token::LBracket => {
				let start = self.bump().span.start;
				let (items, end) = self.parse_delimited(
					Token::RBracket,
					"expected `]` after list literal",
					Self::parse_expr,
				)?;
				Ok(self.alloc_expr(ExprKind::List(items), Span::new(start, end)))
			}
			Token::Ident => self.parse_ident_expr(ctx),
			Token::LBrace => {
				let block = self.parse_block()?;
				let span = block.span;
				Ok(self.alloc_expr(ExprKind::Block(block), span))
			}
			Token::If => self.parse_if_expr(),
			Token::Match => self.parse_match_expr(),
			Token::SelfLower => {
				let tok = self.bump();
				let sym = self.intern("self");
				Ok(self.alloc_expr(ExprKind::Ident(sym), tok.span))
			}
			_ => {
				self.error_here("expected expression");
				Err(())
			}
		}
	}

	fn parse_ident_expr(&mut self, ctx: ExprCtx) -> Result<ExprId, ()> {
		let ident_span = self.span();
		let start = ident_span.start;
		match self.parse_ident_head(
			ctx.allow_struct,
			true,
			Self::parse_expr,
			Self::parse_field_init,
		)? {
			IdentHead::Plain { name, span } => Ok(self.alloc_expr(ExprKind::Ident(name), span)),
			IdentHead::TurbofishCall {
				name,
				type_args,
				args,
				end,
			} => {
				let callee = self.alloc_expr(ExprKind::Ident(name), ident_span);
				Ok(self.alloc_expr(
					ExprKind::Call {
						callee,
						type_args,
						args,
					},
					Span::new(start, end),
				))
			}
			IdentHead::Struct {
				name,
				type_args,
				fields,
				end,
			} => Ok(self.alloc_expr(
				ExprKind::StructInit {
					name,
					type_args,
					fields,
				},
				Span::new(start, end),
			)),
			IdentHead::EnumUnit {
				enum_name,
				type_args,
				variant,
				end,
			} => Ok(self.alloc_expr(
				ExprKind::EnumInit {
					enum_name,
					type_args,
					variant,
					payload: EnumInitPayload::Unit,
				},
				Span::new(start, end),
			)),
			IdentHead::EnumTuple {
				enum_name,
				type_args,
				variant,
				items,
				end,
			} => Ok(self.alloc_expr(
				ExprKind::PathCall {
					qualifier: enum_name,
					type_args,
					member: variant,
					args: items,
				},
				Span::new(start, end),
			)),
			IdentHead::EnumStruct {
				enum_name,
				type_args,
				variant,
				fields,
				end,
			} => Ok(self.alloc_expr(
				ExprKind::EnumInit {
					enum_name,
					type_args,
					variant,
					payload: EnumInitPayload::Struct(fields),
				},
				Span::new(start, end),
			)),
		}
	}

	/// `FieldInit = IDENT ":" Expr ;`
	fn parse_field_init(&mut self) -> Result<FieldInit, ()> {
		let (name, name_span) = self.expect_ident("expected field name")?;
		self.expect(Token::Colon, "expected `:` after field name")?;
		let value = self.parse_expr()?;
		let span = name_span.merge(self.ast[value].span);
		Ok(FieldInit { name, value, span })
	}
}
