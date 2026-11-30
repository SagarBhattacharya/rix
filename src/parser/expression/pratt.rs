use crate::parser::engine::Parser;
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

impl Parser<'_, '_> {
	/// `Expr = OrExpr ;`
	pub fn parse_expr(&mut self) -> Result<ExprId, ()> {
		self.parse_bp(Prec::Lowest as u8, ExprCtx::NORMAL)
	}

	/// Parses an expression while suppressing `Ident { ... }` struct literals
	/// (used in `if`, `while`, `for`, and `match` headers).
	pub(crate) fn parse_expr_no_struct(&mut self) -> Result<ExprId, ()> {
		self.parse_bp(Prec::Lowest as u8, ExprCtx::NO_STRUCT)
	}

	fn parse_bp(&mut self, min_bp: u8, ctx: ExprCtx) -> Result<ExprId, ()> {
		let mut lhs = self.parse_prefix(ctx)?;

		loop {
			if self.at(Token::Question) {
				if Prec::Try.left_bp() < min_bp {
					break;
				}
				let q = self.bump();
				let span = self.ast[lhs].span.merge(q.span);
				lhs = self.alloc_expr(ExprKind::Try(lhs), span);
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
			let rhs = self.parse_bp(prec.right_bp(), ctx)?;
			let span = self.ast[lhs].span.merge(self.ast[rhs].span);
			lhs = self.alloc_expr(ExprKind::Binary { lhs, op, rhs }, span);
		}

		Ok(lhs)
	}

	/// `UnaryExpr = ( "-" | "!" | "move" ) UnaryExpr | ReturnExpr | "break" | "continue" | PostfixExpr ;`
	fn parse_prefix(&mut self, ctx: ExprCtx) -> Result<ExprId, ()> {
		match self.curr() {
			Token::Break => {
				let tok = self.bump();
				return Ok(self.alloc_expr(ExprKind::Break, tok.span));
			}
			Token::Continue => {
				let tok = self.bump();
				return Ok(self.alloc_expr(ExprKind::Continue, tok.span));
			}
			Token::Return => {
				let start = self.bump().span;
				if matches!(
					self.curr(),
					Token::Semi | Token::Comma | Token::RBrace | Token::Eof
				) {
					return Ok(self.alloc_expr(ExprKind::Return(None), start));
				}
				let val = self.parse_bp(Prec::Lowest as u8, ctx)?;
				let span = start.merge(self.ast[val].span);
				return Ok(self.alloc_expr(ExprKind::Return(Some(val)), span));
			}
			_ => {}
		}

		let Some(op) = prefix_op(self.curr()) else {
			return self.parse_primary(ctx);
		};

		let start = self.bump().span;
		let expr = self.parse_bp(Prec::Unary.right_bp(), ctx)?;
		let span = start.merge(self.ast[expr].span);
		Ok(self.alloc_expr(ExprKind::Unary { op, expr }, span))
	}
}
