use crate::parser::engine::Parser;
use crate::parser::engine::recovery::RecoveryMode;
use crate::parser::frontend::ast::{Block, ExprId, ExprKind, MatchArm};
use crate::parser::frontend::lexer::Token;

/// Tokens at which match-arm parsing can resume.
pub(crate) const MATCH_ARM_RECOVERY: &[Token] = &[
	Token::Comma,
	Token::RBrace,
];

impl Parser<'_, '_> {
	/// `Block = "{" { Stmt } [ Expr ] "}" ;`
	pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
		let open = self.expect(Token::LBrace, "expected `{`")?;
		let mut stmts = Vec::new();
		let mut tail_expr = None;

		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			if let Some(tail) = self.try_parse_tail_or_stmt(&mut stmts) {
				tail_expr = Some(tail);
				break;
			}
		}

		let close = self.expect(Token::RBrace, "expected `}` to close block")?;
		Ok(Block {
			stmts,
			tail_expr,
			span: open.span.merge(close.span),
		})
	}

	/// `IfExpr = "if" ExprNoStruct Block [ "else" ( IfExpr | Block ) ] ;`
	pub(crate) fn parse_if_expr(&mut self) -> Result<ExprId, ()> {
		let start = self.expect(Token::If, "expected `if`")?.span;
		let cond = self.parse_expr_no_struct()?;
		let then_branch = self.parse_block()?;
		let else_branch = self.parse_else_branch()?;
		let end = else_branch.map_or(then_branch.span, |id| self.ast[id].span);

		Ok(self.alloc_expr(
			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			},
			start.merge(end),
		))
	}

	fn parse_else_branch(&mut self) -> Result<Option<ExprId>, ()> {
		if !self.eat(Token::Else) {
			return Ok(None);
		}

		let expr_id = if self.at(Token::If) {
			self.parse_if_expr()?
		} else {
			let block = self.parse_block()?;
			let span = block.span;
			self.alloc_expr(ExprKind::Block(block), span)
		};
		Ok(Some(expr_id))
	}

	/// `MatchExpr = "match" ExprNoStruct "{" [ MatchArm { "," MatchArm } [ "," ] ] "}" ;`
	pub(crate) fn parse_match_expr(&mut self) -> Result<ExprId, ()> {
		let start = self.expect(Token::Match, "expected `match`")?.span;
		let scrutinee = self.parse_expr_no_struct()?;
		self.expect(Token::LBrace, "expected `{` after match target")?;

		let mut arms = Vec::new();
		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			match self.parse_match_arm() {
				Ok(arm) => {
					arms.push(arm);
					if !self.eat(Token::Comma) {
						break;
					}
				}
				Err(()) => {
					self.advance_until(MATCH_ARM_RECOVERY, RecoveryMode::Preserve);
					self.eat(Token::Comma);
				}
			}
		}

		let close = self.expect(Token::RBrace, "expected `}` after match arms")?;
		Ok(self.alloc_expr(ExprKind::Match { scrutinee, arms }, start.merge(close.span)))
	}

	/// `MatchArm = Pattern "=>" ( Block | Expr ) ;`
	fn parse_match_arm(&mut self) -> Result<MatchArm, ()> {
		let arm_start = self.span();
		let pattern = self.parse_pattern()?;
		self.expect(Token::FatArrow, "expected `=>` after match pattern")?;

		let body = if self.at(Token::LBrace) {
			let block = self.parse_block()?;
			let span = block.span;
			self.alloc_expr(ExprKind::Block(block), span)
		} else {
			self.parse_expr()?
		};

		let span = arm_start.merge(self.ast[body].span);
		Ok(MatchArm {
			pattern,
			body,
			span,
		})
	}
}
