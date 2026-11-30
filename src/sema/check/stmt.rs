use crate::diagnostics::SemaError;
use crate::parser::frontend::ast::{AssignOp, Block, ExprId, ExprKind, StmtId, StmtKind};
use crate::sema::check::types::VarAccess;
use crate::sema::check::{Checker, LocalBinding};
use crate::sema::types::{TypeId, TypeKind};

impl Checker<'_> {
	pub(super) fn check_block(&mut self, block: &Block) -> TypeId {
		self.check_block_expected(block, TypeId::UNKNOWN)
	}

	pub(super) fn check_block_expected(&mut self, block: &Block, expected: TypeId) -> TypeId {
		self.push_scope();
		let mut diverges = false;
		let mut warned_unreachable = false;

		for &stmt_id in &block.stmts {
			if diverges && !warned_unreachable {
				self.errors.push(SemaError::UnreachableCode {
					span: self.ast[stmt_id].span,
				});
				warned_unreachable = true;
			}
			if self.check_stmt(stmt_id) == TypeId::NEVER {
				diverges = true;
			}
		}

		let tail_ty = match block.tail_expr {
			Some(expr_id) => {
				if diverges && !warned_unreachable {
					self.errors.push(SemaError::UnreachableCode {
						span: self.ast[expr_id].span,
					});
				}
				let ty = self.check_expr_expected(expr_id, expected);
				if diverges { TypeId::NEVER } else { ty }
			}
			None if diverges => TypeId::NEVER,
			None => TypeId::UNIT,
		};
		self.pop_scope();
		tail_ty
	}

	fn check_stmt(&mut self, stmt_id: StmtId) -> TypeId {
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
						if !self.registry.is_assignable(expected, actual) {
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
					return TypeId::UNIT;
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
				TypeId::UNIT
			}

			StmtKind::Assign { target, op, value } => {
				self.check_assign(*target, *op, *value);
				TypeId::UNIT
			}

			StmtKind::Expr(expr_id) => self.check_expr(*expr_id),

			StmtKind::While { cond, body } => {
				let cond_ty = self.check_expr(*cond);
				if !matches!(cond_ty, TypeId::BOOL | TypeId::UNKNOWN | TypeId::NEVER) {
					self.errors.push(SemaError::WhileCondNotBool {
						found: self.ty_name(cond_ty),
						span: self.ast[*cond].span,
					});
				}

				self.loop_depth += 1;
				self.check_block(body);
				self.loop_depth -= 1;
				TypeId::UNIT
			}

			StmtKind::For {
				binding,
				iter,
				body,
			} => {
				let iter_ty = self.check_expr(*iter);
				let elem_ty = match self.registry.types.kind(iter_ty) {
					TypeKind::List(elem) => elem,
					TypeKind::Unknown | TypeKind::Never => TypeId::UNKNOWN,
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
				TypeId::UNIT
			}

			StmtKind::Error => TypeId::UNIT,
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
					if !self.registry.is_assignable(ty, val_ty) {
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
				if !self.registry.is_assignable(field_ty, val_ty) {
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
				if !self.registry.is_assignable(elem_ty, val_ty) {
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
