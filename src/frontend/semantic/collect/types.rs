use crate::FxIndexSet;
use crate::diagnostics::SemaError;
use crate::frontend::ast::{AstRepo, Span, Symbol, TypeAnn, TypeAnnKind};

/// Dense, `Copy` handle to an interned type stored inside a [`TypePool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeId(pub u32);

pub const OPTION_ENUM_ID: u16 = 0;
pub const RESULT_ENUM_ID: u16 = 1;

impl TypeId {
	pub const UNKNOWN: Self = Self(0);
	pub const INT: Self = Self(1);
	pub const FLOAT: Self = Self(2);
	pub const BOOL: Self = Self(3);
	pub const STR: Self = Self(4);
	pub const UNIT: Self = Self(5);
	pub const NEVER: Self = Self(6);
}

/// Structural representation of a canonical Rix type inside [`TypePool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind {
	Unknown,
	Int,
	Float,
	Bool,
	Str,
	Unit,
	Never,
	List(TypeId),
	Option(TypeId),
	Result { ok: TypeId, err: TypeId },
	Struct(u32),
	Enum(u16),
	Interface(u32),
}

/// Compilation-local type arena deduplicating structural types into `Copy` [`TypeId`] handles.
#[derive(Debug, Clone)]
pub struct TypePool {
	types: FxIndexSet<TypeKind>,
	struct_names: Vec<Option<Symbol>>,
	enum_names: Vec<Option<Symbol>>,
	interface_names: Vec<Option<Symbol>>,
}

impl TypePool {
	/// Creates a new pool pre-populated with the fixed primitive [`TypeId`] constants.
	pub fn new() -> Self {
		let mut types = FxIndexSet::default();
		let primitives = [
			(TypeId::UNKNOWN, TypeKind::Unknown),
			(TypeId::INT, TypeKind::Int),
			(TypeId::FLOAT, TypeKind::Float),
			(TypeId::BOOL, TypeKind::Bool),
			(TypeId::STR, TypeKind::Str),
			(TypeId::UNIT, TypeKind::Unit),
			(TypeId::NEVER, TypeKind::Never),
		];
		for (expected_id, kind) in primitives {
			let (idx, _) = types.insert_full(kind);
			debug_assert_eq!(idx as u32, expected_id.0);
		}

		Self {
			types,
			struct_names: Vec::new(),
			enum_names: Vec::new(),
			interface_names: Vec::new(),
		}
	}

	/// Interns a [`TypeKind`] and returns its canonical [`TypeId`].
	#[inline]
	pub fn intern(&mut self, kind: TypeKind) -> TypeId {
		let (idx, _) = self.types.insert_full(kind);
		TypeId(u32::try_from(idx).expect("TypePool exceeded u32::MAX types"))
	}

	/// Interns `List[elem]` and returns its canonical [`TypeId`].
	#[inline]
	pub fn intern_list(&mut self, elem: TypeId) -> TypeId {
		self.intern(TypeKind::List(elem))
	}

	/// Interns `T?` (`Option[T]`) and returns its canonical [`TypeId`].
	#[inline]
	pub fn intern_option(&mut self, inner: TypeId) -> TypeId {
		self.intern(TypeKind::Option(inner))
	}

	/// Interns `T throws E` (`Result[T, E]`) and returns its canonical [`TypeId`].
	#[inline]
	pub fn intern_result(&mut self, ok: TypeId, err: TypeId) -> TypeId {
		self.intern(TypeKind::Result { ok, err })
	}

	/// Interns nominal struct `type_id` and records its interned [`Symbol`] for diagnostics.
	pub fn intern_struct(&mut self, type_id: u32, name: Symbol) -> TypeId {
		let idx = type_id as usize;
		if idx >= self.struct_names.len() {
			self.struct_names.resize(idx + 1, None);
		}
		self.struct_names[idx] = Some(name);
		self.intern(TypeKind::Struct(type_id))
	}

	/// Interns nominal enum `enum_id` and records its interned [`Symbol`] for diagnostics.
	pub fn intern_enum(&mut self, enum_id: u16, name: Symbol) -> TypeId {
		let idx = enum_id as usize;
		if idx >= self.enum_names.len() {
			self.enum_names.resize(idx + 1, None);
		}
		self.enum_names[idx] = Some(name);
		self.intern(TypeKind::Enum(enum_id))
	}

	/// Interns nominal interface `interface_id` and records its interned [`Symbol`] for diagnostics.
	pub fn intern_interface(&mut self, interface_id: u32, name: Symbol) -> TypeId {
		let idx = interface_id as usize;
		if idx >= self.interface_names.len() {
			self.interface_names.resize(idx + 1, None);
		}
		self.interface_names[idx] = Some(name);
		self.intern(TypeKind::Interface(interface_id))
	}

	/// Returns the structural [`TypeKind`] backing `id`.
	#[inline]
	pub fn kind(&self, id: TypeId) -> TypeKind {
		*self.types.get_index(id.0 as usize).expect("invalid TypeId")
	}

