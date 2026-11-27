use std::collections::HashSet;
use rix_abi::{BuiltinFn, IntrinsicMethod};

use crate::frontend::ast::{BinaryOp, EnumInitPayload, ExprId, ExprKind, Span, Symbol, UnaryOp};
use crate::frontend::semantic::check::{CheckCtx, LocalBinding};
use crate::frontend::semantic::tables::{Callee, ImplInfo, SemaError, VarAccess};
use crate::frontend::semantic::types::{TypeId, TypeKind};

impl CheckCtx<'_> {
	pub(super) fn check_expr(&mut self, expr_id: ExprId) -> TypeId {
		let ty = self.eval_expr(expr_id);
		self.resolved.set_type(expr_id, ty);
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
					self.errors.push(SemaError::new(
						format!("undefined variable `{}`", self.sym_name(*name)),
						expr.span,
					));
					TypeId::UNKNOWN
				}
			},

			ExprKind::Unary { op, expr: inner } => {
				let inner_ty = self.check_expr(*inner);
				match op {
					UnaryOp::Neg => {
						if !matches!(inner_ty, TypeId::INT | TypeId::FLOAT | TypeId::UNKNOWN) {
							self.errors.push(SemaError::new(
								format!("cannot apply unary `-` to `{}`", self.ty_name(inner_ty)),
								expr.span,
							));
						}
						inner_ty
					}
					UnaryOp::Not => {
						if !matches!(inner_ty, TypeId::BOOL | TypeId::UNKNOWN) {
							self.errors.push(SemaError::new(
								format!("cannot apply unary `!` to `{}`", self.ty_name(inner_ty)),
								expr.span,
							));
						}
						TypeId::BOOL
					}
					UnaryOp::Move => inner_ty,
				}
			}

			ExprKind::Binary { lhs, op, rhs } => {
				let lhs_ty = self.check_expr(*lhs);
				let rhs_ty = self.check_expr(*rhs);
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
						for (operand, ty) in [(*lhs, lhs_ty), (*rhs, rhs_ty)] {
							if ty != TypeId::BOOL && ty != TypeId::UNKNOWN {
								self.errors.push(SemaError::new(
									format!("logical operator expects `Bool`, found `{}`", self.ty_name(ty)),
									self.ast[operand].span,
								));
							}
						}
						TypeId::BOOL
					}
				}
			}

			ExprKind::Call { callee, args } => self.check_call(expr_id, *callee, args),

			ExprKind::PathCall { qualifier, member, args } => 
				self.check_path_call(expr_id, *qualifier, *member, args),

			ExprKind::Block(block) => self.check_block(block),

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => {
				let cond_ty = self.check_expr(*cond);
				if cond_ty != TypeId::BOOL && cond_ty != TypeId::UNKNOWN {
					self.errors.push(SemaError::new(
						format!("`if` condition must be `Bool`, found `{}`", self.ty_name(cond_ty)),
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
							TypeId::UNKNOWN
						}
					}
					None => TypeId::UNIT,
				}
			}

			ExprKind::StructInit { name, fields } => self.check_struct_init(expr.span, *name, fields),

			ExprKind::FieldAccess { object, field } => {
				let obj_ty = self.check_expr(*object);
				if let TypeKind::Struct(type_id) = self.resolved.types.kind(obj_ty) {
					let struct_info = self
						.resolved
						.struct_defs
						.values()
						.find(|s| s.type_id == type_id);
					if let Some(info) = struct_info {
						return match info.fields.get(field) {
							Some(&field_ty) => field_ty,
							None => {
								self.errors.push(SemaError::new(
									format!("no field `{}` on struct", self.sym_name(*field)),
									expr.span,
								));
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

			ExprKind::MethodCall {
				receiver,
				method,
				args,
			} => self.check_method_call(expr_id, *receiver, *method, args),

			ExprKind::Try(inner) => {
				self.check_expr(*inner);
				self.errors.push(SemaError::new(
					"`?` try operator is not yet supported",
					expr.span,
				));
				TypeId::UNKNOWN
			}

			ExprKind::Error => TypeId::UNKNOWN,
		}
	}

	fn check_list_literal(&mut self, items: &[ExprId]) -> TypeId {
		let mut elem_ty: Option<TypeId> = None;
		for &item_id in items {
			let ty = self.check_expr(item_id);
			elem_ty = Some(match elem_ty {
				None | Some(TypeId::UNKNOWN) => ty,
				Some(prev) if self.resolved.is_assignable(prev, ty) => prev,
				Some(prev) if self.resolved.is_assignable(ty, prev) => ty,
				Some(_) => TypeId::UNKNOWN,
			});
		}
		self.resolved.types.intern_list(elem_ty.unwrap_or(TypeId::UNKNOWN))
	}

	pub(super) fn check_index(&mut self, span: Span, object: ExprId, index: ExprId) -> TypeId {
		let obj_ty = self.check_expr(object);
		let idx_ty = self.check_expr(index);

		if idx_ty != TypeId::INT && idx_ty != TypeId::UNKNOWN {
			self.errors.push(SemaError::new(
				format!("list index must be `Int`, found `{}`", self.ty_name(idx_ty)),
				self.ast[index].span,
			));
		}

		match self.resolved.types.kind(obj_ty) {
			TypeKind::List(elem_ty) => elem_ty,
			TypeKind::Unknown => TypeId::UNKNOWN,
			_ => {
				self.errors.push(SemaError::new(
					format!("cannot index into value of type `{}`", self.ty_name(obj_ty)),
					span,
				));
				TypeId::UNKNOWN
			}
		}
	}

	fn check_path_call(
		&mut self,
		expr_id: ExprId,
		qualifier: Symbol,
		member: Symbol,
		args: &[ExprId],
	) -> TypeId {
		let span = self.ast[expr_id].span;
		let qual_str = self.sym_name(qualifier);
		let member_str = self.sym_name(member);

		// 1. Tuple-style enum variant constructor (`Option::Some(42)`).
		if self.resolved.enum_defs.contains_key(&qualifier) {
			let payload = EnumInitPayload::Tuple(args.to_vec());
			let ty = self.check_enum_init(span, qualifier, member, &payload);
			self.resolved.call_targets[expr_id.index()] = Some(Callee::EnumVariantTuple {
				enum_name: qualifier,
				variant: member,
			});
			return ty;
		}

		// 2. Inherent associated function (`Rect::new(3, 4)`).
		let target_ty = if let Some(s) = self.resolved.struct_defs.get(&qualifier) {
			Some(self.resolved.types.intern_struct(s.type_id, qualifier))
		} else if let Some(e) = self.resolved.enum_defs.get(&qualifier) {
			Some(self.resolved.types.intern_enum(e.enum_id, qualifier))
		} else {
			None
		};

		let arg_types: Vec<TypeId> = args.iter().map(|&arg| self.check_expr(arg)).collect();

		let Some(target_ty) = target_ty else {
			self.errors.push(SemaError::new(
				format!("undefined type or enum `{qual_str}`"),
				span,
			));
			return TypeId::UNKNOWN;
		};

		if let Some(sig) = self.resolved.assoc_fns.get(&(target_ty, member)).cloned() {
			let full_name = format!("{qual_str}::{member_str}");
			self.verify_call_args(span, &full_name, &sig.params, sig.span, args, &arg_types);
			self.resolved.call_targets[expr_id.index()] = Some(Callee::AssocFn {
				target_type: qualifier,
				method: member,
			});
			return sig.ret_type;
		}

		if self.resolved.inherent_methods.contains_key(&(target_ty, member)) {
			self.errors.push(SemaError::new(
				format!("`{qual_str}::{member_str}` takes `self` and must be called as a method"),
				span,
			));
		} else {
			self.errors.push(SemaError::new(
				format!("no associated function `{member_str}` found for `{qual_str}`"),
				span,
			));
		}
		TypeId::UNKNOWN
	}

	fn check_method_call(
		&mut self,
		call_id: ExprId,
		receiver: ExprId,
		method: Symbol,
		args: &[ExprId],
	) -> TypeId {
		let call_span = self.ast[call_id].span;
		let recv_ty = self.check_expr(receiver);
		let arg_types: Vec<TypeId> = args.iter().map(|&arg| self.check_expr(arg)).collect();
		let method_name = self.sym_name(method);

		// 1. Gradually typed (`Unknown`) receiver: unified dynamic duck dispatch.
		if recv_ty == TypeId::UNKNOWN {
			self.resolved.call_targets[call_id.index()] = Some(Callee::DuckMethod { method });
			return TypeId::UNKNOWN;
		}

		// 2. Statically known `List[T]` intrinsic methods.
		if let TypeKind::List(elem_ty) = self.resolved.types.kind(recv_ty) {
			let (intrinsic, ret_ty) = match method_name {
				"len" => (IntrinsicMethod::ListLen, TypeId::INT),
				"push" => (IntrinsicMethod::ListPush, TypeId::UNIT),
				"pop" => (IntrinsicMethod::ListPop, elem_ty),
				_ => {
					self.errors.push(SemaError::new(
						format!("no method `{method_name}` found for `List`"),
						call_span,
					));
					return TypeId::UNKNOWN;
				}
			};

			let expected_args = intrinsic.arity() - 1;
			if args.len() != expected_args {
				self.errors.push(SemaError::new(
					format!(
						"method `List.{method_name}` expects {expected_args} argument(s), found {}",
						args.len()
					),
					call_span,
				));
			} else if method_name == "push" && !self.resolved.is_assignable(elem_ty, arg_types[0]) {
				self.errors.push(SemaError::new(
					format!(
						"mismatched argument for `List.push`: expected `{}`, found `{}`",
						self.ty_name(elem_ty),
						self.ty_name(arg_types[0])
					),
					self.ast[args[0]].span,
				));
			}

			self.resolved.call_targets[call_id.index()] = Some(Callee::Method(intrinsic));
			return ret_ty;
		}

		// 3. Dynamic dispatch on an interface-typed receiver (`s: Shape`).
		if let TypeKind::Interface(iface_id) = self.resolved.types.kind(recv_ty) {
			let Some((iface_name, iface_info)) = self
				.resolved
				.interface_defs
				.iter()
				.find(|(_, info)| info.interface_id == iface_id)
				.map(|(&sym, info)| (sym, info.clone()))
			else {
				return TypeId::UNKNOWN;
			};

			let iface_str = self.sym_name(iface_name);
			let Some(m_info) = iface_info.methods.get(&method) else {
				self.errors.push(SemaError::new(
					format!("no method `{method_name}` found on interface `{iface_str}`"),
					call_span,
				));
				return TypeId::UNKNOWN;
			};

			self.verify_call_args(call_span, method_name, &m_info.params, m_info.span, args, &arg_types);
			self.resolved.call_targets[call_id.index()] = Some(Callee::InterfaceMethod {
				interface_id: iface_id,
				slot_idx: m_info.slot_idx,
				method,
			});
			return m_info.ret_type;
		}

		// 4. Static dispatch on concrete `Struct` or `Enum`:
		//    inherent methods take precedence over interface implementations.
		if matches!(
			self.resolved.types.kind(recv_ty),
			TypeKind::Struct(_) | TypeKind::Enum(_)
		) {
			if let Some(sig) = self.resolved.inherent_methods.get(&(recv_ty, method)).cloned() {
				let target_type = self
					.resolved
					.impl_blocks
					.iter()
					.find(|imp| imp.target_ty == recv_ty && imp.interface_name.is_none())
					.map(|imp| imp.target_type)
					.expect("inherent method must have an owning impl block");
				self.verify_call_args(call_span, method_name, &sig.params, sig.span, args, &arg_types);
				self.resolved.call_targets[call_id.index()] = Some(Callee::StaticMethod {
					target_type,
					interface_name: None,
					method,
				});
				return sig.ret_type;
			}

			let matches: Vec<ImplInfo> = self
				.resolved
				.impl_blocks
				.iter()
				.filter(|imp| {
					imp.target_ty == recv_ty
						&& imp.interface_name.is_some()
						&& imp.methods.contains_key(&method)
				})
				.cloned()
				.collect();

			match matches.as_slice() {
				[] => {
					self.errors.push(SemaError::new(
						format!(
							"no method `{method_name}` found for type `{}`",
							self.ty_name(recv_ty)
						),
						call_span,
					));
					return TypeId::UNKNOWN;
				}
				[imp] => {
					let sig = &imp.methods[&method];
					self.verify_call_args(call_span, method_name, &sig.params, sig.span, args, &arg_types);
					self.resolved.call_targets[call_id.index()] = Some(Callee::StaticMethod {
						target_type: imp.target_type,
						interface_name: imp.interface_name,
						method,
					});
					return sig.ret_type;
				}
				many => {
					let ifaces: Vec<&str> = many
						.iter()
						.filter_map(|imp| imp.interface_name.map(|s| self.sym_name(s)))
						.collect();
					self.errors.push(SemaError::new(
						format!(
							"ambiguous method `{method_name}` on `{}`: implemented by {}",
							self.ty_name(recv_ty),
							ifaces.join(", ")
						),
						call_span,
					));
					return TypeId::UNKNOWN;
				}
			}
		}

		self.errors.push(SemaError::new(
			format!(
				"cannot call method `{method_name}` on value of type `{}`",
				self.ty_name(recv_ty)
			),
			call_span,
		));
		TypeId::UNKNOWN
	}

	fn verify_call_args(
		&mut self,
		call_span: Span,
		callee_name: &str,
		expected_params: &[TypeId],
		def_span: Span,
		args: &[ExprId],
		arg_types: &[TypeId],
	) {
		if args.len() != expected_params.len() {
			self.errors.push(SemaError::with_note(
				format!(
					"`{callee_name}` expects {} argument(s), found {}",
					expected_params.len(),
					args.len()
				),
				call_span,
				def_span,
				"defined here",
			));
		}

		for ((&arg_id, &actual), &expected) in args.iter().zip(arg_types).zip(expected_params) {
			if !self.resolved.is_assignable(expected, actual) {
				self.errors.push(SemaError::new(
					format!(
						"mismatched argument type: expected `{}`, found `{}`",
						self.ty_name(expected),
						self.ty_name(actual)
					),
					self.ast[arg_id].span,
				));
			}
		}
	}

	fn check_call(&mut self, call_id: ExprId, callee_id: ExprId, args: &[ExprId]) -> TypeId {
		let call_span = self.ast[call_id].span;
		let callee = &self.ast[callee_id];
		let ExprKind::Ident(fn_sym) = &callee.kind else {
			self.check_expr(callee_id);
			for &arg in args {
				self.check_expr(arg);
			}
			self.errors.push(SemaError::new(
				"indirect function calls are not supported",
				callee.span,
			));
			return TypeId::UNKNOWN;
		};

		let fn_sym = *fn_sym;
		let fn_name = self.sym_name(fn_sym);
		let arg_types: Vec<TypeId> = args.iter().map(|&arg| self.check_expr(arg)).collect();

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
			return TypeId::UNIT;
		}

		let Some(sig) = self.resolved.fn_sigs.get(&fn_sym).cloned() else {
			self.errors.push(SemaError::new(
				format!("undefined function `{fn_name}`"),
				callee.span,
			));
			return TypeId::UNKNOWN;
		};

		self.verify_call_args(call_span, fn_name, &sig.params, sig.span, args, &arg_types);

		self.resolved.call_targets[call_id.index()] = Some(Callee::User(fn_sym));
		sig.ret_type
	}

	fn check_struct_init(
		&mut self,
		span: Span,
		name: Symbol,
		fields: &[crate::frontend::ast::FieldInit],
	) -> TypeId {
		let struct_name = self.sym_name(name);
		let Some(info) = self.resolved.struct_defs.get(&name).cloned() else {
			for f in fields {
				self.check_expr(f.value);
			}
			self.errors.push(SemaError::new(
				format!("undefined struct `{struct_name}`"),
				span,
			));
			return TypeId::UNKNOWN;
		};

		let mut seen = HashSet::with_capacity(fields.len());
		for f in fields {
			let val_ty = self.check_expr(f.value);
			let field_name = self.sym_name(f.name);
			let Some(&expected_ty) = info.fields.get(&f.name) else {
				self.errors.push(SemaError::new(
					format!("struct `{struct_name}` has no field `{field_name}`"),
					f.span,
				));
				continue;
			};
			if !seen.insert(f.name) {
				self.errors.push(SemaError::new(
					format!("field `{field_name}` specified more than once"),
					f.span,
				));
				continue;
			}
			if !self.resolved.is_assignable(expected_ty, val_ty) {
				self.errors.push(SemaError::new(
					format!(
						"mismatched type for field `{field_name}`: expected `{}`, found `{}`",
						self.ty_name(expected_ty),
						self.ty_name(val_ty)
					),
					self.ast[f.value].span,
				));
			}
		}

		let missing: Vec<&str> = info
			.fields
			.keys()
			.filter(|k| !seen.contains(*k))
			.map(|&k| self.sym_name(k))
			.collect();
		if !missing.is_empty() {
			self.errors.push(SemaError::new(
				format!(
					"missing field(s) in `{struct_name}` initializer: {}",
					missing.join(", ")
				),
				span,
			));
		}

		self.resolved.types.intern_struct(info.type_id, name)
	}
}