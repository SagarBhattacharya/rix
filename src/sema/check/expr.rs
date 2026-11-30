use rustc_hash::FxHashSet;

use crate::diagnostics::SemaError;
use crate::parser::frontend::ast::{BinaryOp, Block, ExprId, ExprKind, FieldInit, Span, Symbol, UnaryOp};
use crate::sema::check::types::{Callee, ImplicitEnumCtor, TryKind, VarAccess};
use crate::sema::check::{Checker, LocalBinding};
use crate::sema::defs::{DefId, EnumId, StructId};
use crate::sema::types::{TypeId, TypeKind};

impl Checker<'_> {
	pub(super) fn check_expr(&mut self, expr_id: ExprId) -> TypeId {
		let ty = self.eval_expr(expr_id);
		self.expr_types[expr_id] = ty;
		ty
	}

	pub(super) fn check_expr_expected(&mut self, expr_id: ExprId, expected: TypeId) -> TypeId {
		if expected == TypeId::UNKNOWN {
			return self.check_expr(expr_id);
		}

		let (kind, span) = (self.ast[expr_id].kind.clone(), self.ast[expr_id].span);
		match kind {
			ExprKind::Block(block) => {
				let actual = self.check_block_expected(&block, expected);
				if !self.registry.is_assignable(expected, actual) {
					let ctor = match self.registry.types.kind(expected) {
						TypeKind::Option(inner) if self.registry.is_assignable(inner, actual) => {
							Some(ImplicitEnumCtor::OptionSome)
						}
						TypeKind::Result { ok, .. } if self.registry.is_assignable(ok, actual) => {
							Some(ImplicitEnumCtor::ResultOk)
						}
						_ => None,
					};
					if let Some(ctor) = ctor {
						self.implicit_enum_ctors[expr_id] = Some(ctor);
						self.expr_types[expr_id] = expected;
						return expected;
					}
				}
				self.expr_types[expr_id] = actual;
				return actual;
			}
			ExprKind::If {
				else_branch: None, ..
			} if matches!(
				self.registry.types.kind(expected),
				TypeKind::Option(inner) | TypeKind::Result { ok: inner, .. }
					if self.registry.is_assignable(inner, TypeId::UNIT)
			) =>
			{
				self.check_expr(expr_id);
				let ctor = match self.registry.types.kind(expected) {
					TypeKind::Option(_) => ImplicitEnumCtor::OptionSome,
					TypeKind::Result { .. } => ImplicitEnumCtor::ResultOk,
					_ => unreachable!(),
				};
				self.implicit_enum_ctors[expr_id] = Some(ctor);
				self.expr_types[expr_id] = expected;
				return expected;
			}
			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => return self.check_if_expected(expr_id, cond, &then_branch, else_branch, expected),
			ExprKind::Match { scrutinee, arms } => {
				return self.check_match_expected(expr_id, scrutinee, &arms, Some(expected));
			}
			ExprKind::List(items) => {
				if let TypeKind::List(elem_ty) = self.registry.types.kind(expected) {
					for &item in &items {
						let actual = self.check_expr_expected(item, elem_ty);
						if !self.registry.is_assignable(elem_ty, actual) {
							self.errors.push(SemaError::TypeMismatch {
								expected: self.ty_name(elem_ty),
								found: self.ty_name(actual),
								span: self.ast[item].span,
							});
						}
					}
					self.expr_types[expr_id] = expected;
					return expected;
				}
			}
			ExprKind::PathCall {
				qualifier,
				member,
				args,
				..
			} => {
				let expected_payload = match (
					self.sym_name(qualifier),
					self.sym_name(member),
					self.registry.types.kind(expected),
				) {
					("Option", "Some", TypeKind::Option(inner))
					| ("Result", "Ok", TypeKind::Result { ok: inner, .. }) => Some(inner),
					("Result", "Err", TypeKind::Result { err, .. }) => Some(err),
					_ => None,
				};
				if let Some(payload_ty) = expected_payload {
					if args.len() != 1 {
						self.errors.push(SemaError::EnumTupleArityMismatch {
							enum_name: self.sym_name(qualifier).to_string(),
							variant: self.sym_name(member).to_string(),
							expected: 1,
							found: args.len(),
							span,
						});
					}
					for &arg in args.iter().take(1) {
						let actual = self.check_expr_expected(arg, payload_ty);
						if !self.registry.is_assignable(payload_ty, actual) {
							self.errors.push(SemaError::EnumTuplePayloadTypeMismatch {
								expected: self.ty_name(payload_ty),
								found: self.ty_name(actual),
								span: self.ast[arg].span,
							});
						}
					}
					for &arg in args.iter().skip(1) {
						self.check_expr(arg);
					}
					let builtin_id = if self.sym_name(qualifier) == "Option" {
						EnumId(0)
					} else {
						EnumId(1)
					};
					self.call_targets[expr_id] = Some(Callee::EnumVariantTuple {
						enum_id: builtin_id,
						variant: member,
					});
					self.expr_types[expr_id] = expected;
					return expected;
				}
			}
			ExprKind::Ident(name) if self.sym_name(name) == "None" && self.resolve(name).is_none() => {
				if matches!(self.registry.types.kind(expected), TypeKind::Option(_)) {
					self.implicit_enum_ctors[expr_id] = Some(ImplicitEnumCtor::OptionNone);
					self.expr_types[expr_id] = expected;
					return expected;
				}
			}
			ExprKind::Call { callee, args, .. } if self.is_implicit_err_call(callee) => {
				if let TypeKind::Result { err, .. } = self.registry.types.kind(expected) {
					if args.len() != 1 {
						self.errors.push(SemaError::EnumTupleArityMismatch {
							enum_name: "Result".to_string(),
							variant: "Err".to_string(),
							expected: 1,
							found: args.len(),
							span,
						});
					}
					for &arg in args.iter().take(1) {
						let actual = self.check_expr_expected(arg, err);
						if !self.registry.is_assignable(err, actual) {
							self.errors.push(SemaError::EnumTuplePayloadTypeMismatch {
								expected: self.ty_name(err),
								found: self.ty_name(actual),
								span: self.ast[arg].span,
							});
						}
					}
					for &arg in args.iter().skip(1) {
						self.check_expr(arg);
					}
					self.implicit_enum_ctors[expr_id] = Some(ImplicitEnumCtor::ResultErr);
					self.expr_types[expr_id] = expected;
					return expected;
				}
			}
			_ => {}
		}

		let actual = self.check_expr(expr_id);
		if self.registry.is_assignable(expected, actual) {
			return actual;
		}

		let ctor = match self.registry.types.kind(expected) {
			TypeKind::Option(inner) if self.registry.is_assignable(inner, actual) => {
				Some(ImplicitEnumCtor::OptionSome)
			}
			TypeKind::Result { ok, .. } if self.registry.is_assignable(ok, actual) => {
				Some(ImplicitEnumCtor::ResultOk)
			}
			_ => None,
		};
		if let Some(ctor) = ctor {
			self.implicit_enum_ctors[expr_id] = Some(ctor);
			self.expr_types[expr_id] = expected;
			expected
		} else {
			actual
		}
	}

	fn check_if_expected(
		&mut self,
		expr_id: ExprId,
		cond: ExprId,
		then_branch: &Block,
		else_branch: Option<ExprId>,
		expected: TypeId,
	) -> TypeId {
		let cond_ty = self.check_expr(cond);
		if !matches!(cond_ty, TypeId::BOOL | TypeId::UNKNOWN | TypeId::NEVER) {
			self.errors.push(SemaError::IfCondNotBool {
				found: self.ty_name(cond_ty),
				span: self.ast[cond].span,
			});
		}

		let then_ty = self.check_block_expected(then_branch, expected);
		if !self.registry.is_assignable(expected, then_ty) {
			self.errors.push(SemaError::TypeMismatch {
				expected: self.ty_name(expected),
				found: self.ty_name(then_ty),
				span: then_branch.span,
			});
		}
		let result_ty = match else_branch {
			Some(else_expr) => {
				let else_ty = self.check_expr_expected(else_expr, expected);
				if !self.registry.is_assignable(expected, else_ty) {
					self.errors.push(SemaError::TypeMismatch {
						expected: self.ty_name(expected),
						found: self.ty_name(else_ty),
						span: self.ast[else_expr].span,
					});
				}
				if then_ty == TypeId::NEVER && else_ty == TypeId::NEVER {
					TypeId::NEVER
				} else {
					expected
				}
			}
			None => {
				if !self.registry.is_assignable(expected, TypeId::UNIT) {
					self.errors.push(SemaError::TypeMismatch {
						expected: self.ty_name(expected),
						found: self.ty_name(TypeId::UNIT),
						span: self.ast[expr_id].span,
					});
				}
				expected
			}
		};

		self.expr_types[expr_id] = result_ty;
		result_ty
	}

	fn is_implicit_err_call(&self, callee: ExprId) -> bool {
		let ExprKind::Ident(name) = &self.ast[callee].kind else {
			return false;
		};
		self.sym_name(*name) == "Err"
			&& self.resolve(*name).is_none()
			&& !self.scope.values.contains_key(name)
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
					if self.sym_name(*name) == "None" {
						self.errors.push(SemaError::CannotInferFallibleConstructor {
							constructor: "None".to_string(),
							span: expr.span,
						});
					} else {
						self.errors.push(SemaError::UndefinedVariable {
							name: self.sym_name(*name).to_string(),
							span: expr.span,
						});
					}
					TypeId::UNKNOWN
				}
			},

			ExprKind::Unary { op, expr: inner } => {
				let inner_ty = self.check_expr(*inner);
				match op {
					UnaryOp::Neg => {
						if !matches!(
							inner_ty,
							TypeId::INT | TypeId::FLOAT | TypeId::UNKNOWN | TypeId::NEVER
						) {
							self.errors.push(SemaError::InvalidUnaryOperand {
								op: "-",
								found: self.ty_name(inner_ty),
								span: expr.span,
							});
						}
						inner_ty
					}
					UnaryOp::Not => {
						if !matches!(inner_ty, TypeId::BOOL | TypeId::UNKNOWN | TypeId::NEVER) {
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
			ExprKind::Call { callee, args, .. } => self.check_call(expr_id, *callee, args),
			ExprKind::PathCall {
				qualifier,
				member,
				args,
				..
			} => self.check_path_call(expr_id, *qualifier, *member, args),
			ExprKind::MethodCall {
				receiver,
				method,
				args,
				..
			} => self.check_method_call(expr_id, *receiver, *method, args),
			ExprKind::Block(block) => self.check_block(block),

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => {
				let cond_ty = self.check_expr(*cond);
				if !matches!(cond_ty, TypeId::BOOL | TypeId::UNKNOWN | TypeId::NEVER) {
					self.errors.push(SemaError::IfCondNotBool {
						found: self.ty_name(cond_ty),
						span: self.ast[*cond].span,
					});
				}
				let then_ty = self.check_block(then_branch);
				match else_branch {
					Some(else_id) => {
						let else_ty = self.check_expr(*else_id);
						self.registry.unify(then_ty, else_ty)
					}
					None => TypeId::UNIT,
				}
			}

			ExprKind::StructInit { name, fields, .. } => self.check_struct_init(expr.span, *name, fields),

			ExprKind::FieldAccess { object, field } => {
				let obj_ty = self.check_expr(*object);
				if let TypeKind::Struct(type_id) = self.registry.types.kind(obj_ty) {
					let info = &self.registry.struct_def(StructId(type_id)).info;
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
				TypeId::UNKNOWN
			}

			ExprKind::EnumInit {
				enum_name,
				variant,
				payload,
				..
			} => self.check_enum_init(expr.span, *enum_name, *variant, payload),

			ExprKind::Match { scrutinee, arms } => self.check_match(expr_id, *scrutinee, arms),
			ExprKind::List(items) => self.check_list_literal(items),
			ExprKind::Index { object, index } => self.check_index(expr.span, *object, *index),
			ExprKind::Try(inner) => self.check_try(expr_id, expr.span, *inner),

			ExprKind::Return(expr_opt) => {
				if let Some(sub_id) = expr_opt {
					let actual = self.check_expr_expected(*sub_id, self.current_ret_ty);
					if !self.registry.is_assignable(self.current_ret_ty, actual) {
						self.errors.push(SemaError::TypeMismatch {
							expected: self.ty_name(self.current_ret_ty),
							found: self.ty_name(actual),
							span: self.ast[*sub_id].span,
						});
					}
				} else {
					let ctor = match self.registry.types.kind(self.current_ret_ty) {
						TypeKind::Option(inner) if self.registry.is_assignable(inner, TypeId::UNIT) => {
							Some(ImplicitEnumCtor::OptionSome)
						}
						TypeKind::Result { ok, .. } if self.registry.is_assignable(ok, TypeId::UNIT) => {
							Some(ImplicitEnumCtor::ResultOk)
						}
						_ => None,
					};
					if let Some(ctor) = ctor {
						self.implicit_return_ctors[expr_id] = Some(ctor);
					} else if !self
						.registry
						.is_assignable(self.current_ret_ty, TypeId::UNIT)
					{
						self.errors.push(SemaError::TypeMismatch {
							expected: self.ty_name(self.current_ret_ty),
							found: self.ty_name(TypeId::UNIT),
							span: expr.span,
						});
					}
				}
				TypeId::NEVER
			}

			ExprKind::Break => {
				if self.loop_depth == 0 {
					self
						.errors
						.push(SemaError::BreakOutsideLoop { span: expr.span });
				}
				TypeId::NEVER
			}

			ExprKind::Continue => {
				if self.loop_depth == 0 {
					self
						.errors
						.push(SemaError::ContinueOutsideLoop { span: expr.span });
				}
				TypeId::NEVER
			}

			ExprKind::Error => TypeId::UNKNOWN,
		}
	}

	fn check_try(&mut self, expr_id: ExprId, span: Span, inner: ExprId) -> TypeId {
		let inner_ty = self.check_expr(inner);
		match (
			self.registry.types.kind(inner_ty),
			self.registry.types.kind(self.current_ret_ty),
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
				if !self.registry.is_assignable(ret_err, err_ty) {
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
					if !matches!(ty, TypeId::BOOL | TypeId::UNKNOWN | TypeId::NEVER) {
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
				Some(prev) => self.registry.unify(prev, ty),
			});
		}
		self
			.registry
			.types
			.intern_list(elem_ty.unwrap_or(TypeId::UNKNOWN))
	}

	pub(super) fn check_index(&mut self, span: Span, object: ExprId, index: ExprId) -> TypeId {
		let obj_ty = self.check_expr(object);
		let idx_ty = self.check_expr(index);

		if !matches!(idx_ty, TypeId::INT | TypeId::UNKNOWN | TypeId::NEVER) {
			self.errors.push(SemaError::IndexNotInt {
				found: self.ty_name(idx_ty),
				span: self.ast[index].span,
			});
		}

		match self.registry.types.kind(obj_ty) {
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
		let Some(&DefId::Struct(struct_id)) = self.scope.types.get(&name) else {
			for f in fields {
				self.check_expr(f.value);
			}
			self.errors.push(SemaError::UndefinedStruct {
				name: struct_name.to_string(),
				span,
			});
			return TypeId::UNKNOWN;
		};

		let expected_fields = self.registry.struct_def(struct_id).info.fields.clone();
		let mut seen = FxHashSet::with_capacity_and_hasher(fields.len(), Default::default());

		for f in fields {
			let field_name = self.sym_name(f.name);
			let Some(&expected_ty) = expected_fields.get(&f.name) else {
				self.check_expr(f.value);
				self.errors.push(SemaError::UnknownStructField {
					struct_name: struct_name.to_string(),
					field: field_name.to_string(),
					span: f.span,
				});
				continue;
			};
			let val_ty = self.check_expr_expected(f.value, expected_ty);
			if !seen.insert(f.name) {
				self.errors.push(SemaError::DuplicateFieldInit {
					field: field_name.to_string(),
					span: f.span,
				});
				continue;
			}
			if !self.registry.is_assignable(expected_ty, val_ty) {
				self.errors.push(SemaError::FieldInitTypeMismatch {
					field: field_name.to_string(),
					expected: self.ty_name(expected_ty),
					found: self.ty_name(val_ty),
					span: self.ast[f.value].span,
				});
			}
		}

		let missing: Vec<&str> = expected_fields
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

		self.registry.types.intern_struct(struct_id.0, name)
	}
}
