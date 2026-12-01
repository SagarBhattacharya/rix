use crate::parser::components::expression::ExprParser;
use crate::parser::components::pattern::PatternParser;
use crate::parser::components::statement::StmtParser;
use crate::parser::engine::ParseContext;
use crate::parser::engine::recovery::{RecoveryMode, MATCH_ARM_RECOVERY};
use crate::parser::frontend::ast::{ExprId, ExprKind, MatchArm};
use crate::parser::frontend::lexer::Token;

pub struct ControlParser;

impl ControlParser {
	/// `IfExpr = "if" ExprNoStruct Block [ "else" ( IfExpr | Block ) ] ;`
	pub(crate) fn parse_if_expr(ctx: &mut ParseContext) -> Result<ExprId, ()> {
		let start = ctx.expect(Token::If, "expected `if`")?.span;
		let cond = ExprParser::parse(ctx, false)?;
		
		let then_branch = StmtParser::parse_block(ctx)?;
		let else_branch = Self::parse_else_branch(ctx)?;
		let end = else_branch.map_or(
			then_branch.span, 
			|id| ctx.ast[id].span
		);

		Ok(ctx.ast.alloc_expr(
			ExprKind::If { cond, then_branch, else_branch },
			start.merge(end),
		))
	}

	fn parse_else_branch(
		ctx: &mut ParseContext
	) -> Result<Option<ExprId>, ()> {
		if !ctx.cursor.eat(Token::Else) {
			return Ok(None);
		}

		let expr_id = if ctx.at(Token::If) {
			Self::parse_if_expr(ctx)?
		} else {
			let block = StmtParser::parse_block(ctx)?;
			let span = block.span;
			ctx.ast.alloc_expr(ExprKind::Block(block), span)
		};
		Ok(Some(expr_id))
	}

	/// `MatchExpr = "match" ExprNoStruct "{" [ MatchArm { "," MatchArm } [ "," ] ] "}" ;`
	pub fn parse_match_expr(
		ctx: &mut ParseContext
	) -> Result<ExprId, ()> {
		let start = ctx.expect(Token::Match, "expected `match`")?.span;
		let scrutinee = ExprParser::parse(ctx, false)?;
		ctx.expect(Token::LBrace, "expected `{` after match target")?;

		let mut arms = Vec::new();
		while !ctx.at(Token::RBrace) && !ctx.at(Token::Eof) {
			match Self::parse_match_arm(ctx) {
				Ok(arm) => {
					arms.push(arm);
					if !ctx.cursor.eat(Token::Comma) {
						break;
					}
				}
				Err(()) => {
					ctx.advance_until(MATCH_ARM_RECOVERY, RecoveryMode::Preserve);
					ctx.cursor.eat(Token::Comma);
				}
			}
		}

		let close = ctx.expect(Token::RBrace, "expected `}` after match arms")?;
		Ok(ctx.ast.alloc_expr(
			ExprKind::Match { scrutinee, arms },
			start.merge(close.span)
		))
	}

	/// `MatchArm = Pattern "=>" ( Block | Expr ) ;`
	fn parse_match_arm(ctx: &mut ParseContext) -> Result<MatchArm, ()> {
		let arm_start = ctx.cursor.span();
		let pattern = PatternParser::parse(ctx)?;
		ctx.expect(Token::FatArrow, "expected `=>` after match pattern")?;

		let body = if ctx.at(Token::LBrace) {
			let block = StmtParser::parse_block(ctx)?;
			let span = block.span;
			ctx.ast.alloc_expr(ExprKind::Block(block), span)
		} else {
			ExprParser::parse(ctx, true)?
		};

		let span = arm_start.merge(ctx.ast[body].span);
		Ok(MatchArm { pattern, body, span })
	}
}