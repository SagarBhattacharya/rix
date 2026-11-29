use rustc_hash::{FxHashMap, FxHashSet};

use crate::FxIndexMap;
use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{Span, Symbol};
use crate::frontend::semantic::collect::types::{TypeId, TypeKind, TypePool};

#[derive(Debug, Clone)]
pub struct StructInfo {
	pub type_id: u32,
	pub fields: FxIndexMap<Symbol, TypeId>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum VariantShape {
	Unit,
	Tuple(Vec<TypeId>),
	Struct { fields: FxIndexMap<Symbol, TypeId> },
}

#[derive(Debug, Clone)]
pub struct VariantInfo {
	pub variant_idx: u32,
	pub shape: VariantShape,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumInfo {
	pub enum_id: u16,
	pub variants: FxHashMap<Symbol, VariantInfo>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceMethodInfo {
	pub slot_idx: u32,
	pub has_self: bool,
	/// Explicit parameters (excluding `self`).
	pub params: Vec<TypeId>,
	pub ret_type: TypeId,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct InterfaceInfo {
	pub interface_id: u32,
	/// Preserves declaration order so `slot_idx` matches vtable layout.
	pub methods: FxIndexMap<Symbol, InterfaceMethodInfo>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImplInfo {
	pub interface_name: Option<Symbol>,
	pub interface_id: Option<u32>,
	pub target_type: Symbol,
	pub target_ty: TypeId,
	/// Methods/associated functions implemented in this block (`params` exclude `self`).
	pub methods: FxHashMap<Symbol, FnSigInfo>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnSigInfo {
	pub params: Vec<TypeId>,
	pub ret_type: TypeId,
	pub span: Span,
}

/// Global symbol and type environment produced by top-level declaration collection.
#[derive(Debug, Clone, Default)]
pub struct SymbolEnv {
	pub types: TypePool,
	pub struct_layouts: Vec<StructLayout>,
	pub struct_defs: FxHashMap<Symbol, StructInfo>,
	pub enum_defs: FxHashMap<Symbol, EnumInfo>,
	pub interface_defs: FxHashMap<Symbol, InterfaceInfo>,
	pub impl_blocks: Vec<ImplInfo>,
	/// Inherent `self`-receiver methods keyed by `(concrete_TypeId, method_name)`.
	pub inherent_methods: FxHashMap<(TypeId, Symbol), FnSigInfo>,
	/// Inherent associated functions (no `self`) keyed by `(concrete_TypeId, fn_name)`.
	pub assoc_fns: FxHashMap<(TypeId, Symbol), FnSigInfo>,
	/// Set of `(concrete_TypeId, interface_id)` pairs verified during collection.
	pub implemented_interfaces: FxHashSet<(TypeId, u32)>,
	pub fn_sigs: FxHashMap<Symbol, FnSigInfo>,
}

impl SymbolEnv {
	pub fn new() -> Self {
		Self::default()
	}

	/// Checks whether `actual` can be assigned to `expected`, including `ConcreteType -> Interface`.
	pub fn is_assignable(&self, expected: TypeId, actual: TypeId) -> bool {
		if self.types.is_assignable(expected, actual) {
			return true;
		}
		match (self.types.kind(expected), self.types.kind(actual)) {
			(TypeKind::Interface(iface_id), _) => {
				self.implemented_interfaces.contains(&(actual, iface_id))
			}
			(TypeKind::List(e), TypeKind::List(a)) => self.is_assignable(e, a),
			(TypeKind::Option(e), TypeKind::Option(a)) => self.is_assignable(e, a),
			(
				TypeKind::Result {
					ok: e_ok,
					err: e_err,
				},
				TypeKind::Result {
					ok: a_ok,
					err: a_err,
				},
			) => self.is_assignable(e_ok, a_ok) && self.is_assignable(e_err, a_err),
			_ => false,
		}
	}

	/// Computes the least upper bound of two types for `if`/`match` branches and list literals.
	pub fn unify(&mut self, a: TypeId, b: TypeId) -> TypeId {
		if a == b || b == TypeId::UNKNOWN || b == TypeId::NEVER {
			return a;
		}
		if a == TypeId::UNKNOWN || a == TypeId::NEVER {
			return b;
		}

		match (self.types.kind(a), self.types.kind(b)) {
			(TypeKind::List(ea), TypeKind::List(eb)) => {
				let elem = self.unify(ea, eb);
				self.types.intern_list(elem)
			}
			(TypeKind::Option(ia), TypeKind::Option(ib)) => {
				let inner = self.unify(ia, ib);
				self.types.intern_option(inner)
			}
			(
				TypeKind::Result {
					ok: ok_a,
					err: err_a,
				},
				TypeKind::Result {
					ok: ok_b,
					err: err_b,
				},
			) => {
				let ok = self.unify(ok_a, ok_b);
				let err = self.unify(err_a, err_b);
				self.types.intern_result(ok, err)
			}
			_ if self.is_assignable(a, b) => a,
			_ if self.is_assignable(b, a) => b,
			_ => TypeId::UNKNOWN,
		}
	}
}
