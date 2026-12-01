use rustc_hash::FxHashMap;

use crate::diagnostics::SemaError;
use crate::parser::frontend::ast::{FnDecl, ImplBlock, Span, Symbol};
use crate::sema::collect::GraphCollector;
use crate::sema::defs::{DefId, FnSigInfo, ImplInfo, InterfaceId, InterfaceInfo, MethodEntry};
use crate::sema::loader::module::ModuleId;
use crate::sema::types::TypeId;

impl GraphCollector<'_> {
	pub(super) fn register_impl(
		&mut self,
		mod_id: ModuleId,
		decl: &ImplBlock,
		seen_impls: &mut FxHashMap<(InterfaceId, TypeId), Span>,
	) {
		let target_str = self.sym_name(decl.target_type);
		let target_ty = match self.scopes[mod_id].types.get(&decl.target_type).copied() {
			Some(DefId::Struct(id)) => self.registry.types.intern_struct(id.0, decl.target_type),
			Some(DefId::Enum(id)) => self.registry.types.intern_enum(id.0, decl.target_type),
			Some(DefId::Interface(_)) => {
				self.emit_in(
					mod_id,
					SemaError::ImplForInterface {
						interface: target_str.to_string(),
						span: decl.span,
					},
				);
				return;
			}
			Some(DefId::Fn(_)) | None => {
				self.emit_in(
					mod_id,
					SemaError::UndefinedImplTarget {
						target: target_str.to_string(),
						span: decl.span,
					},
				);
				return;
			}
		};

		match decl.interface_name {
			Some(iface_sym) => {
				self.register_interface_impl(mod_id, decl, iface_sym, target_ty, seen_impls)
			}
			None => self.register_inherent_impl(mod_id, decl, target_ty),
		}
	}

	fn register_inherent_impl(&mut self, mod_id: ModuleId, decl: &ImplBlock, target_ty: TypeId) {
		let target_str = self.sym_name(decl.target_type);
		let mod_path = self.graph.module(mod_id).canonical_path.clone();
		let mut block_methods: FxHashMap<Symbol, FnSigInfo> =
			FxHashMap::with_capacity_and_hasher(decl.methods.len(), Default::default());

		for method in &decl.methods {
			let m_str = self.sym_name(method.name);
			let prev_span = self
				.registry
				.inherent_methods
				.get(&(target_ty, method.name))
				.or_else(|| self.registry.assoc_fns.get(&(target_ty, method.name)))
				.map(|entry| entry.sig.span);

			if let Some(prev) = prev_span {
				self.emit_in(
					mod_id,
					SemaError::DuplicateInherentItem {
						method: m_str.to_string(),
						target: target_str.to_string(),
						span: method.span,
						first_defined: prev,
					},
				);
				continue;
			}

			let (has_self, params) = self.collect_method_params(mod_id, &method.params);
			let ret_type = self.resolve_callable_return(
				mod_id,
				method.ret_type.as_ref(),
				method.throws_type.as_ref(),
				TypeId::UNIT,
			);

			let sig = FnSigInfo {
				mangled_name: format!("{mod_path}${target_str}__{m_str}"),
				params,
				ret_type,
				span: method.span,
			};
			let entry = MethodEntry {
				module: mod_id,
				is_pub: method.is_pub,
				sig: sig.clone(),
			};

			if has_self {
				self
					.registry
					.inherent_methods
					.insert((target_ty, method.name), entry);
			} else {
				self
					.registry
					.assoc_fns
					.insert((target_ty, method.name), entry);
			}
			block_methods.insert(method.name, sig);
		}

		self.registry.impl_blocks.push(ImplInfo {
			module: mod_id,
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
		mod_id: ModuleId,
		decl: &ImplBlock,
		iface_sym: Symbol,
		target_ty: TypeId,
		seen_impls: &mut FxHashMap<(InterfaceId, TypeId), Span>,
	) {
		let iface_str = self.sym_name(iface_sym);
		let target_str = self.sym_name(decl.target_type);
		let mod_path = self.graph.module(mod_id).canonical_path.clone();

		let Some(DefId::Interface(iface_id)) = self.scopes[mod_id].types.get(&iface_sym).copied()
		else {
			self.emit_in(
				mod_id,
				SemaError::UndefinedInterface {
					interface: iface_str.to_string(),
					span: decl.span,
				},
			);
			return;
		};

		if let Some(&prev_span) = seen_impls.get(&(iface_id, target_ty)) {
			self.emit_in(
				mod_id,
				SemaError::ConflictingInterfaceImpl {
					interface: iface_str.to_string(),
					target: target_str.to_string(),
					span: decl.span,
					first_impl: prev_span,
				},
			);
			return;
		}

		seen_impls.insert((iface_id, target_ty), decl.span);
		let iface_info = self.registry.interface_def(iface_id).info.clone();

		let mut impl_methods: FxHashMap<Symbol, FnSigInfo> =
			FxHashMap::with_capacity_and_hasher(decl.methods.len(), Default::default());
		let mut all_valid = true;

		for method in &decl.methods {
			if let Some(prev) = impl_methods.get(&method.name) {
				self.emit_in(
					mod_id,
					SemaError::DuplicateImplMethod {
						method: self.sym_name(method.name).to_string(),
						interface: iface_str.to_string(),
						target: target_str.to_string(),
						span: method.span,
						first_defined: prev.span,
					},
				);
				all_valid = false;
				continue;
			}

			match self.verify_interface_method(
				mod_id,
				&mod_path,
				target_str,
				method,
				iface_str,
				&iface_info,
			) {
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
			self.emit_in(
				mod_id,
				SemaError::MissingInterfaceMethods {
					interface: iface_str.to_string(),
					target: target_str.to_string(),
					missing: missing.join(", "),
					span: decl.span,
				},
			);
			all_valid = false;
		}

		if all_valid {
			self
				.registry
				.implemented_interfaces
				.insert((target_ty, iface_id));
		}

		self.registry.impl_blocks.push(ImplInfo {
			module: mod_id,
			interface_name: Some(iface_sym),
			interface_id: Some(iface_id),
			target_type: decl.target_type,
			target_ty,
			methods: impl_methods,
			span: decl.span,
		});
	}

	fn verify_interface_method(
		&mut self,
		mod_id: ModuleId,
		mod_path: &str,
		target_str: &str,
		method: &FnDecl,
		iface_str: &str,
		iface_info: &InterfaceInfo,
	) -> Option<(FnSigInfo, bool)> {
		let m_str = self.sym_name(method.name);
		let (has_self, params) = self.collect_method_params(mod_id, &method.params);
		let ret_type = self.resolve_callable_return(
			mod_id,
			method.ret_type.as_ref(),
			method.throws_type.as_ref(),
			TypeId::UNIT,
		);

		let Some(expected_sig) = iface_info.methods.get(&method.name) else {
			self.emit_in(
				mod_id,
				SemaError::MethodNotInInterface {
					method: m_str.to_string(),
					interface: iface_str.to_string(),
					span: method.span,
				},
			);
			return None;
		};

		let mut ok = true;
		if has_self != expected_sig.has_self {
			self.emit_in(
				mod_id,
				SemaError::InterfaceReceiverMismatch {
					method: m_str.to_string(),
					span: method.span,
					declared_at: expected_sig.span,
				},
			);
			ok = false;
		}

		if params.len() != expected_sig.params.len() {
			self.emit_in(
				mod_id,
				SemaError::InterfaceParamCountMismatch {
					method: m_str.to_string(),
					expected: expected_sig.params.len(),
					found: params.len(),
					span: method.span,
					declared_at: expected_sig.span,
				},
			);
			ok = false;
		} else {
			for (idx, (&actual_p, &expected_p)) in params.iter().zip(&expected_sig.params).enumerate() {
				if actual_p != expected_p {
					self.emit_in(
						mod_id,
						SemaError::InterfaceParamTypeMismatch {
							index: idx + 1,
							method: m_str.to_string(),
							actual: self.ty_name(actual_p),
							expected: self.ty_name(expected_p),
							span: method.span,
							declared_at: expected_sig.span,
						},
					);
					ok = false;
				}
			}
		}

		if ret_type != expected_sig.ret_type {
			self.emit_in(
				mod_id,
				SemaError::InterfaceReturnTypeMismatch {
					method: m_str.to_string(),
					actual: self.ty_name(ret_type),
					expected: self.ty_name(expected_sig.ret_type),
					span: method.span,
					declared_at: expected_sig.span,
				},
			);
			ok = false;
		}

		Some((
			FnSigInfo {
				mangled_name: format!("{mod_path}${target_str}__{iface_str}__{m_str}"),
				params,
				ret_type,
				span: method.span,
			},
			ok,
		))
	}
}
