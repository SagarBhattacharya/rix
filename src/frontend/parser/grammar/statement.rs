use crate::errors::ParseError;
use crate::frontend::ast::{AssignOp, ExprId, ExprKind, Span, StmtId, StmtKind};
use crate::frontend::lexer::Token;
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::recovery::STMT_RECOVERY;

impl Parser<'_, '_> {
	/// Parses either a statement (pushing it onto `stmts`) or a trailing expression
	/// before `}` (returning `Some(tail_expr)`).
	pub(crate) fn try_parse_tail_or_stmt(&mut self, stmts: &mut Vec<StmtId>) -> Option<ExprId> {
		match self.curr() {
			Token::Var
			| Token::Final
			| Token::While
			| Token::For
			| Token::Return
			| Token::Break
			| Token::Continue => {
				stmts.push(self.parse_stmt_recovered());
				None
			}
			_ => self.parse_expr_or_assign_stmt(stmts),
		}
	}

	fn parse_stmt_recovered(&mut self) -> StmtId {
		let start_pos = self.pos;
		let start = self.span().start;

		self.parse_stmt().unwrap_or_else(|()| {
			self.recover_from(start_pos, STMT_RECOVERY, true);
			let end = self.prev_span().end.max(start);
			self.alloc_stmt(StmtKind::Error, Span::new(start, end))
		})
	}

	/// `Stmt = VarDecl | WhileStmt | ForStmt | ReturnStmt | BreakStmt | ContinueStmt | ExprOrAssignStmt ;`
	fn parse_stmt(&mut self) -> Result<StmtId, ()> {
		match self.curr() {
			Token::Var | Token::Final => self.parse_var_decl(),
			Token::While => self.parse_while_stmt(),
			Token::For => self.parse_for_stmt(),
			Token::Return => self.parse_return_stmt(),
			Token::Break => self.parse_unit_stmt(StmtKind::Break, "expected `;` after `break`"),
			Token::Continue => self.parse_unit_stmt(StmtKind::Continue, "expected `;` after `continue`"),
			_ => unreachable!("parse_stmt called on non-keyword token"),
		}
	}

	fn parse_unit_stmt(&mut self, kind: StmtKind, semi_msg: &'static str) -> Result<StmtId, ()> {
		let start = self.bump().span;
		let semi = self.expect(Token::Semi, semi_msg)?;
		Ok(self.alloc_stmt(kind, start.merge(semi.span)))
	}

	/// `VarDecl = ( "var" | "final" ) IDENT [ ":" Type ] "=" Expr ";" ;`
	fn parse_var_decl(&mut self) -> Result<StmtId, ()> {
		let start_tok = self.bump();
		let is_final = start_tok.kind == Token::Final;
		let (name, _) = self.expect_ident("expected variable name")?;
		let type_ann = self
			.eat(Token::Colon)
			.then(|| self.parse_type_ann())
			.transpose()?;

		self.expect(Token::Eq, "expected `=` in variable declaration")?;
		let init = self.parse_expr()?;
		let semi = self.expect(Token::Semi, "expected `;` after variable declaration")?;

		Ok(self.alloc_stmt(
			StmtKind::VarDecl {
				is_final,
				name,
				type_ann,
				init,
			},
			start_tok.span.merge(semi.span),
		))
	}

	/// `WhileStmt = "while" ExprNoStruct Block ;`
	fn parse_while_stmt(&mut self) -> Result<StmtId, ()> {
		let start = self.expect(Token::While, "expected `while`")?.span;
		let cond = self.parse_expr_no_struct()?;
		let body = self.parse_block()?;
		let span = start.merge(body.span);
		Ok(self.alloc_stmt(StmtKind::While { cond, body }, span))
	}

	/// `ForStmt = "for" IDENT "in" ExprNoStruct Block ;`
	fn parse_for_stmt(&mut self) -> Result<StmtId, ()> {
		let start = self.expect(Token::For, "expected `for`")?.span;
		let (binding, _) = self.expect_ident("expected loop variable name after `for`")?;
		self.expect(Token::In, "expected `in` after loop variable")?;
		let iter = self.parse_expr_no_struct()?;
		let body = self.parse_block()?;
		let span = start.merge(body.span);
		Ok(self.alloc_stmt(
			StmtKind::For {
				binding,
				iter,
				body,
			},
			span,
		))
	}

