use rustc_hash::FxHashSet;

use crate::errors::SemaError;
use crate::frontend::ast::{BinaryOp, ExprId, ExprKind, FieldInit, Span, Symbol, UnaryOp};
use crate::frontend::semantic::check::types::{TryKind, VarAccess};
use crate::frontend::semantic::check::{Checker, LocalBinding};
use crate::frontend::semantic::collect::types::{TypeId, TypeKind};

impl Checker<'_> {
	pub(super) fn check_expr(&mut self, expr_id: ExprId) -> TypeId {
		let ty = self.eval_expr(expr_id);
		self.expr_types[expr_id] = ty;
		ty
	}

	fn eval_expr(&mut self, expr_id: ExprId) -> TypeId {
		let expr = &self.ast[expr_id];
		match &expr.kind {
			ExprKind::Int(_) => TypeId::INT,
			ExprKind::Float(_) => TypeId::FLOAT,
			ExprKind::Bool(_) => TypeId::BOOL,
			ExprKind::Str(_) => TypeId::STR,

			ExprKind::Ident(name) => match self.resolve(*name) {
				Some(LocalBinding::Immutable { ty, .. }) => {
					self.record_ident_access(expr_id, VarAccess::Immutable);
					ty
				}
				Some(LocalBinding::Mutable { ty, .. }) => {
					self.record_ident_access(expr_id, VarAccess::Mutable);
					ty
				}
				Some(LocalBinding::Poisoned) => TypeId::UNKNOWN,
				None => {
					self.errors.push(SemaError::UndefinedVariable {
						name: self.sym_name(*name).to_string(),
						span: expr.span,
					});
					TypeId::UNKNOWN
				}
			},

			ExprKind::Unary { op, expr: inner } => {
				let inner_ty = self.check_expr(*inner);
				match op {
					UnaryOp::Neg => {
						if !matches!(inner_ty, TypeId::INT | TypeId::FLOAT | TypeId::UNKNOWN) {
							self.errors.push(SemaError::InvalidUnaryOperand {
								op: "-",
								found: self.ty_name(inner_ty),
								span: expr.span,
							});
						}
						inner_ty
					}
					UnaryOp::Not => {
						if !matches!(inner_ty, TypeId::BOOL | TypeId::UNKNOWN) {
							self.errors.push(SemaError::InvalidUnaryOperand {
								op: "!",
								found: self.ty_name(inner_ty),
								span: expr.span,
							});
						}
						TypeId::BOOL
					}
					UnaryOp::Move => inner_ty,
				}
			}

			ExprKind::Binary { lhs, op, rhs } => self.check_binary(*lhs, *op, *rhs),

			ExprKind::Call { callee, args } => self.check_call(expr_id, *callee, args),

			ExprKind::PathCall {
				qualifier,
				member,
				args,
			} => self.check_path_call(expr_id, *qualifier, *member, args),

			ExprKind::MethodCall {
				receiver,
				method,
				args,
			} => self.check_method_call(expr_id, *receiver, *method, args),

			ExprKind::Block(block) => self.check_block(block),

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => {
				let cond_ty = self.check_expr(*cond);
				if cond_ty != TypeId::BOOL && cond_ty != TypeId::UNKNOWN {
					self.errors.push(SemaError::IfCondNotBool {
						found: self.ty_name(cond_ty),
						span: self.ast[*cond].span,
					});
				}
				let then_ty = self.check_block(then_branch);
				match else_branch {
					Some(else_id) => {
						let else_ty = self.check_expr(*else_id);
						self.env.unify(then_ty, else_ty)
					}
					None => TypeId::UNIT,
				}
			}

			ExprKind::StructInit { name, fields } => self.check_struct_init(expr.span, *name, fields),

			ExprKind::FieldAccess { object, field } => {
				let obj_ty = self.check_expr(*object);
				if let TypeKind::Struct(type_id) = self.env.types.kind(obj_ty) {
					let struct_info = self.env.struct_defs.values().find(|s| s.type_id == type_id);
					if let Some(info) = struct_info {
						return match info.fields.get(field) {
							Some(&field_ty) => field_ty,
							None => {
								self.errors.push(SemaError::NoSuchField {
									field: self.sym_name(*field).to_string(),
									span: expr.span,
								});
								TypeId::UNKNOWN
							}
						};
					}
				}
				TypeId::UNKNOWN
			}

			ExprKind::EnumInit {
				enum_name,
				variant,
				payload,
			} => self.check_enum_init(expr.span, *enum_name, *variant, payload),

			ExprKind::Match { scrutinee, arms } => self.check_match(expr_id, *scrutinee, arms),

			ExprKind::List(items) => self.check_list_literal(items),

			ExprKind::Index { object, index } => self.check_index(expr.span, *object, *index),

			ExprKind::Try(inner) => self.check_try(expr_id, expr.span, *inner),

			ExprKind::Error => TypeId::UNKNOWN,
		}
	}

	fn check_try(&mut self, expr_id: ExprId, span: Span, inner: ExprId) -> TypeId {
		let inner_ty = self.check_expr(inner);
		match (
			self.env.types.kind(inner_ty),
			self.env.types.kind(self.current_ret_ty),
		) {
			(TypeKind::Option(ok_ty), TypeKind::Option(_) | TypeKind::Unknown) => {
				self.try_kinds[expr_id] = Some(TryKind::Option);
				ok_ty
			}
			(TypeKind::Option(ok_ty), _) => {
				self.errors.push(SemaError::TryInIncompatibleReturn {
					found: self.ty_name(inner_ty),
					ret: self.ty_name(self.current_ret_ty),
					span,
				});
				ok_ty
			}
			(
				TypeKind::Result {
					ok: ok_ty,
					err: err_ty,
				},
				TypeKind::Result { err: ret_err, .. },
			) => {
				if !self.env.is_assignable(ret_err, err_ty) {
					self.errors.push(SemaError::TryErrorMismatch {
						expected: self.ty_name(ret_err),
						found: self.ty_name(err_ty),
						span,
					});
				}
				self.try_kinds[expr_id] = Some(TryKind::Result);
				ok_ty
			}
			(TypeKind::Result { ok: ok_ty, .. }, TypeKind::Unknown) => {
				self.try_kinds[expr_id] = Some(TryKind::Result);
				ok_ty
			}
			(TypeKind::Result { ok: ok_ty, .. }, _) => {
				self.errors.push(SemaError::TryInIncompatibleReturn {
					found: self.ty_name(inner_ty),
					ret: self.ty_name(self.current_ret_ty),
					span,
				});
				ok_ty
			}
			(TypeKind::Unknown, TypeKind::Option(_)) => {
				self.try_kinds[expr_id] = Some(TryKind::Option);
				TypeId::UNKNOWN
			}
			(TypeKind::Unknown, TypeKind::Result { .. }) => {
				self.try_kinds[expr_id] = Some(TryKind::Result);
				TypeId::UNKNOWN
			}
			_ => {
				self.errors.push(SemaError::TryOnNonFallible {
					found: self.ty_name(inner_ty),
					span,
				});
				TypeId::UNKNOWN
			}
		}
	}

	fn check_binary(&mut self, lhs: ExprId, op: BinaryOp, rhs: ExprId) -> TypeId {
		let lhs_ty = self.check_expr(lhs);
		let rhs_ty = self.check_expr(rhs);
		match op {
			BinaryOp::Add => {
				if lhs_ty == TypeId::STR || rhs_ty == TypeId::STR {
					TypeId::STR
				} else if lhs_ty == TypeId::INT && rhs_ty == TypeId::INT {
					TypeId::INT
				} else if lhs_ty == TypeId::FLOAT && rhs_ty == TypeId::FLOAT {
					TypeId::FLOAT
				} else {
					TypeId::UNKNOWN
				}
			}
			BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
				if lhs_ty == TypeId::INT && rhs_ty == TypeId::INT {
					TypeId::INT
				} else if lhs_ty == TypeId::FLOAT && rhs_ty == TypeId::FLOAT {
					TypeId::FLOAT
				} else {
					TypeId::UNKNOWN
				}
			}
			BinaryOp::Eq
			| BinaryOp::Neq
			| BinaryOp::Lt
			| BinaryOp::Lte
			| BinaryOp::Gt
			| BinaryOp::Gte => TypeId::BOOL,
			BinaryOp::And | BinaryOp::Or => {
				for (operand, ty) in [(lhs, lhs_ty), (rhs, rhs_ty)] {
					if ty != TypeId::BOOL && ty != TypeId::UNKNOWN {
						self.errors.push(SemaError::LogicalOperandNotBool {
							found: self.ty_name(ty),
							span: self.ast[operand].span,
						});
					}
				}
				TypeId::BOOL
			}
		}
	}

	fn check_list_literal(&mut self, items: &[ExprId]) -> TypeId {
		let mut elem_ty: Option<TypeId> = None;
		for &item_id in items {
			let ty = self.check_expr(item_id);
			elem_ty = Some(match elem_ty {
				None => ty,
				Some(prev) => self.env.unify(prev, ty),
			});
		}
		self
			.env
			.types
			.intern_list(elem_ty.unwrap_or(TypeId::UNKNOWN))
	}

	pub(super) fn check_index(&mut self, span: Span, object: ExprId, index: ExprId) -> TypeId {
		let obj_ty = self.check_expr(object);
		let idx_ty = self.check_expr(index);

		if idx_ty != TypeId::INT && idx_ty != TypeId::UNKNOWN {
			self.errors.push(SemaError::IndexNotInt {
				found: self.ty_name(idx_ty),
				span: self.ast[index].span,
			});
		}

		match self.env.types.kind(obj_ty) {
			TypeKind::List(elem_ty) => elem_ty,
			TypeKind::Unknown => TypeId::UNKNOWN,
			_ => {
				self.errors.push(SemaError::CannotIndexType {
					found: self.ty_name(obj_ty),
					span,
				});
				TypeId::UNKNOWN
			}
		}
	}

	fn check_struct_init(&mut self, span: Span, name: Symbol, fields: &[FieldInit]) -> TypeId {
		let struct_name = self.sym_name(name);
		let Some(info) = self.env.struct_defs.get(&name).cloned() else {
			for f in fields {
				self.check_expr(f.value);
			}
			self.errors.push(SemaError::UndefinedStruct {
				name: struct_name.to_string(),
				span,
			});
			return TypeId::UNKNOWN;
		};

		let mut seen = FxHashSet::with_capacity_and_hasher(fields.len(), Default::default());
		for f in fields {
			let val_ty = self.check_expr(f.value);
			let field_name = self.sym_name(f.name);
			let Some(&expected_ty) = info.fields.get(&f.name) else {
				self.errors.push(SemaError::UnknownStructField {
					struct_name: struct_name.to_string(),
					field: field_name.to_string(),
					span: f.span,
				});
				continue;
			};
			if !seen.insert(f.name) {
				self.errors.push(SemaError::DuplicateFieldInit {
					field: field_name.to_string(),
					span: f.span,
				});
				continue;
			}
			if !self.env.is_assignable(expected_ty, val_ty) {
				self.errors.push(SemaError::FieldInitTypeMismatch {
					field: field_name.to_string(),
					expected: self.ty_name(expected_ty),
					found: self.ty_name(val_ty),
					span: self.ast[f.value].span,
				});
			}
		}

		let missing: Vec<&str> = info
			.fields
			.keys()
			.filter(|k| !seen.contains(*k))
			.map(|&k| self.sym_name(k))
			.collect();
		if !missing.is_empty() {
			self.errors.push(SemaError::MissingStructFields {
				struct_name: struct_name.to_string(),
				missing: missing.join(", "),
				span,
			});
		}

		self.env.types.intern_struct(info.type_id, name)
	}
}
