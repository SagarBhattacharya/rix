pub use crate::parser::frontend::repo::*;

#[derive(Debug, Clone)]
pub struct Program {
	pub items: Vec<ItemId>,
}

// --- Optional Gradual-Typing Annotations ---

#[derive(Debug, Clone)]
pub struct TypeAnn {
	pub kind: TypeAnnKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypeAnnKind {
	Named { name: Symbol, args: Vec<TypeAnn> },
	Optional(Box<TypeAnn>),
}

#[derive(Debug, Clone)]
pub struct TypeParam {
	pub name: Symbol,
	pub bounds: Vec<TypeAnn>,
	pub span: Span,
}

// --- Top-Level Items ---

#[derive(Debug, Clone)]
pub struct Item {
	pub is_pub: bool,
	pub kind: ItemKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ItemKind {
	Import(ImportDecl),
	Fn(FnDecl),
	Struct(StructDecl),
	Enum(EnumDecl),
	Interface(InterfaceDecl),
	Impl(ImplBlock),
	Error,
}

#[derive(Debug, Clone)]
pub struct ImportDecl {
	pub path: String,
	pub path_span: Span,
	pub kind: ImportKind,
	pub span: Span,
}

impl ImportDecl {
	/// Returns the final path segment used as the default module binding (`"std/io"` -> `"io"`).
	#[inline]
	pub fn default_binding_name(&self) -> &str {
		self.path.rsplit('/').next().unwrap_or(&self.path)
	}
}

#[derive(Debug, Clone)]
pub enum ImportKind {
	Module { alias: Option<Symbol> },
	Named(Vec<ImportItem>),
}

#[derive(Debug, Clone)]
pub struct ImportItem {
	pub name: Symbol,
	pub alias: Option<Symbol>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
	pub is_pub: bool,
	pub name: Symbol,
	pub type_params: Vec<TypeParam>,
	pub params: Vec<Param>,
	pub ret_type: Option<TypeAnn>,
	pub throws_type: Option<TypeAnn>,
	pub body: Block,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnSig {
	pub name: Symbol,
	pub type_params: Vec<TypeParam>,
	pub params: Vec<Param>,
	pub ret_type: Option<TypeAnn>,
	pub throws_type: Option<TypeAnn>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Param {
	SelfParam {
		span: Span,
	},
	Named {
		name: Symbol,
		type_ann: Option<TypeAnn>,
		span: Span,
	},
}

#[derive(Debug, Clone)]
pub struct StructDecl {
	pub name: Symbol,
	pub type_params: Vec<TypeParam>,
	pub fields: Vec<FieldDef>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDef {
	pub name: Symbol,
	pub type_ann: TypeAnn,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
	pub name: Symbol,
	pub type_params: Vec<TypeParam>,
	pub variants: Vec<VariantDef>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct VariantDef {
	pub name: Symbol,
	pub kind: VariantKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum VariantKind {
	Unit,
	Tuple(Vec<TypeAnn>),
	Struct(Vec<FieldDef>),
}

#[derive(Debug, Clone)]
pub struct InterfaceDecl {
	pub name: Symbol,
	pub type_params: Vec<TypeParam>,
	pub methods: Vec<FnSig>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImplBlock {
	pub type_params: Vec<TypeParam>,
	pub interface_name: Option<Symbol>,
	pub target_type: Symbol,
	pub target_type_args: Vec<TypeAnn>,
	pub methods: Vec<FnDecl>,
	pub span: Span,
}

// --- Blocks & Statements ---

#[derive(Debug, Clone)]
pub struct Block {
	pub stmts: Vec<StmtId>,
	pub tail_expr: Option<ExprId>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Stmt {
	pub kind: StmtKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
	VarDecl {
		is_final: bool,
		name: Symbol,
		type_ann: Option<TypeAnn>,
		init: ExprId,
	},
	Assign {
		target: ExprId,
		op: AssignOp,
		value: ExprId,
	},
	While {
		cond: ExprId,
		body: Block,
	},
	For {
		binding: Symbol,
		iter: ExprId,
		body: Block,
	},
	Expr(ExprId),
	Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
	Assign,    // =
	AddAssign, // +=
	SubAssign, // -=
	MulAssign, // *=
	DivAssign, // /=
}

// --- Expressions ---

#[derive(Debug, Clone)]
pub struct Expr {
	pub kind: ExprKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
	Int(i64),
	Float(f64),
	Bool(bool),
	Str(String),
	Ident(Symbol),
	List(Vec<ExprId>),

	Unary {
		op: UnaryOp,
		expr: ExprId,
	},
	Binary {
		lhs: ExprId,
		op: BinaryOp,
		rhs: ExprId,
	},
	Try(ExprId),

	Call {
		callee: ExprId,
		type_args: Vec<TypeAnn>,
		args: Vec<ExprId>,
	},
	MethodCall {
		receiver: ExprId,
		method: Symbol,
		type_args: Vec<TypeAnn>,
		args: Vec<ExprId>,
	},
	FieldAccess {
		object: ExprId,
		field: Symbol,
	},
	Index {
		object: ExprId,
		index: ExprId,
	},

	StructInit {
		name: Symbol,
		type_args: Vec<TypeAnn>,
		fields: Vec<FieldInit>,
	},
	EnumInit {
		enum_name: Symbol,
		type_args: Vec<TypeAnn>,
		variant: Symbol,
		payload: EnumInitPayload,
	},
	PathCall {
		qualifier: Symbol,
		type_args: Vec<TypeAnn>,
		member: Symbol,
		args: Vec<ExprId>,
	},

	Block(Block),
	If {
		cond: ExprId,
		then_branch: Block,
		else_branch: Option<ExprId>,
	},
	Match {
		scrutinee: ExprId,
		arms: Vec<MatchArm>,
	},

	Return(Option<ExprId>),
	Break,
	Continue,
	Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
	Neg,  // -
	Not,  // !
	Move, // move
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
	Add,
	Sub,
	Mul,
	Div,
	Mod,
	Eq,
	Neq,
	Lt,
	Lte,
	Gt,
	Gte,
	And,
	Or,
}

#[derive(Debug, Clone)]
pub struct FieldInit {
	pub name: Symbol,
	pub value: ExprId,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum EnumInitPayload {
	Unit,
	Tuple(Vec<ExprId>),
	Struct(Vec<FieldInit>),
}

#[derive(Debug, Clone)]
pub struct MatchArm {
	pub pattern: PatternId,
	pub body: ExprId,
	pub span: Span,
}

// --- Patterns ---

#[derive(Debug, Clone)]
pub struct Pattern {
	pub kind: PatternKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatternKind {
	Wildcard,
	Int(i64),
	Float(f64),
	Bool(bool),
	Str(String),
	Ident(Symbol),
	Struct {
		name: Symbol,
		fields: Vec<FieldPattern>,
	},
	Enum {
		enum_name: Symbol,
		variant: Symbol,
		payload: EnumPatternPayload,
	},
	Error,
}

#[derive(Debug, Clone)]
pub struct FieldPattern {
	pub name: Symbol,
	pub pattern: Option<PatternId>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum EnumPatternPayload {
	Unit,
	Tuple(Vec<PatternId>),
	Struct(Vec<FieldPattern>),
}
