use crate::diagnostics::ParseError;
use crate::parser::components::expression::ExprParser;
use crate::parser::components::TypeParser;
use crate::parser::engine::ParseContext;
use crate::parser::engine::recovery::{RecoveryMode, STMT_RECOVERY};
use crate::parser::frontend::ast::{AssignOp, Block, ExprId, ExprKind, Span, StmtId, StmtKind};
use crate::parser::frontend::lexer::Token;

pub struct StmtParser;

impl StmtParser {
	/// `Block = "{" { Stmt } [ Expr ] "}" ;`
	pub fn parse_block(ctx: &mut ParseContext) -> Result<Block, ()> {
		let open = ctx.expect(Token::LBrace, "expected `{`")?;
		let mut stmts = Vec::new();
		let mut tail_expr = None;

		while !ctx.at(Token::RBrace) && !ctx.at(Token::Eof) {
			if let Some(tail) = Self::try_parse_tail_or_stmt(ctx, &mut stmts) {
				tail_expr = Some(tail);
				break;
			}
		}

		let close = ctx.expect(Token::RBrace, "expected `}` to close block")?;
		Ok(Block {
			stmts,
			tail_expr,
			span: open.span.merge(close.span),
		})
	}

	/// Parses either a statement (pushing it onto `stmts`) or a trailing expression
	/// before `}` (returning `Some(tail_expr)`).
	fn try_parse_tail_or_stmt(
		ctx: &mut ParseContext,
		stmts: &mut Vec<StmtId>
	) -> Option<ExprId> {
		match ctx.curr() {
			Token::Var | Token::Final | Token::While | Token::For => {
				stmts.push(Self::parse_stmt_recovered(ctx));
				None
			}
			_ => Self::parse_expr_or_assign_stmt(ctx, stmts),
		}
	}

	fn parse_stmt_recovered(ctx: &mut ParseContext) -> StmtId {
		let start_pos = ctx.cursor.position();
		let start = ctx.cursor.span().start;

		Self::parse_stmt(ctx).unwrap_or_else(|()| {
			ctx.recover_from(start_pos, STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);
			let end = ctx.cursor.prev_span().end.max(start);
			ctx.ast.alloc_stmt(StmtKind::Error, Span::new(start, end))
		})
	}

	/// `Stmt = VarDecl | WhileStmt | ForStmt | ExprOrAssignStmt ;`
	fn parse_stmt(ctx: &mut ParseContext) -> Result<StmtId, ()> {
		match ctx.curr() {
			Token::Var | Token::Final => Self::parse_var_decl(ctx),
			Token::While => Self::parse_while_stmt(ctx),
			Token::For => Self::parse_for_stmt(ctx),
			_ => unreachable!("parse_stmt called on non-keyword token"),
		}
	}

	/// `VarDecl = ( "var" | "final" ) IDENT [ ":" Type ] "=" Expr ";" ;`
	fn parse_var_decl(ctx: &mut ParseContext) -> Result<StmtId, ()> {
		let start_tok = ctx.cursor.bump();
		let is_final = start_tok.kind == Token::Final;
		let (name, _) = ctx.expect_ident("expected variable name")?;

		let type_ann = ctx
			.cursor
			.eat(Token::Colon)
			.then(|| TypeParser::parse_type_ann(ctx))
			.transpose()?;

		ctx.expect(Token::Eq, "expected `=` in variable declaration")?;
		let init = ExprParser::parse(ctx, true)?;
		let semi = ctx.expect(Token::Semi, "expected `;` after variable declaration")?;

		Ok(ctx.ast.alloc_stmt(
			StmtKind::VarDecl { is_final, name, type_ann, init },
			start_tok.span.merge(semi.span),
		))
	}

	/// `WhileStmt = "while" ExprNoStruct Block ;`
	fn parse_while_stmt(ctx: &mut ParseContext) -> Result<StmtId, ()> {
		let start = ctx.expect(Token::While, "expected `while`")?.span;
		let cond = ExprParser::parse(ctx, false)?;

		let body = Self::parse_block(ctx)?;
		let span = start.merge(body.span);
		Ok(ctx.ast.alloc_stmt(StmtKind::While { cond, body }, span))
	}

