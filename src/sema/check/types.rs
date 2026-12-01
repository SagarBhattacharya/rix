use rix_abi::{BuiltinFn, IntrinsicMethod};
use typed_index_collections::{TiVec, ti_vec};

use crate::parser::frontend::ast::{AstRepo, ExprId, PatternId, StmtId, Symbol};
use crate::sema::defs::{DefRegistry, EnumId, FnId, InterfaceId};
use crate::sema::loader::module::ModuleId;
use crate::sema::types::TypeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarAccess {
	Immutable,
	Mutable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryKind {
	Option,
	Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImplicitEnumCtor {
	OptionSome,
	OptionNone,
	ResultOk,
	ResultErr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callee {
	/// Direct or module-qualified (`db::fetch()`) user function resolved to a global [`FnId`].
	UserFn(FnId),
	Builtin(BuiltinFn),
	Method(IntrinsicMethod),
	/// Statically resolved inherent (`interface_id: None`) or interface (`Some(...)`) method call.
	StaticMethod {
		target_ty: TypeId,
		interface_id: Option<InterfaceId>,
		method: Symbol,
	},
	/// Associated function call (`Type::func(...)`) without a `self` receiver.
	AssocFn {
		target_ty: TypeId,
		method: Symbol,
	},
	/// Tuple-style enum constructor (`Enum::Variant(...)`) disambiguated from `PathCall`.
	EnumVariantTuple {
		enum_id: EnumId,
		variant: Symbol,
	},
	/// Dynamically dispatched call on an interface-typed receiver (`s: Shape`).
	InterfaceMethod {
		interface_id: InterfaceId,
		slot_idx: u32,
		method: Symbol,
	},
	/// Runtime name-based dispatch on a gradually typed (`Unknown`) receiver.
	DuckMethod {
		method: Symbol,
	},
}

/// Per-module type-checking side tables indexed by module-local AST node IDs.
#[derive(Debug, Clone)]
pub struct CheckedModule {
	pub expr_types: TiVec<ExprId, TypeId>,
	pub ident_access: TiVec<ExprId, Option<VarAccess>>,
	pub decl_access: TiVec<StmtId, Option<VarAccess>>,
	pub call_targets: TiVec<ExprId, Option<Callee>>,
	pub enum_patterns: TiVec<PatternId, Option<EnumId>>,
	pub exhaustive_matches: TiVec<ExprId, bool>,
	pub try_kinds: TiVec<ExprId, Option<TryKind>>,
	pub implicit_enum_ctors: TiVec<ExprId, Option<ImplicitEnumCtor>>,
	pub implicit_return_ctors: TiVec<ExprId, Option<ImplicitEnumCtor>>,
}

impl CheckedModule {
	pub fn new(ast: &AstRepo) -> Self {
		let exprs = ast.expr_count();
		let stmts = ast.stmt_count();
		let patterns = ast.pattern_count();

		Self {
			expr_types: ti_vec![TypeId::UNKNOWN; exprs],
			ident_access: ti_vec![None; exprs],
			decl_access: ti_vec![None; stmts],
			call_targets: ti_vec![None; exprs],
			enum_patterns: ti_vec![None; patterns],
			exhaustive_matches: ti_vec![false; exprs],
			try_kinds: ti_vec![None; exprs],
			implicit_enum_ctors: ti_vec![None; exprs],
			implicit_return_ctors: ti_vec![None; exprs],
		}
	}

	#[inline]
	pub fn type_of(&self, id: ExprId) -> TypeId {
		self.expr_types[id]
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
	pub fn try_kind_of(&self, id: ExprId) -> Option<TryKind> {
		self.try_kinds[id]
	}

	#[inline]
	pub fn is_match_exhaustive(&self, id: ExprId) -> bool {
		self.exhaustive_matches[id]
	}
}

/// Complete semantic output for a [`ModuleGraph`](crate::sema::loader::ModuleGraph).
#[derive(Debug, Clone)]
pub struct CheckedGraph {
	pub registry: DefRegistry,
	pub modules: TiVec<ModuleId, CheckedModule>,
}
