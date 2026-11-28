use crate::errors::SemaError;
use crate::frontend::ast::{AssignOp, Block, ExprId, ExprKind, StmtId, StmtKind};
use crate::frontend::semantic::check::types::VarAccess;
use crate::frontend::semantic::check::{Checker, LocalBinding};
use crate::frontend::semantic::collect::types::{TypeId, TypeKind};

impl Checker<'_> {
	pub(super) fn check_block(&mut self, block: &Block) -> TypeId {
		self.check_block_expected(block, TypeId::UNKNOWN)
	}

	pub(super) fn check_block_expected(&mut self, block: &Block, expected: TypeId) -> TypeId {
		self.push_scope();
		for &stmt_id in &block.stmts {
			self.check_stmt(stmt_id);
		}
		let tail_ty = match block.tail_expr {
			Some(expr_id) => self.check_expr_expected(expr_id, expected),
			None => TypeId::UNIT,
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
				let declared_ty = match type_ann {
					Some(ann) => {
						let expected = self.resolve_ann(ann);
						let actual = self.check_expr_expected(*init, expected);
						if !self.env.is_assignable(expected, actual) {
							self.errors.push(SemaError::TypeMismatch {
								expected: self.ty_name(expected),
								found: self.ty_name(actual),
								span: self.ast[*init].span,
							});
						}
						expected
					}
					None => self.check_expr(*init),
				};

				if let Some(prev) = self.current_binding(*name) {
					let prev_span = match prev {
						LocalBinding::Immutable { span, .. } | LocalBinding::Mutable { span, .. } => span,
						LocalBinding::Poisoned => stmt.span,
					};
					self.errors.push(SemaError::DuplicateLocal {
						name: self.sym_name(*name).to_string(),
						span: stmt.span,
						first_defined: prev_span,
					});
					self.bind(*name, LocalBinding::Poisoned);
					return;
				}

				if *is_final {
					self.decl_access[stmt_id] = Some(VarAccess::Immutable);
					self.bind(
						*name,
						LocalBinding::Immutable {
							ty: declared_ty,
							span: stmt.span,
						},
					);
				} else {
					self.decl_access[stmt_id] = Some(VarAccess::Mutable);
					self.bind(
						*name,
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
					let actual = self.check_expr_expected(*expr_id, self.current_ret_ty);
					if !self.env.is_assignable(self.current_ret_ty, actual) {
						self.errors.push(SemaError::TypeMismatch {
							expected: self.ty_name(self.current_ret_ty),
							found: self.ty_name(actual),
							span: self.ast[*expr_id].span,
						});
					}
				} else {
					let ctor = match self.env.types.kind(self.current_ret_ty) {
						TypeKind::Option(inner) if self.env.is_assignable(inner, TypeId::UNIT) => {
							Some(crate::frontend::semantic::check::types::ImplicitEnumCtor::OptionSome)
						}
						TypeKind::Result { ok, .. } if self.env.is_assignable(ok, TypeId::UNIT) => {
							Some(crate::frontend::semantic::check::types::ImplicitEnumCtor::ResultOk)
						}
						_ => None,
					};
					if let Some(ctor) = ctor {
						self.implicit_return_ctors[stmt_id] = Some(ctor);
					} else if !self.env.is_assignable(self.current_ret_ty, TypeId::UNIT) {
						self.errors.push(SemaError::TypeMismatch {
							expected: self.ty_name(self.current_ret_ty),
							found: self.ty_name(TypeId::UNIT),
							span: stmt.span,
						});
					}
				}
			}

			StmtKind::Break => {
				if self.loop_depth == 0 {
					self
						.errors
						.push(SemaError::BreakOutsideLoop { span: stmt.span });
				}
			}

			StmtKind::Continue => {
				if self.loop_depth == 0 {
					self
						.errors
						.push(SemaError::ContinueOutsideLoop { span: stmt.span });
				}
			}

			StmtKind::While { cond, body } => {
				let cond_ty = self.check_expr(*cond);
				if cond_ty != TypeId::BOOL && cond_ty != TypeId::UNKNOWN {
					self.errors.push(SemaError::WhileCondNotBool {
						found: self.ty_name(cond_ty),
						span: self.ast[*cond].span,
					});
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
				let elem_ty = match self.env.types.kind(iter_ty) {
					TypeKind::List(elem) => elem,
					TypeKind::Unknown => TypeId::UNKNOWN,
					_ => {
						self.errors.push(SemaError::NotIterable {
							found: self.ty_name(iter_ty),
							span: self.ast[*iter].span,
						});
						TypeId::UNKNOWN
					}
				};

				self.push_scope();
				self.bind(
					*binding,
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

	fn check_assign(&mut self, target_id: ExprId, op: AssignOp, value_id: ExprId) {
		let target = &self.ast[target_id];

		match &target.kind {
			ExprKind::Ident(name) => match self.resolve(*name) {
				Some(LocalBinding::Mutable { ty, .. }) => {
					self.record_ident_access(target_id, VarAccess::Mutable);
					self.expr_types[target_id] = ty;
					let val_ty = if op == AssignOp::Assign {
						self.check_expr_expected(value_id, ty)
					} else {
						self.check_expr(value_id)
					};
					if !self.env.is_assignable(ty, val_ty) {
						self.errors.push(SemaError::AssignVarTypeMismatch {
							name: self.sym_name(*name).to_string(),
							expected: self.ty_name(ty),
							found: self.ty_name(val_ty),
							span: self.ast[value_id].span,
						});
					}
				}
				Some(LocalBinding::Immutable { span, .. }) => {
					self.check_expr(value_id);
					self.errors.push(SemaError::AssignToFinal {
						name: self.sym_name(*name).to_string(),
						span: target.span,
						declared_at: span,
					});
				}
				Some(LocalBinding::Poisoned) => {
					self.check_expr(value_id);
				}
				None => {
					self.check_expr(value_id);
					self.errors.push(SemaError::UndefinedVariable {
						name: self.sym_name(*name).to_string(),
						span: target.span,
					});
				}
			},

			ExprKind::FieldAccess { .. } => {
				let field_ty = self.check_expr(target_id);
				let val_ty = if op == AssignOp::Assign {
					self.check_expr_expected(value_id, field_ty)
				} else {
					self.check_expr(value_id)
				};
				if !self.env.is_assignable(field_ty, val_ty) {
					self.errors.push(SemaError::AssignFieldTypeMismatch {
						expected: self.ty_name(field_ty),
						found: self.ty_name(val_ty),
						span: self.ast[value_id].span,
					});
				}
			}

			ExprKind::Index { object, index } => {
				let elem_ty = self.check_index(target.span, *object, *index);
				self.expr_types[target_id] = elem_ty;
				let val_ty = if op == AssignOp::Assign {
					self.check_expr_expected(value_id, elem_ty)
				} else {
					self.check_expr(value_id)
				};
				if !self.env.is_assignable(elem_ty, val_ty) {
					self.errors.push(SemaError::AssignIndexTypeMismatch {
						expected: self.ty_name(elem_ty),
						found: self.ty_name(val_ty),
						span: self.ast[value_id].span,
					});
				}
			}

			_ => {
				self.check_expr(target_id);
				self.check_expr(value_id);
			}
		}
	}
}
