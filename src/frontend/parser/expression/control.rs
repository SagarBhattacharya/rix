use crate::frontend::ast::{Block, Expr, ExprKind, MatchArm};
use crate::frontend::lexer::Token;
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::recovery::TokenSet;

const MATCH_ARM_RECOVERY: TokenSet = TokenSet::new(&[Token::Comma, Token::RBrace]);

impl<'src> Parser<'src> {
	/// `Block = "{" { Stmt } [ Expr ] "}" ;`
	pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
		let open = self.expect(Token::LBrace, "expected `{`")?;
		let mut stmts = Vec::new();
		let mut tail_expr = None;

		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			if let Some(tail) = self.try_parse_tail_or_stmt(&mut stmts) {
				tail_expr = Some(Box::new(tail));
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
	pub(crate) fn parse_if_expr(&mut self) -> Result<Expr, ()> {
		let start = self.expect(Token::If, "expected `if`")?.span;
		let cond = self.parse_expr_no_struct()?;
		let then_branch = self.parse_block()?;
		let else_branch = self.parse_else_branch()?;
		let end = else_branch.as_ref().map_or(then_branch.span, |e| e.span);

		Ok(Expr {
			kind: ExprKind::If {
				cond: Box::new(cond),
				then_branch,
				else_branch,
			},
			span: start.merge(end),
		})
	}

	fn parse_else_branch(&mut self) -> Result<Option<Box<Expr>>, ()> {
		if !self.eat(Token::Else) {
			return Ok(None);
		}

		let expr = if self.at(Token::If) {
			self.parse_if_expr()?
		} else {
			let block = self.parse_block()?;
			let span = block.span;
			Expr {
				kind: ExprKind::Block(block),
				span,
			}
		};
		Ok(Some(Box::new(expr)))
	}

	/// `MatchExpr = "match" ExprNoStruct "{" [ MatchArm { "," MatchArm } [ "," ] ] "}" ;`
	pub(crate) fn parse_match_expr(&mut self) -> Result<Expr, ()> {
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
					self.advance_until(MATCH_ARM_RECOVERY, false);
					self.eat(Token::Comma);
				}
			}
		}

		let close = self.expect(Token::RBrace, "expected `}` after match arms")?;
		Ok(Expr {
			kind: ExprKind::Match {
				scrutinee: Box::new(scrutinee),
				arms,
			},
			span: start.merge(close.span),
		})
	}

	/// `MatchArm = Pattern "=>" ( Block | Expr ) ;`
	fn parse_match_arm(&mut self) -> Result<MatchArm, ()> {
		let arm_start = self.span();
		let pattern = self.parse_pattern()?;
		self.expect(Token::FatArrow, "expected `=>` after match pattern")?;

		let body = if self.at(Token::LBrace) {
			let block = self.parse_block()?;
			let span = block.span;
			Expr {
				kind: ExprKind::Block(block),
				span,
			}
		} else {
			self.parse_expr()?
		};

		let span = arm_start.merge(body.span);
		Ok(MatchArm {
			pattern,
			body,
			span,
		})
	}
}