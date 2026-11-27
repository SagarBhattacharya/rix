use rix_abi::{BuiltinFn, IntrinsicMethod};

use crate::frontend::ast::{EnumInitPayload, ExprId, ExprKind, Span, Symbol};
use crate::frontend::semantic::check::Checker;
use crate::frontend::semantic::check::types::Callee;
use crate::frontend::semantic::collect::syms::ImplInfo;
use crate::frontend::semantic::collect::types::{TypeId, TypeKind};
use crate::frontend::semantic::SemaError;

impl Checker<'_> {
	pub(super) fn check_call(
		&mut self,
		call_id: ExprId,
		callee_id: ExprId,
		args: &[ExprId],
	) -> TypeId {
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
			self.call_targets[call_id] = Some(Callee::Builtin(builtin));
			return TypeId::UNIT;
		}

		let Some(sig) = self.env.fn_sigs.get(&fn_sym).cloned() else {
			self.errors.push(SemaError::new(
				format!("undefined function `{fn_name}`"),
				callee.span,
			));
			return TypeId::UNKNOWN;
		};

		self.verify_call_args(call_span, fn_name, &sig.params, sig.span, args, &arg_types);

		self.call_targets[call_id] = Some(Callee::User(fn_sym));
		sig.ret_type
	}

	pub(super) fn check_path_call(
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
		if self.env.enum_defs.contains_key(&qualifier) {
			let payload = EnumInitPayload::Tuple(args.to_vec());
			let ty = self.check_enum_init(span, qualifier, member, &payload);
			self.call_targets[expr_id] = Some(Callee::EnumVariantTuple {
				enum_name: qualifier,
				variant: member,
			});
			return ty;
		}

		// 2. Inherent associated function (`Rect::new(3, 4)`).
		let target_ty = if let Some(s) = self.env.struct_defs.get(&qualifier) {
			Some(self.env.types.intern_struct(s.type_id, qualifier))
		} else if let Some(e) = self.env.enum_defs.get(&qualifier) {
			Some(self.env.types.intern_enum(e.enum_id, qualifier))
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

		if let Some(sig) = self.env.assoc_fns.get(&(target_ty, member)).cloned() {
			let full_name = format!("{qual_str}::{member_str}");
			self.verify_call_args(span, &full_name, &sig.params, sig.span, args, &arg_types);
			self.call_targets[expr_id] = Some(Callee::AssocFn {
				target_type: qualifier,
				method: member,
			});
			return sig.ret_type;
		}

		if self.env.inherent_methods.contains_key(&(target_ty, member)) {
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

	pub(super) fn check_method_call(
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
			self.call_targets[call_id] = Some(Callee::DuckMethod { method });
			return TypeId::UNKNOWN;
		}

		// 2. Statically known `List[T]` intrinsic methods.
		if let TypeKind::List(elem_ty) = self.env.types.kind(recv_ty) {
			return self.check_list_method(call_id, call_span, elem_ty, method_name, args, &arg_types);
		}

		// 3. Dynamic dispatch on an interface-typed receiver (`s: Shape`).
		if let TypeKind::Interface(iface_id) = self.env.types.kind(recv_ty) {
			return self.check_interface_method(call_id, call_span, iface_id, method, args, &arg_types);
		}

		// 4. Static dispatch on concrete `Struct` or `Enum`.
		if matches!(
			self.env.types.kind(recv_ty),
			TypeKind::Struct(_) | TypeKind::Enum(_)
		) {
			return self.check_nominal_method(call_id, call_span, recv_ty, method, args, &arg_types);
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

	fn check_list_method(
		&mut self,
		call_id: ExprId,
		call_span: Span,
		elem_ty: TypeId,
		method_name: &str,
		args: &[ExprId],
		arg_types: &[TypeId],
	) -> TypeId {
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
		} else if method_name == "push" && !self.env.is_assignable(elem_ty, arg_types[0]) {
			self.errors.push(SemaError::new(
				format!(
					"mismatched argument for `List.push`: expected `{}`, found `{}`",
					self.ty_name(elem_ty),
					self.ty_name(arg_types[0])
				),
				self.ast[args[0]].span,
			));
		}

		self.call_targets[call_id] = Some(Callee::Method(intrinsic));
		ret_ty
	}

	fn check_interface_method(
		&mut self,
		call_id: ExprId,
		call_span: Span,
		iface_id: u32,
		method: Symbol,
		args: &[ExprId],
		arg_types: &[TypeId],
	) -> TypeId {
		let Some((iface_name, iface_info)) = self
			.env
			.interface_defs
			.iter()
			.find(|(_, info)| info.interface_id == iface_id)
			.map(|(&sym, info)| (sym, info.clone()))
		else {
			return TypeId::UNKNOWN;
		};

		let iface_str = self.sym_name(iface_name);
		let method_name = self.sym_name(method);
		let Some(m_info) = iface_info.methods.get(&method) else {
			self.errors.push(SemaError::new(
				format!("no method `{method_name}` found on interface `{iface_str}`"),
				call_span,
			));
			return TypeId::UNKNOWN;
		};

		self.verify_call_args(call_span, method_name, &m_info.params, m_info.span, args, arg_types);
		self.call_targets[call_id] = Some(Callee::InterfaceMethod {
			interface_id: iface_id,
			slot_idx: m_info.slot_idx,
			method,
		});
		m_info.ret_type
	}

	fn check_nominal_method(
		&mut self,
		call_id: ExprId,
		call_span: Span,
		recv_ty: TypeId,
		method: Symbol,
		args: &[ExprId],
		arg_types: &[TypeId],
	) -> TypeId {
		let method_name = self.sym_name(method);

		// Inherent methods shadow interface methods.
		if let Some(sig) = self.env.inherent_methods.get(&(recv_ty, method)).cloned() {
			let target_type = self
				.env
				.impl_blocks
				.iter()
				.find(|imp| imp.target_ty == recv_ty && imp.interface_name.is_none())
				.map(|imp| imp.target_type)
				.expect("inherent method must have an owning impl block");
			self.verify_call_args(call_span, method_name, &sig.params, sig.span, args, arg_types);
			self.call_targets[call_id] = Some(Callee::StaticMethod {
				target_type,
				interface_name: None,
				method,
			});
			return sig.ret_type;
		}

		let matches: Vec<ImplInfo> = self
			.env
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
				TypeId::UNKNOWN
			}
			[imp] => {
				let sig = &imp.methods[&method];
				self.verify_call_args(call_span, method_name, &sig.params, sig.span, args, arg_types);
				self.call_targets[call_id] = Some(Callee::StaticMethod {
					target_type: imp.target_type,
					interface_name: imp.interface_name,
					method,
				});
				sig.ret_type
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
				TypeId::UNKNOWN
			}
		}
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
			if !self.env.is_assignable(expected, actual) {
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
}