	/// `ReturnStmt = "return" [ Expr ] ";" ;`
	fn parse_return_stmt(&mut self) -> Result<StmtId, ()> {
		let start = self.expect(Token::Return, "expected `return`")?.span;
		if self.eat(Token::Semi) {
			let span = start.merge(self.prev_span());
			return Ok(self.alloc_stmt(StmtKind::Return(None), span));
		}
		let expr = self.parse_expr()?;
		let semi = self.expect(Token::Semi, "expected `;` after return value")?;
		Ok(self.alloc_stmt(StmtKind::Return(Some(expr)), start.merge(semi.span)))
	}

	/// `ExprOrAssignStmt = Expr [ AssignOp Expr ] ";" | BlockExpr [ ";" ] ;`
	fn parse_expr_or_assign_stmt(&mut self, stmts: &mut Vec<StmtId>) -> Option<ExprId> {
		let start_pos = self.pos;
		let start = self.span().start;

		let Ok(expr) = self.parse_expr() else {
			self.recover_from(start_pos, STMT_RECOVERY, true);
			let end = self.prev_span().end.max(start);
			stmts.push(self.alloc_stmt(StmtKind::Error, Span::new(start, end)));
			return None;
		};

		if let Some(op) = self.eat_assign_op() {
			stmts.push(self.parse_assign_stmt(expr, op));
			return None;
		}

		self.finish_expr_stmt(expr, stmts)
	}

	fn parse_assign_stmt(&mut self, target: ExprId, op: AssignOp) -> StmtId {
		let target_span = self.ast[target].span;
		if !self.is_valid_assign_target(target) {
			self
				.diag
				.emit(ParseError::InvalidAssignTarget { span: target_span });
		}

		let Ok(value) = self.parse_expr() else {
			self.advance_until(STMT_RECOVERY, true);
			return self.alloc_stmt(StmtKind::Error, target_span);
		};

		let end_span = match self.expect(Token::Semi, "expected `;` after assignment") {
			Ok(semi) => semi.span,
			Err(()) => {
				self.advance_until(STMT_RECOVERY, true);
				self.ast[value].span
			}
		};

		let span = target_span.merge(end_span);
		self.alloc_stmt(StmtKind::Assign { target, op, value }, span)
	}

	fn finish_expr_stmt(&mut self, expr: ExprId, stmts: &mut Vec<StmtId>) -> Option<ExprId> {
		let expr_span = self.ast[expr].span;
		let is_block_expr = matches!(
			self.ast[expr].kind,
			ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
		);

		if self.eat(Token::Semi) {
			let span = expr_span.merge(self.prev_span());
			stmts.push(self.alloc_stmt(StmtKind::Expr(expr), span));
			None
		} else if self.at(Token::RBrace) {
			Some(expr)
		} else if is_block_expr {
			stmts.push(self.alloc_stmt(StmtKind::Expr(expr), expr_span));
			None
		} else {
			self.error_here("expected `;` after expression");
			self.advance_until(STMT_RECOVERY, true);
			stmts.push(self.alloc_stmt(StmtKind::Error, expr_span));
			None
		}
	}

	fn eat_assign_op(&mut self) -> Option<AssignOp> {
		let op = match self.curr() {
			Token::Eq => AssignOp::Assign,
			Token::PlusEq => AssignOp::AddAssign,
			Token::MinusEq => AssignOp::SubAssign,
			Token::StarEq => AssignOp::MulAssign,
			Token::SlashEq => AssignOp::DivAssign,
			_ => return None,
		};
		self.bump();
		Some(op)
	}

	#[inline]
	fn is_valid_assign_target(&self, expr: ExprId) -> bool {
		matches!(
			self.ast[expr].kind,
			ExprKind::Ident(_) | ExprKind::FieldAccess { .. } | ExprKind::Index { .. }
		)
	}
}
