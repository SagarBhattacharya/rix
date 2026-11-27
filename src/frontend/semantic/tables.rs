use indexmap::IndexMap;
use rix_abi::{BuiltinFn, IntrinsicMethod};
use std::collections::HashMap;

use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{AstRepo, ExprId, Span, StmtId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RixType {
	Int,
	Float,
	Bool,
	Str,
	Unit,
	List(Box<RixType>),
	Struct(u32),
	Enum(u16),
	Unknown,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
	User(String),
	Builtin(BuiltinFn),
	Method(IntrinsicMethod),
}

#[derive(Debug, Clone)]
pub struct StructInfo {
	pub type_id: u32,
	pub fields: IndexMap<String, RixType>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum VariantShape {
	Unit,
	Tuple(Vec<RixType>),
	Struct {
		fields: IndexMap<String, RixType>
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
	pub variants: HashMap<String, VariantInfo>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnSigInfo {
	pub params: Vec<RixType>,
	pub ret_type: RixType,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ResolvedModule {
	pub struct_layouts: Vec<StructLayout>,
	pub struct_defs: HashMap<String, StructInfo>,
	pub enum_defs: HashMap<String, EnumInfo>,
	pub fn_sigs: HashMap<String, FnSigInfo>,

	/// Indexed by `ExprId::index()`.
	pub expr_types: Vec<RixType>,
	/// Indexed by `ExprId::index()` for `ExprKind::Ident` reads/writes.
	pub ident_access: Vec<Option<VarAccess>>,
	/// Indexed by `StmtId::index()` for `StmtKind::VarDecl` bindings.
	pub decl_access: Vec<Option<VarAccess>>,
	/// Indexed by `ExprId::index()` for `ExprKind::Call` and `ExprKind::MethodCall`.
	pub call_targets: Vec<Option<Callee>>,
	/// Indexed by `ExprId::index()` for `ExprKind::Match` (`true` = proven exhaustive).
	pub exhaustive_matches: Vec<bool>,
}

impl ResolvedModule {
	pub fn new(ast: &AstRepo) -> Self {
		let exprs = ast.expr_count();
		let stmts = ast.stmt_count();

		Self {
			struct_layouts: Vec::new(),
			struct_defs: HashMap::new(),
			enum_defs: HashMap::new(),
			fn_sigs: HashMap::new(),
			expr_types: vec![RixType::Unknown; exprs],
			ident_access: vec![None; exprs],
			decl_access: vec![None; stmts],
			call_targets: vec![None; exprs],
			exhaustive_matches: vec![false; exprs],
		}
	}

	#[inline]
	pub fn type_of(&self, id: ExprId) -> &RixType {
		&self.expr_types[id.index()]
	}

	#[inline]
	pub fn set_type(&mut self, id: ExprId, ty: RixType) {
		self.expr_types[id.index()] = ty;
	}

	#[inline]
	pub fn access_of_expr(&self, id: ExprId) -> Option<VarAccess> {
		self.ident_access[id.index()]
	}

	#[inline]
	pub fn access_of_stmt(&self, id: StmtId) -> Option<VarAccess> {
		self.decl_access[id.index()]
	}

	#[inline]
	pub fn callee_of(&self, id: ExprId) -> Option<&Callee> {
		self.call_targets[id.index()].as_ref()
	}

	#[inline]
	pub fn is_match_exhaustive(&self, id: ExprId) -> bool {
		self.exhaustive_matches[id.index()]
	}
}