	/// `ForStmt = "for" IDENT "in" ExprNoStruct Block ;`
	fn parse_for_stmt(ctx: &mut ParseContext) -> Result<StmtId, ()> {
		let start = ctx.expect(Token::For, "expected `for`")?.span;
		let (binding, _) = ctx.expect_ident("expected loop variable name after `for`")?;
		ctx.expect(Token::In, "expected `in` after loop variable")?;

		let iter = ExprParser::parse(ctx, false)?;
		let body = Self::parse_block(ctx)?;
		let span = start.merge(body.span);

		Ok(ctx.ast.alloc_stmt(
			StmtKind::For { binding, iter, body },
			span,
		))
	}

	/// `ExprOrAssignStmt = Expr [ AssignOp Expr ] ";" | BlockExpr [ ";" ] ;`
	fn parse_expr_or_assign_stmt(
		ctx: &mut ParseContext,
		stmts: &mut Vec<StmtId>
	) -> Option<ExprId> {
		let start_pos = ctx.cursor.position();
		let start = ctx.cursor.span().start;

		let Ok(expr) = ExprParser::parse(ctx, true) else {
			ctx.recover_from(start_pos, STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);
			let end = ctx.cursor.prev_span().end.max(start);
			stmts.push(ctx.ast.alloc_stmt(StmtKind::Error, Span::new(start, end)));
			return None;
		};

		if let Some(op) = Self::eat_assign_op(ctx) {
			stmts.push(Self::parse_assign_stmt(ctx, expr, op));
			return None;
		}

		Self::finish_expr_stmt(ctx, expr, stmts)
	}

	fn parse_assign_stmt(
		ctx: &mut ParseContext,
		target: ExprId,
		op: AssignOp
	) -> StmtId {
		let target_span = ctx.ast[target].span;
		if !Self::is_valid_assign_target(ctx, target) {
			ctx.diag.emit(ParseError::InvalidAssignTarget {
				span: target_span
			});
		}

		let Ok(value) = ExprParser::parse(ctx, true) else {
			ctx.advance_until(STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);
			return ctx.ast.alloc_stmt(StmtKind::Error, target_span);
		};

		let end_span = match ctx.expect(
			Token::Semi,
			"expected `;` after assignment"
		) {
			Ok(semi) => semi.span,
			Err(()) => {
				ctx.advance_until(STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);
				ctx.ast[value].span
			}
		};

		let span = target_span.merge(end_span);
		ctx.ast.alloc_stmt(StmtKind::Assign { target, op, value }, span)
	}

	fn finish_expr_stmt(
		ctx: &mut ParseContext,
		expr: ExprId,
		stmts: &mut Vec<StmtId>
	) -> Option<ExprId> {
		let expr_span = ctx.ast[expr].span;
		let is_block_expr = matches!(
			ctx.ast[expr].kind,
			ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
		);

		if ctx.cursor.eat(Token::Semi) {
			let span = expr_span.merge(ctx.cursor.prev_span());
			stmts.push(ctx.ast.alloc_stmt(StmtKind::Expr(expr), span));
			None
		} else if ctx.at(Token::RBrace) {
			Some(expr)
		} else if is_block_expr {
			stmts.push(ctx.ast.alloc_stmt(StmtKind::Expr(expr), expr_span));
			None
		} else {
			ctx.error_here("expected `;` after expression");
			ctx.advance_until(STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);
			stmts.push(ctx.ast.alloc_stmt(StmtKind::Error, expr_span));
			None
		}
	}

	fn eat_assign_op(ctx: &mut ParseContext, ) -> Option<AssignOp> {
		let op = match ctx.curr() {
			Token::Eq => AssignOp::Assign,
			Token::PlusEq => AssignOp::AddAssign,
			Token::MinusEq => AssignOp::SubAssign,
			Token::StarEq => AssignOp::MulAssign,
			Token::SlashEq => AssignOp::DivAssign,
			_ => return None,
		};
		ctx.cursor.bump();
		Some(op)
	}

	#[inline]
	fn is_valid_assign_target(
		ctx: &mut ParseContext,
		expr: ExprId
	) -> bool {
		matches!(
			ctx.ast[expr].kind,
			ExprKind::Ident(_) | ExprKind::FieldAccess { .. } | ExprKind::Index { .. }
		)
	}
}