	/// Checks structural equality/variance (interface conformance is checked via `SymbolEnv`).
	pub fn is_assignable(&self, expected: TypeId, actual: TypeId) -> bool {
		if expected == actual
			|| expected == TypeId::UNKNOWN
			|| actual == TypeId::UNKNOWN
			|| actual == TypeId::NEVER
		{
			return true;
		}

		match (self.kind(expected), self.kind(actual)) {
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

	/// Formats `id` as a readable Rix type signature (e.g., `List[Int]`) for diagnostics.
	pub fn display(&self, id: TypeId, ast: &AstRepo) -> String {
		match self.kind(id) {
			TypeKind::Unknown => "Unknown".to_string(),
			TypeKind::Int => "Int".to_string(),
			TypeKind::Float => "Float".to_string(),
			TypeKind::Bool => "Bool".to_string(),
			TypeKind::Str => "Str".to_string(),
			TypeKind::Unit => "Unit".to_string(),
			TypeKind::Never => "Never".to_string(),
			TypeKind::List(inner) => format!("List[{}]", self.display(inner, ast)),
			TypeKind::Option(inner) => format!("{}?", self.display(inner, ast)),
			TypeKind::Result { ok, err } => {
				format!(
					"{} throws {}",
					self.display(ok, ast),
					self.display(err, ast)
				)
			}
			TypeKind::Struct(idx) => self
				.struct_names
				.get(idx as usize)
				.and_then(|&sym| sym)
				.map(|sym| ast.resolve(sym).to_string())
				.unwrap_or_else(|| format!("Struct#{idx}")),
			TypeKind::Enum(idx) => self
				.enum_names
				.get(idx as usize)
				.and_then(|&sym| sym)
				.map(|sym| ast.resolve(sym).to_string())
				.unwrap_or_else(|| format!("Enum#{idx}")),
			TypeKind::Interface(idx) => self
				.interface_names
				.get(idx as usize)
				.and_then(|&sym| sym)
				.map(|sym| ast.resolve(sym).to_string())
				.unwrap_or_else(|| format!("Interface#{idx}")),
		}
	}
}

impl Default for TypePool {
	fn default() -> Self {
		Self::new()
	}
}

/// Nominal type category returned during type-annotation resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NominalKind {
	Struct(u32),
	Enum(u16),
	Interface(u32),
}

/// Resolves a syntactic [`TypeAnn`] into an interned [`TypeId`], validating type-argument arity.
pub(in crate::frontend::semantic) fn resolve_type_ann<F>(
	ast: &AstRepo,
	ann: &TypeAnn,
	lookup_nominal: &F,
	pool: &mut TypePool,
	errors: &mut Vec<SemaError>,
) -> TypeId
where
	F: Fn(Symbol) -> Option<NominalKind>,
{
	let (name, args) = match &ann.kind {
		TypeAnnKind::Named { name, args } => (*name, args.as_slice()),
		TypeAnnKind::Optional(inner) => {
			let inner_ty = resolve_type_ann(ast, inner, lookup_nominal, pool, errors);
			return pool.intern_option(inner_ty);
		}
	};

	match ast.resolve(name) {
		"Int" => {
			reject_type_args(ast, name, args, ann.span, errors);
			TypeId::INT
		}
		"Float" => {
			reject_type_args(ast, name, args, ann.span, errors);
			TypeId::FLOAT
		}
		"Bool" => {
			reject_type_args(ast, name, args, ann.span, errors);
			TypeId::BOOL
		}
		"Str" => {
			reject_type_args(ast, name, args, ann.span, errors);
			TypeId::STR
		}
		"Unit" => {
			reject_type_args(ast, name, args, ann.span, errors);
			TypeId::UNIT
		}
		"List" => {
			if args.len() != 1 {
				errors.push(SemaError::ListTypeArgArity {
					found: args.len(),
					span: ann.span,
				});
				return pool.intern_list(TypeId::UNKNOWN);
			}
			let inner = resolve_type_ann(ast, &args[0], lookup_nominal, pool, errors);
			pool.intern_list(inner)
		}
		other => match lookup_nominal(name) {
			Some(NominalKind::Struct(id)) => {
				reject_type_args(ast, name, args, ann.span, errors);
				pool.intern_struct(id, name)
			}
			Some(NominalKind::Enum(id)) => {
				reject_type_args(ast, name, args, ann.span, errors);
				pool.intern_enum(id, name)
			}
			Some(NominalKind::Interface(id)) => {
				reject_type_args(ast, name, args, ann.span, errors);
				pool.intern_interface(id, name)
			}
			None => {
				errors.push(SemaError::UnknownType {
					name: other.to_string(),
					span: ann.span,
				});
				TypeId::UNKNOWN
			}
		},
	}
}

fn reject_type_args(
	ast: &AstRepo,
	name: Symbol,
	args: &[TypeAnn],
	span: Span,
	errors: &mut Vec<SemaError>,
) {
	if !args.is_empty() {
		errors.push(SemaError::UnexpectedTypeArgs {
			name: ast.resolve(name).to_string(),
			span,
		});
	}
}
