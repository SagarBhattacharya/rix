use crate::ast::{AssignOp, Block, ExprKind, Stmt, StmtKind};
use crate::lexer::Token;
use crate::parser::Parser;

impl<'src> Parser<'src> {
	pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
		let open = self.expect(Token::LBrace, "expected `{`")?;
		let mut stmts = Vec::new();
		let mut tail_expr = None;

		while !self.at(Token::RBrace) && !self.at(Token::Eof) {
			match self.curr() {
				Token::Var | Token::Final => match self.parse_var_decl() {
					Ok(stmt) => stmts.push(stmt),
					Err(()) => {
						let span = self.span();
						self.synchronize();
						stmts.push(Stmt {
							kind: StmtKind::Error,
							span,
						});
					}
				},

				Token::While => match self.parse_while_stmt() {
					Ok(stmt) => stmts.push(stmt),
					Err(()) => {
						let span = self.span();
						self.synchronize();
						stmts.push(Stmt {
							kind: StmtKind::Error,
							span,
						});
					}
				},

				Token::For => match self.parse_for_stmt() {
					Ok(stmt) => stmts.push(stmt),
					Err(()) => {
						let span = self.span();
						self.synchronize();
						stmts.push(Stmt {
							kind: StmtKind::Error,
							span,
						});
					}
				},

				Token::Return => match self.parse_return_stmt() {
					Ok(stmt) => stmts.push(stmt),
					Err(()) => {
						let span = self.span();
						self.synchronize();
						stmts.push(Stmt {
							kind: StmtKind::Error,
							span,
						});
					}
				},

				Token::Break => {
					let tok = self.bump();
					let end = self
						.expect(Token::Semi, "expected `;` after `break`")?
						.span
						.end;
					stmts.push(Stmt {
						kind: StmtKind::Break,
						span: tok.span.start..end,
					});
				}

				Token::Continue => {
					let tok = self.bump();
					let end = self
						.expect(Token::Semi, "expected `;` after `continue`")?
						.span
						.end;
					stmts.push(Stmt {
						kind: StmtKind::Continue,
						span: tok.span.start..end,
					});
				}

				_ => {
					let expr = match self.parse_expr() {
						Ok(e) => e,
						Err(()) => {
							let span = self.span();
							self.synchronize();
							stmts.push(Stmt {
								kind: StmtKind::Error,
								span,
							});
							continue;
						}
					};

					// Assignment statement: `target = value;`
					if let Some(op) = self.eat_assign_op() {
						let value = match self.parse_expr() {
							Ok(v) => v,
							Err(()) => {
								let span = expr.span;
								self.synchronize();
								stmts.push(Stmt {
									kind: StmtKind::Error,
									span,
								});
								continue;
							}
						};
						let end = match self.expect(Token::Semi, "expected `;` after assignment") {
							Ok(semi) => semi.span.end,
							Err(()) => {
								self.synchronize();
								value.span.end
							}
						};
						let span = expr.span.start..end;
						stmts.push(Stmt {
							kind: StmtKind::Assign {
								target: expr,
								op,
								value,
							},
							span,
						});
						continue;
					}

					let is_block_expr = matches!(
                        expr.kind,
                        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
                    );

					if self.eat(Token::Semi) {
						let span = expr.span.start..self.prev_span().end;
						stmts.push(Stmt {
							kind: StmtKind::Expr(expr),
							span,
						});
					} else if self.at(Token::RBrace) {
						// Final expression without `;` is the block's return value
						tail_expr = Some(Box::new(expr));
						break;
					} else if is_block_expr {
						// `if` / `match` / `{ ... }` in statement position does not require `;`
						let span = expr.span.clone();
						stmts.push(Stmt {
							kind: StmtKind::Expr(expr),
							span,
						});
					} else {
						self.error_here("expected `;` after expression");
						let span = expr.span;
						self.synchronize();
						stmts.push(Stmt {
							kind: StmtKind::Error,
							span,
						});
					}
				}
			}
		}

		let close = self.expect(Token::RBrace, "expected `}` to close block")?;
		Ok(Block {
			stmts,
			tail_expr,
			span: open.span.start..close.span.end,
		})
	}

	fn parse_var_decl(&mut self) -> Result<Stmt, ()> {
		let start_tok = self.bump();
		let is_final = start_tok.kind == Token::Final;
		let (name, _) = self.expect_ident("expected variable name")?;

		let type_ann = if self.eat(Token::Colon) {
			Some(self.parse_type_ann()?)
		} else {
			None
		};

		self.expect(Token::Eq, "expected `=` in variable declaration")?;
		let init = self.parse_expr()?;
		let semi = self.expect(Token::Semi, "expected `;` after variable declaration")?;

		Ok(Stmt {
			kind: StmtKind::VarDecl {
				is_final,
				name,
				type_ann,
				init,
			},
			span: start_tok.span.start..semi.span.end,
		})
	}

	fn parse_while_stmt(&mut self) -> Result<Stmt, ()> {
		let start = self.expect(Token::While, "expected `while`")?.span.start;
		let cond = self.parse_expr_no_struct()?;
		let body = self.parse_block()?;
		let end = body.span.end;
		Ok(Stmt {
			kind: StmtKind::While { cond, body },
			span: start..end,
		})
	}

	fn parse_for_stmt(&mut self) -> Result<Stmt, ()> {
		let start = self.expect(Token::For, "expected `for`")?.span.start;
		let (binding, _) = self.expect_ident("expected loop variable name after `for`")?;
		self.expect(Token::In, "expected `in` after loop variable")?;
		let iter = self.parse_expr_no_struct()?;
		let body = self.parse_block()?;
		let end = body.span.end;
		Ok(Stmt {
			kind: StmtKind::For {
				binding,
				iter,
				body,
			},
			span: start..end,
		})
	}

	fn parse_return_stmt(&mut self) -> Result<Stmt, ()> {
		let start = self.expect(Token::Return, "expected `return`")?.span.start;
		if self.eat(Token::Semi) {
			return Ok(Stmt {
				kind: StmtKind::Return(None),
				span: start..self.prev_span().end,
			});
		}
		let expr = self.parse_expr()?;
		let semi = self.expect(Token::Semi, "expected `;` after return value")?;
		Ok(Stmt {
			kind: StmtKind::Return(Some(expr)),
			span: start..semi.span.end,
		})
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
}