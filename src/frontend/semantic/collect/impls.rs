use rustc_hash::FxHashMap;

use crate::frontend::ast::{FnDecl, ImplBlock, Span, Symbol};
use crate::frontend::semantic::SemaError;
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
				self.errors.push(SemaError::new(
					format!("cannot write `impl` block for interface `{target_str}`"),
					decl.span,
				));
				return;
			}
			None => {
				self.errors.push(SemaError::new(
					format!("undefined target type `{target_str}` in `impl` block"),
					decl.span,
				));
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
				self.errors.push(SemaError::with_note(
					format!("duplicate inherent item `{m_str}` on `{target_str}`"),
					method.span,
					prev,
					"first defined here",
				));
				continue;
			}

			let (has_self, params) = self.collect_method_params(&method.params);
			let ret_type = method
				.ret_type
				.as_ref()
				.map_or(TypeId::UNIT, |ann| self.resolve_ann(ann));

			let sig = FnSigInfo {
				params,
				ret_type,
				span: method.span,
			};

			if has_self {
				self.env
					.inherent_methods
					.insert((target_ty, method.name), sig.clone());
			} else {
				self.env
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
			self.errors.push(SemaError::new(
				format!("undefined interface `{iface_str}`"),
				decl.span,
			));
			return;
		};

		if let Some(&prev_span) = seen_impls.get(&(iface_sym, decl.target_type)) {
			self.errors.push(SemaError::with_note(
				format!("conflicting implementations of interface `{iface_str}` for `{target_str}`"),
				decl.span,
				prev_span,
				"first implemented here",
			));
			return;
		}
		seen_impls.insert((iface_sym, decl.target_type), decl.span);

		let mut impl_methods: FxHashMap<Symbol, FnSigInfo> =
			FxHashMap::with_capacity_and_hasher(decl.methods.len(), Default::default());
		let mut all_valid = true;

		for method in &decl.methods {
			if let Some(prev) = impl_methods.get(&method.name) {
				let m_str = self.sym_name(method.name);
				self.errors.push(SemaError::with_note(
					format!("duplicate method `{m_str}` in `impl {iface_str} for {target_str}`"),
					method.span,
					prev.span,
					"first defined here",
				));
				all_valid = false;
				continue;
			}

			match self.verify_interface_method(method, iface_str, &iface_info) {
				Some(sig) => {
					impl_methods.insert(method.name, sig);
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
			self.errors.push(SemaError::new(
				format!(
					"not all `{iface_str}` methods implemented for `{target_str}`; missing: {}",
					missing.join(", ")
				),
				decl.span,
			));
			all_valid = false;
		}

		if all_valid {
			self.env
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
	) -> Option<FnSigInfo> {
		let m_str = self.sym_name(method.name);
		let (has_self, params) = self.collect_method_params(&method.params);
		let ret_type = method
			.ret_type
			.as_ref()
			.map_or(TypeId::UNIT, |ann| self.resolve_ann(ann));

		let Some(expected_sig) = iface_info.methods.get(&method.name) else {
			self.errors.push(SemaError::new(
				format!("method `{m_str}` is not a member of interface `{iface_str}`"),
				method.span,
			));
			return None;
		};

		let mut ok = true;
		if has_self != expected_sig.has_self {
			self.errors.push(SemaError::with_note(
				format!("method `{m_str}` has mismatched `self` receiver"),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			ok = false;
		}

		if params.len() != expected_sig.params.len() {
			self.errors.push(SemaError::with_note(
				format!(
					"method `{m_str}` expects {} parameter(s), found {}",
					expected_sig.params.len(),
					params.len()
				),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			ok = false;
		} else {
			for (idx, (&actual_p, &expected_p)) in params.iter().zip(&expected_sig.params).enumerate() {
				if actual_p != expected_p {
					self.errors.push(SemaError::with_note(
						format!(
							"parameter {} of `{m_str}` has type `{}`, expected `{}`",
							idx + 1,
							self.ty_name(actual_p),
							self.ty_name(expected_p)
						),
						method.span,
						expected_sig.span,
						"declared in interface here",
					));
					ok = false;
				}
			}
		}

		if ret_type != expected_sig.ret_type {
			self.errors.push(SemaError::with_note(
				format!(
					"method `{m_str}` return type `{}` does not match interface return type `{}`",
					self.ty_name(ret_type),
					self.ty_name(expected_sig.ret_type)
				),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			ok = false;
		}

		ok.then_some(FnSigInfo {
			params,
			ret_type,
			span: method.span,
		})
	}
}