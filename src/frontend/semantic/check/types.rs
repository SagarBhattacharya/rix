use rix_abi::{BuiltinFn, IntrinsicMethod};
use std::ops::Deref;
use typed_index_collections::{TiVec, ti_vec};

use crate::frontend::ast::{AstRepo, ExprId, StmtId, Symbol};
use crate::frontend::semantic::collect::syms::SymbolEnv;
use crate::frontend::semantic::collect::types::TypeId;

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

/// Output of type-checking: immutable [`SymbolEnv`] paired with per-node resolution tables.
#[derive(Debug, Clone)]
pub struct CheckedModule {
	pub env: SymbolEnv,
	pub expr_types: TiVec<ExprId, TypeId>,
	pub ident_access: TiVec<ExprId, Option<VarAccess>>,
	pub decl_access: TiVec<StmtId, Option<VarAccess>>,
	pub call_targets: TiVec<ExprId, Option<Callee>>,
	pub exhaustive_matches: TiVec<ExprId, bool>,
	pub try_kinds: TiVec<ExprId, Option<TryKind>>,
	pub implicit_enum_ctors: TiVec<ExprId, Option<ImplicitEnumCtor>>,
	pub implicit_return_ctors: TiVec<StmtId, Option<ImplicitEnumCtor>>,
}

impl CheckedModule {
	pub fn with_env(ast: &AstRepo, env: SymbolEnv) -> Self {
		let exprs = ast.expr_count();
		let stmts = ast.stmt_count();

		Self {
			env,
			expr_types: ti_vec![TypeId::UNKNOWN; exprs],
			ident_access: ti_vec![None; exprs],
			decl_access: ti_vec![None; stmts],
			call_targets: ti_vec![None; exprs],
			exhaustive_matches: ti_vec![false; exprs],
			try_kinds: ti_vec![None; exprs],
			implicit_enum_ctors: ti_vec![None; exprs],
			implicit_return_ctors: ti_vec![None; stmts],
		}
	}

	pub fn new(ast: &AstRepo) -> Self {
		Self::with_env(ast, SymbolEnv::new())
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
	pub fn try_kind_of(&self, id: ExprId) -> Option<TryKind> {
		self.try_kinds[id]
	}

	#[inline]
	pub fn is_match_exhaustive(&self, id: ExprId) -> bool {
		self.exhaustive_matches[id]
	}
}

impl Deref for CheckedModule {
	type Target = SymbolEnv;

	#[inline]
	fn deref(&self) -> &Self::Target {
		&self.env
	}
}
