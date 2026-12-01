use crate::parser::components::expression::{ExprCtx, ExprParser};
use crate::parser::components::{CollectionParser, IdentifierConstruct, IdentifierContext, IdentifierParser, Literal, LiteralParser};
use crate::parser::components::control_flow::ControlParser;
use crate::parser::components::interpolation::InterpolationParser;
use crate::parser::components::statement::StmtParser;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{EnumInitPayload, ExprId, ExprKind, FieldInit, Span};
use crate::parser::frontend::lexer::Token;

pub struct PostfixParser;

impl PostfixParser {
	/// `PostfixOp = "(" [ ArgList ] ")" | "." IDENT [ "::" "<" TypeList ">" ] [ "(" [ ArgList ] ")" ] | "[" Expr "]" ;`
	pub fn parse_postfix(
		ctx: &mut ParseContext,  
		lhs: ExprId
	) -> Result<ExprId, ()> {
		match ctx.curr() {
			Token::LParen => Self::parse_call_postfix(ctx, lhs),
			Token::Dot => Self::parse_dot_postfix(ctx, lhs),
			Token::LBracket => Self::parse_index_postfix(ctx, lhs),
			_ => unreachable!("parse_postfix called on non-postfix token"),
		}
	}

	fn parse_call_postfix(
		ctx: &mut ParseContext, 
		lhs: ExprId
	) -> Result<ExprId, ()> {
		let start = ctx.ast[lhs].span.start;
		ctx.cursor.bump();
		
		let args = CollectionParser::parse_delimited(
			ctx,
			Token::RParen,
			"expected `)` after arguments",
			|pctx| ExprParser::parse(pctx, true),
		)?;
		
		Ok(ctx.ast.alloc_expr(
			ExprKind::Call {
				callee: lhs,
				type_args: Vec::new(),
				args: args.items,
			},
			Span::new(start, args.end),
		))
	}

	fn parse_dot_postfix(
		ctx: &mut ParseContext,
		lhs: ExprId
	) -> Result<ExprId, ()> {
		let start = ctx.ast[lhs].span.start;
		ctx.cursor.bump();
		let (member, member_span) = ctx.expect_ident(
			"expected field or method name after `.`"
		)?;

		if let Some(annotation) = IdentifierParser::parse_turbofish(ctx)? {
			ctx.expect(Token::LParen, "expected `(` after method type arguments")?;
			let args = CollectionParser::parse_delimited(
				ctx,
				Token::RParen,
				"expected `)` after method arguments",
				|pctx| ExprParser::parse(pctx, true),
			)?;

			return Ok(ctx.ast.alloc_expr(
				ExprKind::MethodCall {
					receiver: lhs,
					method: member,
					type_args: annotation.items,
					args: args.items,
				},
				Span::new(start, args.end),
			));
		}

		if !ctx.cursor.eat(Token::LParen) {
			return Ok(ctx.ast.alloc_expr(
				ExprKind::FieldAccess {
					object: lhs,
					field: member,
				},
				Span::new(start, member_span.end),
			));
		}

		let args = CollectionParser::parse_delimited(
			ctx,
			Token::RParen,
			"expected `)` after method arguments",
			|pctx| ExprParser::parse(pctx, true),
		)?;

		Ok(ctx.ast.alloc_expr(
			ExprKind::MethodCall {
				receiver: lhs,
				method: member,
				type_args: Vec::new(),
				args: args.items,
			},
			Span::new(start, args.end),
		))
	}

	fn parse_index_postfix(
		ctx: &mut ParseContext,
		lhs: ExprId
	) -> Result<ExprId, ()> {
		ctx.cursor.bump();
		let index = ExprParser::parse(ctx, true)?;

		let close = ctx.expect(Token::RBracket, "expected `]` after index")?;
		let span = ctx.ast[lhs].span.merge(close.span);

		Ok(ctx.ast.alloc_expr(ExprKind::Index { object: lhs, index }, span))
	}

