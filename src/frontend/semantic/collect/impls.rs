use rustc_hash::FxHashMap;

use crate::diagnostics::SemaError;
use crate::frontend::ast::{FnDecl, ImplBlock, Span, Symbol};
use crate::frontend::semantic::collect::syms::{FnSigInfo, ImplInfo, InterfaceInfo};
use crate::frontend::semantic::collect::types::TypeId;
use crate::frontend::semantic::collect::{Collector, DeclaredType};

impl Collector<'_> {
	pub(super) fn register_impl(
		&mut self,
		decl: &ImplBlock,
		seen_impls: &mut FxHashMap<(Symbol, Symbol), Span>,
	) {
		let target_str = self.sym_name(decl.target_type);
		let target_ty = match self.type_names.get(&decl.target_type) {
			Some(&DeclaredType::Struct(id, _)) => self.env.types.intern_struct(id, decl.target_type),
			Some(&DeclaredType::Enum(id, _)) => self.env.types.intern_enum(id, decl.target_type),
			Some(&DeclaredType::Interface(_, _)) => {
				self.errors.push(SemaError::ImplForInterface {
					interface: target_str.to_string(),
					span: decl.span,
				});
				return;
			}
			None => {
				self.errors.push(SemaError::UndefinedImplTarget {
					target: target_str.to_string(),
					span: decl.span,
				});
				return;
			}
		};

		match decl.interface_name {
			Some(iface_sym) => self.register_interface_impl(decl, iface_sym, target_ty, seen_impls),
			None => self.register_inherent_impl(decl, target_ty),
		}
	}

	fn register_inherent_impl(&mut self, decl: &ImplBlock, target_ty: TypeId) {
		let target_str = self.sym_name(decl.target_type);
		let mut block_methods: FxHashMap<Symbol, FnSigInfo> =
			FxHashMap::with_capacity_and_hasher(decl.methods.len(), Default::default());

		for method in &decl.methods {
			let m_str = self.sym_name(method.name);
			let prev_span = self
				.env
				.inherent_methods
				.get(&(target_ty, method.name))
				.or_else(|| self.env.assoc_fns.get(&(target_ty, method.name)))
				.map(|sig| sig.span);

			if let Some(prev) = prev_span {
				self.errors.push(SemaError::DuplicateInherentItem {
					method: m_str.to_string(),
					target: target_str.to_string(),
					span: method.span,
					first_defined: prev,
				});
				continue;
			}

			let (has_self, params) = self.collect_method_params(&method.params);
			let ret_type = self.resolve_callable_return(
				method.ret_type.as_ref(),
				method.throws_type.as_ref(),
				TypeId::UNIT,
			);

			let sig = FnSigInfo {
				params,
				ret_type,
				span: method.span,
			};

			if has_self {
				self
					.env
					.inherent_methods
					.insert((target_ty, method.name), sig.clone());
			} else {
				self
					.env
					.assoc_fns
					.insert((target_ty, method.name), sig.clone());
			}
			block_methods.insert(method.name, sig);
		}

		self.env.impl_blocks.push(ImplInfo {
			interface_name: None,
			interface_id: None,
			target_type: decl.target_type,
			target_ty,
			methods: block_methods,
			span: decl.span,
		});
	}

	fn register_interface_impl(
		&mut self,
		decl: &ImplBlock,
		iface_sym: Symbol,
		target_ty: TypeId,
		seen_impls: &mut FxHashMap<(Symbol, Symbol), Span>,
	) {
		let iface_str = self.sym_name(iface_sym);
		let target_str = self.sym_name(decl.target_type);

		let Some(iface_info) = self.env.interface_defs.get(&iface_sym).cloned() else {
			self.errors.push(SemaError::UndefinedInterface {
				interface: iface_str.to_string(),
				span: decl.span,
			});
			return;
		};

		if let Some(&prev_span) = seen_impls.get(&(iface_sym, decl.target_type)) {
			self.errors.push(SemaError::ConflictingInterfaceImpl {
				interface: iface_str.to_string(),
				target: target_str.to_string(),
				span: decl.span,
				first_impl: prev_span,
			});
			return;
		}

		seen_impls.insert((iface_sym, decl.target_type), decl.span);

		let mut impl_methods: FxHashMap<Symbol, FnSigInfo> =
			FxHashMap::with_capacity_and_hasher(decl.methods.len(), Default::default());
		let mut all_valid = true;

		for method in &decl.methods {
			if let Some(prev) = impl_methods.get(&method.name) {
				self.errors.push(SemaError::DuplicateImplMethod {
					method: self.sym_name(method.name).to_string(),
					interface: iface_str.to_string(),
					target: target_str.to_string(),
					span: method.span,
					first_defined: prev.span,
				});
				all_valid = false;
				continue;
			}

			match self.verify_interface_method(method, iface_str, &iface_info) {
				Some((sig, valid)) => {
					impl_methods.insert(method.name, sig);
					all_valid &= valid;
				}
				None => {
					all_valid = false;
				}
			}
		}

		let missing: Vec<&str> = iface_info
			.methods
			.keys()
			.filter(|m| !impl_methods.contains_key(*m))
			.map(|&m| self.sym_name(m))
			.collect();

		if !missing.is_empty() {
			self.errors.push(SemaError::MissingInterfaceMethods {
				interface: iface_str.to_string(),
				target: target_str.to_string(),
				missing: missing.join(", "),
				span: decl.span,
			});
			all_valid = false;
		}

		if all_valid {
			self
				.env
				.implemented_interfaces
				.insert((target_ty, iface_info.interface_id));
		}

		self.env.impl_blocks.push(ImplInfo {
			interface_name: Some(iface_sym),
			interface_id: Some(iface_info.interface_id),
			target_type: decl.target_type,
			target_ty,
			methods: impl_methods,
			span: decl.span,
		});
	}

	fn verify_interface_method(
		&mut self,
		method: &FnDecl,
		iface_str: &str,
		iface_info: &InterfaceInfo,
	) -> Option<(FnSigInfo, bool)> {
		let m_str = self.sym_name(method.name);
		let (has_self, params) = self.collect_method_params(&method.params);
		let ret_type = self.resolve_callable_return(
			method.ret_type.as_ref(),
			method.throws_type.as_ref(),
			TypeId::UNIT,
		);

		let Some(expected_sig) = iface_info.methods.get(&method.name) else {
			self.errors.push(SemaError::MethodNotInInterface {
				method: m_str.to_string(),
				interface: iface_str.to_string(),
				span: method.span,
			});
			return None;
		};

		let mut ok = true;
		if has_self != expected_sig.has_self {
			self.errors.push(SemaError::InterfaceReceiverMismatch {
				method: m_str.to_string(),
				span: method.span,
				declared_at: expected_sig.span,
			});
			ok = false;
		}

		if params.len() != expected_sig.params.len() {
			self.errors.push(SemaError::InterfaceParamCountMismatch {
				method: m_str.to_string(),
				expected: expected_sig.params.len(),
				found: params.len(),
				span: method.span,
				declared_at: expected_sig.span,
			});
			ok = false;
		} else {
			for (idx, (&actual_p, &expected_p)) in params.iter().zip(&expected_sig.params).enumerate() {
				if actual_p != expected_p {
					self.errors.push(SemaError::InterfaceParamTypeMismatch {
						index: idx + 1,
						method: m_str.to_string(),
						actual: self.ty_name(actual_p),
						expected: self.ty_name(expected_p),
						span: method.span,
						declared_at: expected_sig.span,
					});
					ok = false;
				}
			}
		}

		if ret_type != expected_sig.ret_type {
			self.errors.push(SemaError::InterfaceReturnTypeMismatch {
				method: m_str.to_string(),
				actual: self.ty_name(ret_type),
				expected: self.ty_name(expected_sig.ret_type),
				span: method.span,
				declared_at: expected_sig.span,
			});
			ok = false;
		}

		Some((
			FnSigInfo {
				params,
				ret_type,
				span: method.span,
			},
			ok,
		))
	}
}
