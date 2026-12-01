use rustc_hash::{FxHashMap, FxHashSet};
use typed_index_collections::TiVec;

use crate::FxIndexMap;
use crate::backend::rix_ir::StructLayout;
use crate::parser::frontend::ast::{Span, Symbol};
use crate::sema::loader::module::ModuleId;
use crate::sema::types::{TypeId, TypeKind, TypePool};

macro_rules! define_def_id {
	($name:ident, $raw:ty) => {
		#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
		pub struct $name(pub $raw);

		impl $name {
			#[inline]
			pub const fn index(self) -> usize {
				self.0 as usize
			}
		}

		impl From<usize> for $name {
			#[inline]
			fn from(idx: usize) -> Self {
				Self(<$raw>::try_from(idx).expect(concat!(stringify!($name), " overflow")))
			}
		}

		impl From<$name> for usize {
			#[inline]
			fn from(id: $name) -> usize {
				id.0 as usize
			}
		}
	};
}

define_def_id!(StructId, u32);
define_def_id!(EnumId, u16); // 0 = Option, 1 = Result; user enums start at 2
define_def_id!(InterfaceId, u32);
define_def_id!(FnId, u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefId {
	Struct(StructId),
	Enum(EnumId),
	Interface(InterfaceId),
	Fn(FnId),
}

#[derive(Debug, Clone)]
pub struct DefMeta {
	pub module: ModuleId,
	pub name: Symbol,
	pub is_pub: bool,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct GlobalDef<T> {
	pub meta: DefMeta,
	pub info: T,
}

#[derive(Debug, Clone, Default)]
pub struct StructInfo {
	pub fields: FxIndexMap<Symbol, TypeId>,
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

#[derive(Debug, Clone, Default)]
pub struct EnumInfo {
	pub variants: FxHashMap<Symbol, VariantInfo>,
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

#[derive(Debug, Clone, Default)]
pub struct InterfaceInfo {
	/// Preserves declaration order so `slot_idx` matches vtable layout.
	pub methods: FxIndexMap<Symbol, InterfaceMethodInfo>,
}

#[derive(Debug, Clone)]
pub struct FnSigInfo {
	pub mangled_name: String,
	/// Explicit parameters (excluding `self`).
	pub params: Vec<TypeId>,
	pub ret_type: TypeId,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImplInfo {
	pub module: ModuleId,
	pub interface_name: Option<Symbol>,
	pub interface_id: Option<InterfaceId>,
	pub target_type: Symbol,
	pub target_ty: TypeId,
	pub methods: FxHashMap<Symbol, FnSigInfo>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MethodEntry {
	pub module: ModuleId,
	pub is_pub: bool,
	pub sig: FnSigInfo,
}

/// Program-wide type pool and nominal/callable definitions shared across all modules.
#[derive(Debug, Clone, Default)]
pub struct DefRegistry {
	pub types: TypePool,
	pub structs: TiVec<StructId, GlobalDef<StructInfo>>,
	pub struct_layouts: Vec<StructLayout>,
	/// Indexed by `EnumId.0 - 2` (0 and 1 are reserved for `Option` and `Result`).
	pub enums: Vec<GlobalDef<EnumInfo>>,
	pub interfaces: TiVec<InterfaceId, GlobalDef<InterfaceInfo>>,
	pub fns: TiVec<FnId, GlobalDef<FnSigInfo>>,
	pub impl_blocks: Vec<ImplInfo>,
	/// Inherent `self`-receiver methods keyed by `(concrete_TypeId, method_name)`.
	pub inherent_methods: FxHashMap<(TypeId, Symbol), MethodEntry>,
	/// Inherent associated functions (no `self`) keyed by `(concrete_TypeId, fn_name)`.
	pub assoc_fns: FxHashMap<(TypeId, Symbol), MethodEntry>,
	/// Verified `(concrete_TypeId, InterfaceId)` conformance pairs across the program.
	pub implemented_interfaces: FxHashSet<(TypeId, InterfaceId)>,
}

impl DefRegistry {
	pub fn new() -> Self {
		Self::default()
	}

	#[inline]
	pub fn struct_def(&self, id: StructId) -> &GlobalDef<StructInfo> {
		&self.structs[id]
	}

	#[inline]
	pub fn enum_def(&self, id: EnumId) -> &GlobalDef<EnumInfo> {
		&self.enums[(id.0 - 2) as usize]
	}

	#[inline]
	pub fn enum_def_mut(&mut self, id: EnumId) -> &mut GlobalDef<EnumInfo> {
		&mut self.enums[(id.0 - 2) as usize]
	}

	#[inline]
	pub fn interface_def(&self, id: InterfaceId) -> &GlobalDef<InterfaceInfo> {
		&self.interfaces[id]
	}

	#[inline]
	pub fn fn_def(&self, id: FnId) -> &GlobalDef<FnSigInfo> {
		&self.fns[id]
	}

	pub fn is_assignable(&self, expected: TypeId, actual: TypeId) -> bool {
		if self.types.is_assignable(expected, actual) {
			return true;
		}
		match (self.types.kind(expected), self.types.kind(actual)) {
			(TypeKind::Interface(iface_id), _) => self
				.implemented_interfaces
				.contains(&(actual, InterfaceId(iface_id))),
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

/// Thin per-module namespace mapping visible local `Symbol`s to global `DefId`s or imported modules.
#[derive(Debug, Clone, Default)]
pub struct ModuleScope {
	pub types: FxHashMap<Symbol, DefId>,
	pub values: FxHashMap<Symbol, FnId>,
	pub modules: FxHashMap<Symbol, ModuleId>,
	/// Top-level items declared in this module (`name -> (DefId, is_pub, span)`),
	/// used by importers to distinguish `PrivateImportItem` from `UnresolvedImportItem`.
	pub declared_items: FxHashMap<Symbol, (DefId, bool, Span)>,
}

impl ModuleScope {
	#[inline]
	pub fn lookup_nominal(&self, sym: Symbol) -> Option<crate::sema::types::NominalKind> {
		use crate::sema::types::NominalKind;
		match self.types.get(&sym).copied() {
			Some(DefId::Struct(id)) => Some(NominalKind::Struct(id.0)),
			Some(DefId::Enum(id)) => Some(NominalKind::Enum(id.0)),
			Some(DefId::Interface(id)) => Some(NominalKind::Interface(id.0)),
			Some(DefId::Fn(_)) | None => None,
		}
	}
}