	/// `PrimaryExpr = Literal | "(" Expr ")" | ListLit | IdentInit | Block | IfExpr | MatchExpr | "self" ;`
	pub fn parse_primary(
		ctx: &mut ParseContext,
		expr_ctx: ExprCtx
	) -> Result<ExprId, ()> {
		if ctx.at(Token::Str) {
			return InterpolationParser::parse(ctx);
		}

		if let Some((lit, span)) = LiteralParser::parse(ctx)? {
			let kind = match lit {
				Literal::Int(v) => ExprKind::Int(v),
				Literal::Float(v) => ExprKind::Float(v),
				Literal::Bool(b) => ExprKind::Bool(b),
				Literal::Str(s) => ExprKind::Str(s),
			};
			return Ok(ctx.ast.alloc_expr(kind, span));
		}

		match ctx.curr() {
			Token::LParen => {
				let open = ctx.cursor.bump();
				let inner = ExprParser::parse(ctx, true)?;

				let close = ctx.expect(Token::RParen, "expected `)`")?;
				let kind = ctx.ast[inner].kind.clone();
				Ok(ctx.ast.alloc_expr(kind, open.span.merge(close.span)))
			}

			Token::LBracket => {
				let start = ctx.cursor.bump().span.start;
				let list = CollectionParser::parse_delimited(
					ctx,
					Token::RBracket,
					"expected `]` after list literal",
					|pctx| ExprParser::parse(pctx, true),
				)?;

				Ok(ctx.ast.alloc_expr(
					ExprKind::List(list.items),
					Span::new(start, list.end)
				))
			}

			Token::Ident => Self::parse_ident_expr(ctx, expr_ctx),

			Token::LBrace => {
				let block = StmtParser::parse_block(ctx)?;
				let span = block.span;
				Ok(ctx.ast.alloc_expr(ExprKind::Block(block), span))
			}

			Token::If => ControlParser::parse_if_expr(ctx),
			Token::Match => ControlParser::parse_match_expr(ctx),

			Token::SelfLower => {
				let tok = ctx.cursor.bump();
				let sym = ctx.intern("self");
				Ok(ctx.ast.alloc_expr(ExprKind::Ident(sym), tok.span))
			}

			_ => {
				ctx.error_here("expected expression");
				Err(())
			}
		}
	}

	fn parse_ident_expr(
		ctx: &mut ParseContext,
		expr_ctx: ExprCtx
	) -> Result<ExprId, ()> {
		let ident_span = ctx.cursor.span();
		let start = ident_span.start;

		let ident_form = IdentifierParser::parse_ident_form(
			ctx,
			IdentifierContext::Expression { 
				allow_struct: expr_ctx.allow_struct
			},
			|pctx| ExprParser::parse(pctx, true),
			Self::parse_field_init,
		)?;

		match ident_form {
			IdentifierConstruct::Plain { name, span } =>
				Ok(ctx.ast.alloc_expr(ExprKind::Ident(name), span)),

			IdentifierConstruct::TurbofishCall {
				name, type_args, args, end
			} => {
				let callee = ctx.ast.alloc_expr(ExprKind::Ident(name), ident_span);
				Ok(ctx.ast.alloc_expr(
					ExprKind::Call { callee, type_args, args },
					Span::new(start, end),
				))
			}

			IdentifierConstruct::Struct {
				name, type_args, fields, end
			} => Ok(ctx.ast.alloc_expr(
				ExprKind::StructInit { name, type_args, fields },
				Span::new(start, end),
			)),

			IdentifierConstruct::EnumUnit {
				enum_name, type_args, variant, end
			} => Ok(ctx.ast.alloc_expr(
				ExprKind::EnumInit {
					enum_name,
					type_args,
					variant,
					payload: EnumInitPayload::Unit,
				},
				Span::new(start, end),
			)),

			IdentifierConstruct::EnumTuple {
				enum_name, type_args, variant, items, end
			} => Ok(ctx.ast.alloc_expr(
				ExprKind::PathCall {
					qualifier: enum_name,
					type_args,
					member: variant,
					args: items,
				},
				Span::new(start, end),
			)),

			IdentifierConstruct::EnumStruct {
				enum_name, type_args, variant, fields, end
			} => Ok(ctx.ast.alloc_expr(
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
	fn parse_field_init(ctx: &mut ParseContext) -> Result<FieldInit, ()> {
		let (name, name_span) = ctx.expect_ident("expected field name")?;
		ctx.expect(Token::Colon, "expected `:` after field name")?;

		let value = ExprParser::parse(ctx, true)?;
		let span = name_span.merge(ctx.ast[value].span);
		Ok(FieldInit { name, value, span })
	}
}