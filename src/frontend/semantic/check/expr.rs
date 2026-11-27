use std::collections::HashSet;
use rix_abi::{BuiltinFn, IntrinsicMethod};

use crate::frontend::ast::{BinaryOp, ExprId, ExprKind, Span, UnaryOp};
use crate::frontend::semantic::check::stmt::is_assignable;
use crate::frontend::semantic::check::{CheckCtx, LocalBinding};
use crate::frontend::semantic::tables::{Callee, RixType, SemaError, VarAccess};

impl CheckCtx<'_> {
	pub(super) fn check_expr(&mut self, expr_id: ExprId) -> RixType {
		let ty = self.eval_expr(expr_id);
		self.resolved.set_type(expr_id, ty.clone());
		ty
	}

	fn eval_expr(&mut self, expr_id: ExprId) -> RixType {
		let expr = &self.ast[expr_id];
		match &expr.kind {
			ExprKind::Int(_) => RixType::Int,
			ExprKind::Float(_) => RixType::Float,
			ExprKind::Bool(_) => RixType::Bool,
			ExprKind::Str(_) => RixType::Str,

			ExprKind::Ident(name) => match self.resolve(name).cloned() {
				Some(LocalBinding::Immutable { ty, .. }) => {
					self.record_ident_access(expr_id, VarAccess::Immutable);
					ty
				}
				Some(LocalBinding::Mutable { ty, .. }) => {
					self.record_ident_access(expr_id, VarAccess::Mutable);
					ty
				}
				Some(LocalBinding::Poisoned) => RixType::Unknown,
				None => {
					self.errors.push(SemaError::new(
						format!("undefined variable `{name}`"),
						expr.span,
					));
					RixType::Unknown
				}
			},

			ExprKind::Unary { op, expr: inner } => {
				let inner_ty = self.check_expr(*inner);
				match op {
					UnaryOp::Neg => {
						if !matches!(inner_ty, RixType::Int | RixType::Float | RixType::Unknown) {
							self.errors.push(SemaError::new(
								format!("cannot apply unary `-` to `{inner_ty:?}`"),
								expr.span,
							));
						}
						inner_ty
					}
					UnaryOp::Not => {
						if !matches!(inner_ty, RixType::Bool | RixType::Unknown) {
							self.errors.push(SemaError::new(
								format!("cannot apply unary `!` to `{inner_ty:?}`"),
								expr.span,
							));
						}
						RixType::Bool
					}
					UnaryOp::Move => inner_ty,
				}
			}

			ExprKind::Binary { lhs, op, rhs } => {
				let lhs_ty = self.check_expr(*lhs);
				let rhs_ty = self.check_expr(*rhs);
				match op {
					BinaryOp::Add => {
						if lhs_ty == RixType::Str || rhs_ty == RixType::Str {
							RixType::Str
						} else if lhs_ty == RixType::Int && rhs_ty == RixType::Int {
							RixType::Int
						} else if lhs_ty == RixType::Float && rhs_ty == RixType::Float {
							RixType::Float
						} else {
							RixType::Unknown
						}
					}
					BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
						if lhs_ty == RixType::Int && rhs_ty == RixType::Int {
							RixType::Int
						} else if lhs_ty == RixType::Float && rhs_ty == RixType::Float {
							RixType::Float
						} else {
							RixType::Unknown
						}
					}
					BinaryOp::Eq
					| BinaryOp::Neq
					| BinaryOp::Lt
					| BinaryOp::Lte
					| BinaryOp::Gt
					| BinaryOp::Gte => RixType::Bool,
					BinaryOp::And | BinaryOp::Or => {
						for (operand, ty) in [(*lhs, &lhs_ty), (*rhs, &rhs_ty)] {
							if *ty != RixType::Bool && *ty != RixType::Unknown {
								self.errors.push(SemaError::new(
									format!("logical operator expects `Bool`, found `{ty:?}`"),
									self.ast[operand].span,
								));
							}
						}
						RixType::Bool
					}
				}
			}

			ExprKind::Call { callee, args } => self.check_call(expr_id, *callee, args),

			ExprKind::Block(block) => self.check_block(block),

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => {
				let cond_ty = self.check_expr(*cond);
				if cond_ty != RixType::Bool && cond_ty != RixType::Unknown {
					self.errors.push(SemaError::new(
						format!("`if` condition must be `Bool`, found `{cond_ty:?}`"),
						self.ast[*cond].span,
					));
				}
				let then_ty = self.check_block(then_branch);
				match else_branch {
					Some(else_id) => {
						let else_ty = self.check_expr(*else_id);
						if then_ty == else_ty {
							then_ty
						} else {
							RixType::Unknown
						}
					}
					None => RixType::Unit,
				}
			}

			ExprKind::StructInit { name, fields } => self.check_struct_init(expr.span, name, fields),

			ExprKind::FieldAccess { object, field } => {
				let obj_ty = self.check_expr(*object);
				if let RixType::Struct(type_id) = obj_ty {
					let struct_info = self
						.resolved
						.struct_defs
						.values()
						.find(|s| s.type_id == type_id)
						.cloned();
					if let Some(info) = struct_info {
						return match info.fields.get(field) {
							Some(field_ty) => field_ty.clone(),
							None => {
								self.errors.push(SemaError::new(
									format!("no field `{field}` on struct"),
									expr.span,
								));
								RixType::Unknown
							}
						};
					}
				}
				RixType::Unknown
			}

			ExprKind::EnumInit {
				enum_name,
				variant,
				payload,
			} => self.check_enum_init(expr.span, enum_name, variant, payload),

			ExprKind::Match { scrutinee, arms } => self.check_match(expr_id, *scrutinee, arms),

			ExprKind::List(items) => self.check_list_literal(items),

			ExprKind::Index { object, index } => self.check_index(expr.span, *object, *index),

			ExprKind::MethodCall {
				receiver,
				method,
				args,
			} => self.check_method_call(expr_id, *receiver, method, args),

			ExprKind::Try(inner) => {
				self.check_expr(*inner);
				self.errors.push(SemaError::new(
					"`?` try operator is not yet supported",
					expr.span,
				));
				RixType::Unknown
			}

			ExprKind::Error => RixType::Unknown,
		}
	}

	fn check_list_literal(&mut self, items: &[ExprId]) -> RixType {
		let mut elem_ty: Option<RixType> = None;
		for &item_id in items {
			let ty = self.check_expr(item_id);
			elem_ty = Some(match elem_ty {
				None => ty,
				Some(RixType::Unknown) => ty,
				Some(prev) if is_assignable(&prev, &ty) => prev,
				Some(_) => RixType::Unknown,
			});
		}
		RixType::List(Box::new(elem_ty.unwrap_or(RixType::Unknown)))
	}

	pub(super) fn check_index(&mut self, span: Span, object: ExprId, index: ExprId) -> RixType {
		let obj_ty = self.check_expr(object);
		let idx_ty = self.check_expr(index);

		if idx_ty != RixType::Int && idx_ty != RixType::Unknown {
			self.errors.push(SemaError::new(
				format!("list index must be `Int`, found `{idx_ty:?}`"),
				self.ast[index].span,
			));
		}

		match obj_ty {
			RixType::List(elem_ty) => *elem_ty,
			RixType::Unknown => RixType::Unknown,
			other => {
				self.errors.push(SemaError::new(
					format!("cannot index into value of type `{other:?}`"),
					span,
				));
				RixType::Unknown
			}
		}
	}

	fn check_method_call(
		&mut self,
		call_id: ExprId,
		receiver: ExprId,
		method: &str,
		args: &[ExprId],
	) -> RixType {
		let call_span = self.ast[call_id].span;
		let recv_ty = self.check_expr(receiver);
		let arg_types: Vec<RixType> = args.iter().map(|&arg| self.check_expr(arg)).collect();

		let elem_ty = match &recv_ty {
			RixType::List(inner) => Some((**inner).clone()),
			RixType::Unknown if matches!(method, "len" | "push" | "pop") => Some(RixType::Unknown),
			_ => None,
		};

		if let Some(elem_ty) = elem_ty {
			let (intrinsic, ret_ty) = match method {
				"len" => (IntrinsicMethod::ListLen, RixType::Int),
				"push" => (IntrinsicMethod::ListPush, RixType::Unit),
				"pop" => (IntrinsicMethod::ListPop, elem_ty.clone()),
				_ => {
					self.errors.push(SemaError::new(
						format!("no method `{method}` found for `List`"),
						call_span,
					));
					return RixType::Unknown;
				}
			};

			// `intrinsic.arity()` includes the implicit `self` receiver.
			let expected_args = intrinsic.arity() - 1;
			if args.len() != expected_args {
				self.errors.push(SemaError::new(
					format!(
						"method `List.{method}` expects {expected_args} argument(s), found {}",
						args.len()
					),
					call_span,
				));
			} else if method == "push" && !is_assignable(&elem_ty, &arg_types[0]) {
				self.errors.push(SemaError::new(
					format!(
						"mismatched argument for `List.push`: expected `{elem_ty:?}`, found `{:?}`",
						arg_types[0]
					),
					self.ast[args[0]].span,
				));
			}

			self.resolved.call_targets[call_id.index()] = Some(Callee::Method(intrinsic));
			return ret_ty;
		}

		self.errors.push(SemaError::new(
			format!("method calls on `{recv_ty:?}` are not yet supported (planned in Slice 6)"),
			call_span,
		));
		RixType::Unknown
	}

	fn check_call(&mut self, call_id: ExprId, callee_id: ExprId, args: &[ExprId]) -> RixType {
		let call_span = self.ast[call_id].span;
		let callee = &self.ast[callee_id];
		let ExprKind::Ident(fn_name) = &callee.kind else {
			self.check_expr(callee_id);
			for &arg in args {
				self.check_expr(arg);
			}
			self.errors.push(SemaError::new(
				"indirect function calls are not supported",
				callee.span,
			));
			return RixType::Unknown;
		};

		let arg_types: Vec<RixType> = args.iter().map(|&arg| self.check_expr(arg)).collect();

		if let Some(builtin) = BuiltinFn::from_name(fn_name) {
			if args.len() != builtin.arity() {
				self.errors.push(SemaError::new(
					format!(
						"built-in `{fn_name}` expects {} argument(s), found {}",
						builtin.arity(),
						args.len()
					),
					call_span,
				));
			}
			self.resolved.call_targets[call_id.index()] = Some(Callee::Builtin(builtin));
			return RixType::Unit;
		}

		let Some(sig) = self.resolved.fn_sigs.get(fn_name).cloned() else {
			self.errors.push(SemaError::new(
				format!("undefined function `{fn_name}`"),
				callee.span,
			));
			return RixType::Unknown;
		};

		if args.len() != sig.params.len() {
			self.errors.push(SemaError::with_note(
				format!(
					"function `{fn_name}` expects {} argument(s), found {}",
					sig.params.len(),
					args.len()
				),
				call_span,
				sig.span,
				"defined here",
			));
		}

		for ((&arg_id, actual), expected) in args.iter().zip(&arg_types).zip(&sig.params) {
			if !is_assignable(expected, actual) {
				self.errors.push(SemaError::new(
					format!("mismatched argument type: expected `{expected:?}`, found `{actual:?}`"),
					self.ast[arg_id].span,
				));
			}
		}

		self.resolved.call_targets[call_id.index()] = Some(Callee::User(fn_name.clone()));
		sig.ret_type
	}

	fn check_struct_init(
		&mut self,
		span: Span,
		name: &str,
		fields: &[crate::frontend::ast::FieldInit],
	) -> RixType {
		let Some(info) = self.resolved.struct_defs.get(name).cloned() else {
			for f in fields {
				self.check_expr(f.value);
			}
			self.errors.push(SemaError::new(
				format!("undefined struct `{name}`"),
				span,
			));
			return RixType::Unknown;
		};

		let mut seen = HashSet::with_capacity(fields.len());
		for f in fields {
			let val_ty = self.check_expr(f.value);
			let Some(expected_ty) = info.fields.get(&f.name) else {
				self.errors.push(SemaError::new(
					format!("struct `{name}` has no field `{}`", f.name),
					f.span,
				));
				continue;
			};
			if !seen.insert(f.name.clone()) {
				self.errors.push(SemaError::new(
					format!("field `{}` specified more than once", f.name),
					f.span,
				));
				continue;
			}
			if !is_assignable(expected_ty, &val_ty) {
				self.errors.push(SemaError::new(
					format!(
						"mismatched type for field `{}`: expected `{expected_ty:?}`, found `{val_ty:?}`",
						f.name
					),
					self.ast[f.value].span,
				));
			}
		}

		let missing: Vec<&str> = info
			.fields
			.keys()
			.filter(|k| !seen.contains(*k))
			.map(String::as_str)
			.collect();
		if !missing.is_empty() {
			self.errors.push(SemaError::new(
				format!("missing field(s) in `{name}` initializer: {}", missing.join(", ")),
				span,
			));
		}

		RixType::Struct(info.type_id)
	}
}