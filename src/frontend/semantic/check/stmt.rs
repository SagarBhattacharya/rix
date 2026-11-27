use crate::frontend::ast::{AssignOp, Block, ExprId, ExprKind, StmtId, StmtKind};
use crate::frontend::semantic::check::{CheckCtx, LocalBinding};
use crate::frontend::semantic::tables::{RixType, SemaError, VarAccess};

impl CheckCtx<'_> {
	pub(super) fn check_block(&mut self, block: &Block) -> RixType {
		self.push_scope();
		for &stmt_id in &block.stmts {
			self.check_stmt(stmt_id);
		}
		let tail_ty = match block.tail_expr {
			Some(expr_id) => self.check_expr(expr_id),
			None => RixType::Unit,
		};
		self.pop_scope();
		tail_ty
	}

	fn check_stmt(&mut self, stmt_id: StmtId) {
		let stmt = &self.ast[stmt_id];
		match &stmt.kind {
			StmtKind::VarDecl {
				is_final,
				name,
				type_ann,
				init,
			} => {
				let init_ty = self.check_expr(*init);
				let declared_ty = match type_ann {
					Some(ann) => {
						let ann_ty = self.resolve_type_ann(ann);
						if !is_assignable(&ann_ty, &init_ty) {
							self.errors.push(SemaError::new(
								format!("mismatched types: expected `{ann_ty:?}`, found `{init_ty:?}`"),
								self.ast[*init].span,
							));
						}
						ann_ty
					}
					None => init_ty,
				};

				if let Some(prev) = self.current_binding(name) {
					let prev_span = match prev {
						LocalBinding::Immutable { span, .. } | LocalBinding::Mutable { span, .. } => *span,
						LocalBinding::Poisoned => stmt.span,
					};
					self.errors.push(SemaError::with_note(
						format!("`{name}` is already declared in this scope"),
						stmt.span,
						prev_span,
						"previously declared here",
					));
					self.bind(name.clone(), LocalBinding::Poisoned);
					return;
				}

				if *is_final {
					self.resolved.decl_access[stmt_id.index()] = Some(VarAccess::Immutable);
					self.bind(
						name.clone(),
						LocalBinding::Immutable {
							ty: declared_ty,
							span: stmt.span,
						},
					);
				} else {
					self.resolved.decl_access[stmt_id.index()] = Some(VarAccess::Mutable);
					self.bind(
						name.clone(),
						LocalBinding::Mutable {
							ty: declared_ty,
							span: stmt.span,
						},
					);
				}
			}

			StmtKind::Assign { target, op, value } => {
				self.check_assign(*target, *op, *value);
			}

			StmtKind::Expr(expr_id) => {
				self.check_expr(*expr_id);
			}

			StmtKind::Return(expr_opt) => {
				if let Some(expr_id) = expr_opt {
					self.check_expr(*expr_id);
				}
			}

			StmtKind::Break => {
				if self.loop_depth == 0 {
					self.errors.push(SemaError::new(
						"`break` used outside of a loop",
						stmt.span,
					));
				}
			}

			StmtKind::Continue => {
				if self.loop_depth == 0 {
					self.errors.push(SemaError::new(
						"`continue` used outside of a loop",
						stmt.span,
					));
				}
			}

			StmtKind::While { cond, body } => {
				let cond_ty = self.check_expr(*cond);
				if cond_ty != RixType::Bool && cond_ty != RixType::Unknown {
					self.errors.push(SemaError::new(
						format!("`while` condition must be `Bool`, found `{cond_ty:?}`"),
						self.ast[*cond].span,
					));
				}
				self.loop_depth += 1;
				self.check_block(body);
				self.loop_depth -= 1;
			}

			StmtKind::For {
				binding,
				iter,
				body,
			} => {
				let iter_ty = self.check_expr(*iter);
				let elem_ty = match iter_ty {
					RixType::List(elem) => *elem,
					RixType::Unknown => RixType::Unknown,
					other => {
						self.errors.push(SemaError::new(
							format!("cannot iterate over value of type `{other:?}`"),
							self.ast[*iter].span,
						));
						RixType::Unknown
					}
				};

				self.push_scope();
				self.bind(
					binding.clone(),
					LocalBinding::Immutable {
						ty: elem_ty,
						span: stmt.span,
					},
				);
				self.loop_depth += 1;
				self.check_block(body);
				self.loop_depth -= 1;
				self.pop_scope();
			}

			StmtKind::Error => {}
		}
	}

	fn check_assign(&mut self, target_id: ExprId, _op: AssignOp, value_id: ExprId) {
		let val_ty = self.check_expr(value_id);
		let target = &self.ast[target_id];

		match &target.kind {
			ExprKind::Ident(name) => match self.resolve(name).cloned() {
				Some(LocalBinding::Mutable { ty, .. }) => {
					self.record_ident_access(target_id, VarAccess::Mutable);
					self.resolved.set_type(target_id, ty.clone());
					if !is_assignable(&ty, &val_ty) {
						self.errors.push(SemaError::new(
							format!("cannot assign `{val_ty:?}` to variable `{name}` of type `{ty:?}`"),
							self.ast[value_id].span,
						));
					}
				}
				Some(LocalBinding::Immutable { span, .. }) => {
					self.errors.push(SemaError::with_note(
						format!("cannot assign to `final` variable `{name}`"),
						target.span,
						span,
						"declared as `final` here",
					));
				}
				Some(LocalBinding::Poisoned) => {}
				None => {
					self.errors.push(SemaError::new(
						format!("undefined variable `{name}`"),
						target.span,
					));
				}
			},

			ExprKind::FieldAccess { .. } => {
				let field_ty = self.check_expr(target_id);
				if !is_assignable(&field_ty, &val_ty) {
					self.errors.push(SemaError::new(
						format!("cannot assign `{val_ty:?}` to field of type `{field_ty:?}`"),
						self.ast[value_id].span,
					));
				}
			}

			ExprKind::Index { object, index } => {
				let elem_ty = self.check_index(target.span, *object, *index);
				self.resolved.set_type(target_id, elem_ty.clone());
				if !is_assignable(&elem_ty, &val_ty) {
					self.errors.push(SemaError::new(
						format!("cannot assign `{val_ty:?}` to list element of type `{elem_ty:?}`"),
						self.ast[value_id].span,
					));
				}
			}

			_ => {
				// Invalid lvalue already reported by parser; still check subexpressions.
				self.check_expr(target_id);
			}
		}
	}
}

#[inline]
pub(super) fn is_assignable(expected: &RixType, actual: &RixType) -> bool {
	match (expected, actual) {
		(RixType::Unknown, _) | (_, RixType::Unknown) => true,
		(RixType::List(e), RixType::List(a)) => is_assignable(e, a),
		_ => expected == actual,
	}
}