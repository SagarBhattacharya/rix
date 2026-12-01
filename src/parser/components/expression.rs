use crate::parser::components::postfix::PostfixParser;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{BinaryOp, ExprId, ExprKind, UnaryOp};
use crate::parser::frontend::lexer::Token;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ExprCtx {
	pub allow_struct: bool,
}

impl ExprCtx {
	pub const NORMAL: Self = Self { allow_struct: true };
	pub const NO_STRUCT: Self = Self {
		allow_struct: false,
	};
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(crate) enum Prec {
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
	pub(crate) const fn left_bp(self) -> u8 {
		(self as u8) * 2 - 1
	}

	#[inline]
	pub(crate) const fn right_bp(self) -> u8 {
		(self as u8) * 2
	}
}

pub struct ExprParser;

impl ExprParser {
	pub fn parse(
		ctx: &mut ParseContext, 
		allow_struct: bool
	) -> Result<ExprId, ()> {
		if allow_struct {
			Self::parse_bp(ctx, Prec::Lowest as u8, ExprCtx::NORMAL)
		} else {
			Self::parse_bp(ctx, Prec::Lowest as u8, ExprCtx::NO_STRUCT)
		}
	}

	fn parse_bp(
		ctx: &mut ParseContext,
		min_bp: u8,
		expr_ctx: ExprCtx
	) -> Result<ExprId, ()> {
		let mut lhs = Self::parse_prefix(ctx, expr_ctx)?;

		loop {
			if ctx.at(Token::Question) {
				if Prec::Try.left_bp() < min_bp {
					break;
				}
				let q = ctx.cursor.bump();
				let span = ctx.ast[lhs].span.merge(q.span);
				lhs = ctx.ast.alloc_expr(ExprKind::Try(lhs), span);
				continue;
			}

			if matches!(ctx.curr(), Token::LParen | Token::Dot | Token::LBracket) {
				if Prec::Postfix.left_bp() < min_bp {
					break;
				}
				lhs = PostfixParser::parse_postfix(ctx, lhs)?;
				continue;
			}

			let Some((op, prec)) = infix_op(ctx.curr()) else {
				break;
			};

			if prec.left_bp() < min_bp {
				break;
			}

			ctx.cursor.bump();
			let rhs = Self::parse_bp(ctx, prec.right_bp(), expr_ctx)?;
			let span = ctx.ast[lhs].span.merge(ctx.ast[rhs].span);
			lhs = ctx.ast.alloc_expr(ExprKind::Binary { lhs, op, rhs }, span);
		}

		Ok(lhs)
	}

	/// `UnaryExpr = ( "-" | "!" | "move" ) UnaryExpr | ReturnExpr | "break" | "continue" | PostfixExpr ;`
	fn parse_prefix(
		ctx: &mut ParseContext,
		expr_ctx: ExprCtx
	) -> Result<ExprId, ()> {
		match ctx.curr() {
			Token::Break => {
				let tok = ctx.cursor.bump();
				return Ok(ctx.ast.alloc_expr(ExprKind::Break, tok.span));
			}
			Token::Continue => {
				let tok = ctx.cursor.bump();
				return Ok(ctx.ast.alloc_expr(ExprKind::Continue, tok.span));
			}
			
			Token::Return => {
				let start = ctx.cursor.bump().span;
				if matches!(
					ctx.curr(),
					Token::Semi | Token::Comma | Token::RBrace | Token::Eof
				) {
					return Ok(ctx.ast.alloc_expr(ExprKind::Return(None), start));
				}
				let val = Self::parse_bp(ctx, Prec::Lowest as u8, expr_ctx)?;
				let span = start.merge(ctx.ast[val].span);
				return Ok(ctx.ast.alloc_expr(ExprKind::Return(Some(val)), span));
			}
			_ => {}
		}

		let Some(op) = prefix_op(ctx.curr()) else {
			return PostfixParser::parse_primary(ctx, expr_ctx);
		};

		let start = ctx.cursor.bump().span;
		let expr = Self::parse_bp(ctx, Prec::Unary.right_bp(), expr_ctx)?;
		let span = start.merge(ctx.ast[expr].span);
		Ok(ctx.ast.alloc_expr(ExprKind::Unary { op, expr }, span))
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

fn prefix_op(tok: Token) -> Option<UnaryOp> {
	match tok {
		Token::Minus => Some(UnaryOp::Neg),
		Token::Bang => Some(UnaryOp::Not),
		Token::Move => Some(UnaryOp::Move),
		_ => None,
	}
}