use rustc_hash::{FxHashMap, FxHashSet};
use rix_abi::{BuiltinFn, IntrinsicMethod};
use typed_index_collections::{ti_vec, TiVec};
use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{AstRepo, ExprId, Span, StmtId, Symbol};
use crate::frontend::semantic::types::{NominalKind, TypeId, TypeKind, TypePool};
use crate::FxIndexMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemaError {
	pub message: String,
	pub primary: Span,
	pub note: Option<(Span, String)>,
}

impl SemaError {
	pub fn new(message: impl Into<String>, primary: Span) -> Self {
		Self {
			message: message.into(),
			primary,
			note: None,
		}
	}

	pub fn with_note(
		message: impl Into<String>,
		primary: Span,
		note_span: Span,
		note_msg: impl Into<String>,
	) -> Self {
		Self {
			message: message.into(),
			primary,
			note: Some((note_span, note_msg.into())),
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarAccess {
	Immutable,
	Mutable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callee {
	User(Symbol),
	Builtin(BuiltinFn),
	Method(IntrinsicMethod),
	/// Statically resolved inherent (`interface_name: None`) or interface (`Some(...)`) method call.
	StaticMethod {
		target_type: Symbol,
		interface_name: Option<Symbol>,
		method: Symbol,
	},
	/// Associated function call (`Type::func(...)`) without a `self` receiver.
	AssocFn {
		target_type: Symbol,
		method: Symbol,
	},
	/// Tuple-style enum constructor (`Enum::Variant(...)`) disambiguated from `PathCall`.
	EnumVariantTuple {
		enum_name: Symbol,
		variant: Symbol,
	},
	/// Dynamically dispatched call on an interface-typed receiver (`s: Shape`).
	InterfaceMethod {
		interface_id: u32,
		slot_idx: u32,
		method: Symbol,
	},
	/// Runtime name-based dispatch on a gradually typed (`Unknown`) receiver.
	DuckMethod {
		method: Symbol,
	},
}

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
	Struct {
		fields: FxIndexMap<Symbol, TypeId>,
	},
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

#[derive(Debug, Clone)]
pub struct ResolvedModule {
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
	/// Set of `(concrete_TypeId, interface_id)` pairs verified by `collect`.
	pub implemented_interfaces: FxHashSet<(TypeId, u32)>,
	pub fn_sigs: FxHashMap<Symbol, FnSigInfo>,

	/// Indexed by `ExprId`.
	pub expr_types: TiVec<ExprId, TypeId>,
	/// Indexed by `ExprId` for `ExprKind::Ident` reads/writes.
	pub ident_access: TiVec<ExprId, Option<VarAccess>>,
	/// Indexed by `StmtId` for `StmtKind::VarDecl` bindings.
	pub decl_access: TiVec<StmtId, Option<VarAccess>>,
	/// Indexed by `ExprId` for `Call`, `MethodCall`, and `PathCall`.
	pub call_targets: TiVec<ExprId, Option<Callee>>,
	/// Indexed by `ExprId` for `ExprKind::Match` (`true` = proven exhaustive).
	pub exhaustive_matches: TiVec<ExprId, bool>,
}

impl ResolvedModule {
	pub fn new(ast: &AstRepo) -> Self {
		let exprs = ast.expr_count();
		let stmts = ast.stmt_count();

		Self {
			types: TypePool::new(),
			struct_layouts: Vec::new(),
			struct_defs: FxHashMap::default(),
			enum_defs: FxHashMap::default(),
			interface_defs: FxHashMap::default(),
			impl_blocks: Vec::new(),
			inherent_methods: FxHashMap::default(),
			assoc_fns: FxHashMap::default(),
			implemented_interfaces: FxHashSet::default(),
			fn_sigs: FxHashMap::default(),
			expr_types: ti_vec![TypeId::UNKNOWN; exprs],
			ident_access: ti_vec![None; exprs],
			decl_access: ti_vec![None; stmts],
			call_targets: ti_vec![None; exprs],
			exhaustive_matches: ti_vec![false; exprs],
		}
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
			_ => false,
		}
	}

	#[inline]
	pub fn type_of(&self, id: ExprId) -> TypeId {
		self.expr_types[id]
	}

	#[inline]
	pub fn set_type(&mut self, id: ExprId, ty: TypeId) {
		self.expr_types[id] = ty;
	}

	#[inline]
	pub fn access_of_expr(&self, id: ExprId) -> Option<VarAccess> {
		self.ident_access[id]
	}

	#[inline]
	pub fn access_of_stmt(&self, id: StmtId) -> Option<VarAccess> {
		self.decl_access[id]
	}

	#[inline]
	pub fn callee_of(&self, id: ExprId) -> Option<&Callee> {
		self.call_targets[id].as_ref()
	}

	#[inline]
	pub fn is_match_exhaustive(&self, id: ExprId) -> bool {
		self.exhaustive_matches[id]
	}

	/// Looks up a registered struct, enum, or interface by its interned symbol.
	pub fn lookup_nominal(&self, sym: Symbol) -> Option<NominalKind> {
		if let Some(info) = self.struct_defs.get(&sym) {
			Some(NominalKind::Struct(info.type_id))
		} else if let Some(info) = self.enum_defs.get(&sym) {
			Some(NominalKind::Enum(info.enum_id))
		} else if let Some(info) = self.interface_defs.get(&sym) {
			Some(NominalKind::Interface(info.interface_id))
		} else {
			None
		}
	}
}