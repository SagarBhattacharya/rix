#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeFn {
	Print,
	StrNew,
	Add,
	StructNew,
	FieldGet,
	FieldSet,
}

impl RuntimeFn {
	pub const BUILTINS: &[Self] = &[Self::Print];

	pub fn from_builtin_name(name: &str) -> Option<Self> {
		match name {
			"print" => Some(Self::Print),
			_ => None,
		}
	}

	pub const fn symbol(self) -> &'static str {
		match self {
			Self::Print => "rix_print",
			Self::StrNew => "rix_str_new",
			Self::Add => "rix_add",
			Self::StructNew => "rix_struct_new",
			Self::FieldGet => "rix_field_get",
			Self::FieldSet => "rix_field_set",
		}
	}

	pub const fn arity(self) -> usize {
		match self {
			Self::Print => 1,
			Self::StrNew => 2,
			Self::Add => 2,
			Self::StructNew => 2,
			Self::FieldGet => 3, // (obj: Tagged, name_ptr: *const u8, name_len: i64)
			Self::FieldSet => 4, // (obj: Tagged, name_ptr: *const u8, name_len: i64, val: Tagged)
		}
	}
}