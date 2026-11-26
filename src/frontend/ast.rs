#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
	pub start: u32,
	pub end: u32,
}

impl Span {
	#[inline]
	pub const fn new(start: u32, end: u32) -> Self {
		Self { start, end }
	}

	#[inline]
	pub const fn merge(self, other: Self) -> Self {
		Self {
			start: self.start,
			end: other.end,
		}
	}
}

#[derive(Debug, Clone)]
pub struct Program {
	pub items: Vec<Item>,
}

// --- Optional Gradual-Typing Annotations ---

#[derive(Debug, Clone)]
pub struct TypeAnn {
	pub name: String,
	pub args: Vec<TypeAnn>,
	pub span: Span,
}

// --- Top-Level Items ---

#[derive(Debug, Clone)]
pub struct Item {
	pub kind: ItemKind,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ItemKind {
	Fn(FnDecl),
	Struct(StructDecl),
	Enum(EnumDecl),
	Trait(TraitDecl),
	Impl(ImplBlock),
	Error,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
	pub name: String,
	pub params: Vec<Param>,
	pub ret_type: Option<TypeAnn>,
	pub body: Block,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Param {
	SelfParam { span: Span },
	Named {
		name: String,
		type_ann: Option<TypeAnn>,
		span: Span,
	},
}

#[derive(Debug, Clone)]
pub struct StructDecl {
	pub name: String,
	pub fields: Vec<FieldDef>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDef {
	pub name: String,
	pub type_ann: TypeAnn,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
	pub name: String,
	pub variants: Vec<VariantDef>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct VariantDef {
	pub name: String,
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
pub struct TraitDecl {
	pub name: String,
	pub methods: Vec<FnSig>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnSig {
	pub name: String,
	pub params: Vec<Param>,
	pub ret_type: Option<TypeAnn>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImplBlock {
	pub trait_name: String,
	pub target_type: String,
	pub methods: Vec<FnDecl>,
	pub span: Span,
}

// --- Blocks & Statements ---

#[derive(Debug, Clone)]
pub struct Block {
	pub stmts: Vec<Stmt>,
	pub tail_expr: Option<Box<Expr>>,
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
		name: String,
		type_ann: Option<TypeAnn>,
		init: Expr,
	},
	Assign {
		target: Expr,
		op: AssignOp,
		value: Expr,
	},
	While {
		cond: Expr,
		body: Block,
	},
	For {
		binding: String,
		iter: Expr,
		body: Block,
	},
	Return(Option<Expr>),
	Break,
	Continue,
	Expr(Expr),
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
	Ident(String),
	List(Vec<Expr>),

	Unary {
		op: UnaryOp,
		expr: Box<Expr>,
	},
	Binary {
		lhs: Box<Expr>,
		op: BinaryOp,
		rhs: Box<Expr>,
	},
	Try(Box<Expr>),

	Call {
		callee: Box<Expr>,
		args: Vec<Expr>,
	},
	MethodCall {
		receiver: Box<Expr>,
		method: String,
		args: Vec<Expr>,
	},
	FieldAccess {
		object: Box<Expr>,
		field: String,
	},
	Index {
		object: Box<Expr>,
		index: Box<Expr>,
	},

	StructInit {
		name: String,
		fields: Vec<FieldInit>,
	},
	EnumInit {
		enum_name: String,
		variant: String,
		payload: EnumInitPayload,
	},

	Block(Block),
	If {
		cond: Box<Expr>,
		then_branch: Block,
		else_branch: Option<Box<Expr>>,
	},
	Match {
		scrutinee: Box<Expr>,
		arms: Vec<MatchArm>,
	},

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
	pub name: String,
	pub value: Expr,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum EnumInitPayload {
	Unit,
	Tuple(Vec<Expr>),
	Struct(Vec<FieldInit>),
}

#[derive(Debug, Clone)]
pub struct MatchArm {
	pub pattern: Pattern,
	pub body: Expr,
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
	Ident(String),
	Struct {
		name: String,
		fields: Vec<FieldPattern>,
	},
	Enum {
		enum_name: String,
		variant: String,
		payload: EnumPatternPayload,
	},
	Error,
}

#[derive(Debug, Clone)]
pub struct FieldPattern {
	pub name: String,
	pub pattern: Option<Pattern>,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub enum EnumPatternPayload {
	Unit,
	Tuple(Vec<Pattern>),
	Struct(Vec<FieldPattern>),
}