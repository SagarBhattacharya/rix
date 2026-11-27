/// Global built-in functions directly callable by Rix user code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinFn {
	Print,
	Panic,
}

impl BuiltinFn {
	/// Exhaustive list of all global built-ins for semantic registration and ABI verification.
	pub const ALL: &[Self] = &[Self::Print, Self::Panic];

	/// Resolves a Rix source identifier to a [`BuiltinFn`], if one exists.
	pub fn from_name(name: &str) -> Option<Self> {
		match name {
			"print" => Some(Self::Print),
			"panic" => Some(Self::Panic),
			_ => None,
		}
	}

	/// Returns the exported C-ABI linker symbol (`rix_bi_*`).
	pub const fn symbol(self) -> &'static str {
		match self {
			Self::Print => "rix_bi_print",
			Self::Panic => "rix_bi_panic",
		}
	}

	/// Returns the exact parameter count expected by the runtime C-ABI function.
	pub const fn arity(self) -> usize {
		match self {
			Self::Print => 1,
			Self::Panic => 1,
		}
	}
}

/// Built-in methods bound to intrinsic types (such as `List`) resolved via method syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntrinsicMethod {
	ListLen,
	ListPush,
	ListPop,
}

impl IntrinsicMethod {
	/// Exhaustive list of all intrinsic methods for ABI signature verification.
	pub const ALL: &[Self] = &[Self::ListLen, Self::ListPush, Self::ListPop];

	/// Returns the exported C-ABI linker symbol (`rix_m_*`).
	pub const fn symbol(self) -> &'static str {
		match self {
			Self::ListLen => "rix_m_list_len",
			Self::ListPush => "rix_m_list_push",
			Self::ListPop => "rix_m_list_pop",
		}
	}

	/// Returns the exact parameter count (including the `self` receiver).
	pub const fn arity(self) -> usize {
		match self {
			Self::ListLen => 1,  // (list: Tagged) -> Tagged int
			Self::ListPush => 2, // (list: Tagged, val: Tagged) -> Tagged unit
			Self::ListPop => 1,  // (list: Tagged) -> Tagged item
		}
	}
}

/// Compiler-internal runtime hooks emitted exclusively by IR lowering (`__rix_rt_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InternalFn {
	StrNew,
	Add,
	StructNew,
	FieldGet,
	FieldSet,
	EnumNew,
	EnumSlotGet,
	EnumSlotSet,
	EnumTag,
	ListNew,
	ListGet,
	ListSet,
	ItableLookup,
	DuckLookup,
	Trap,
}

impl InternalFn {
	/// Exhaustive list of all internal runtime hooks for ABI signature verification.
	pub const ALL: &[Self] = &[
		Self::StrNew,
		Self::Add,
		Self::StructNew,
		Self::FieldGet,
		Self::FieldSet,
		Self::EnumNew,
		Self::EnumSlotGet,
		Self::EnumSlotSet,
		Self::EnumTag,
		Self::ListNew,
		Self::ListGet,
		Self::ListSet,
		Self::ItableLookup,
		Self::Trap,
		Self::DuckLookup,
	];

	/// Returns the mangled C-ABI linker symbol (`__rix_rt_*`).
	pub const fn symbol(self) -> &'static str {
		match self {
			Self::StrNew => "__rix_rt_str_new",
			Self::Add => "__rix_rt_add",
			Self::StructNew => "__rix_rt_struct_new",
			Self::FieldGet => "__rix_rt_field_get",
			Self::FieldSet => "__rix_rt_field_set",
			Self::EnumNew => "__rix_rt_enum_new",
			Self::EnumSlotGet => "__rix_rt_enum_slot_get",
			Self::EnumSlotSet => "__rix_rt_enum_slot_set",
			Self::EnumTag => "__rix_rt_enum_tag",
			Self::ListNew => "__rix_rt_list_new",
			Self::ListGet => "__rix_rt_list_get",
			Self::ListSet => "__rix_rt_list_set",
			Self::ItableLookup => "__rix_rt_itable_lookup",
			Self::Trap => "__rix_rt_trap",
			Self::DuckLookup => "__rix_rt_duck_lookup",
		}
	}

	/// Returns the exact parameter count expected by the runtime C-ABI function.
	pub const fn arity(self) -> usize {
		match self {
			Self::StrNew => 2,       // (ptr: *const u8, len: i64) -> Tagged str
			Self::Add => 2,          // (lhs: Tagged, rhs: Tagged) -> Tagged
			Self::StructNew => 2,    // (type_id: i64, field_count: i64) -> Tagged struct
			Self::FieldGet => 3,     // (obj: Tagged, name_ptr: *const u8, name_len: i64) -> Tagged
			Self::FieldSet => 4,     // (obj: Tagged, name_ptr: *const u8, name_len: i64, val: Tagged) -> Tagged
			Self::EnumNew => 3,      // (enum_id: i64, variant_idx: i64, slot_count: i64) -> Tagged enum
			Self::EnumSlotGet => 2,  // (val: Tagged, slot_idx: i64) -> Tagged
			Self::EnumSlotSet => 3,  // (val: Tagged, slot_idx: i64, item: Tagged) -> Tagged
			Self::EnumTag => 2,      // (val: Tagged, expected_enum_id: i64) -> Tagged int
			Self::ListNew => 1,      // (initial_cap: i64) -> Tagged list
			Self::ListGet => 2,      // (list: Tagged, idx: Tagged int) -> Tagged item
			Self::ListSet => 3,      // (list: Tagged, idx: Tagged int, val: Tagged) -> Tagged val
			Self::ItableLookup => 3, // (receiver: Tagged, interface_id: i64, slot_idx: i64) -> fn_ptr (usize)
			Self::Trap => 0,         // () -> !
			Self::DuckLookup => 3,   // (receiver: Tagged, name_ptr: *const u8, name_len: i64) -> fn_ptr (usize)
		}
	}
}

/// Unified runtime symbol passed through SSA IR and QBE codegen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeSymbol {
	Builtin(BuiltinFn),
	Method(IntrinsicMethod),
	Internal(InternalFn),
}

impl RuntimeSymbol {
	/// Returns the exported C-ABI linker symbol name.
	pub const fn symbol(self) -> &'static str {
		match self {
			Self::Builtin(f) => f.symbol(),
			Self::Method(m) => m.symbol(),
			Self::Internal(i) => i.symbol(),
		}
	}

	/// Returns the expected parameter count for codegen call verification.
	pub const fn arity(self) -> usize {
		match self {
			Self::Builtin(f) => f.arity(),
			Self::Method(m) => m.arity(),
			Self::Internal(i) => i.arity(),
		}
	}
}

impl From<BuiltinFn> for RuntimeSymbol {
	fn from(f: BuiltinFn) -> Self {
		Self::Builtin(f)
	}
}

impl From<IntrinsicMethod> for RuntimeSymbol {
	fn from(m: IntrinsicMethod) -> Self {
		Self::Method(m)
	}
}

impl From<InternalFn> for RuntimeSymbol {
	fn from(i: InternalFn) -> Self {
		Self::Internal(i)
	}
}