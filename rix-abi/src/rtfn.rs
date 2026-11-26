#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeFn {
	Print,
	Panic,
	StrNew,
	Add,
	StructNew,
	FieldGet,
	FieldSet,
	EnumNew,
	EnumSlotGet,
	EnumSlotSet,
	EnumTag,
	Trap,
}

impl RuntimeFn {
	pub const BUILTINS: &[Self] = &[Self::Print, Self::Panic];

	pub fn from_builtin_name(name: &str) -> Option<Self> {
		match name {
			"print" => Some(Self::Print),
			"panic" => Some(Self::Panic),
			_ => None,
		}
	}

	pub const fn symbol(self) -> &'static str {
		match self {
			Self::Print => "rix_print",
			Self::Panic => "rix_panic",
			Self::StrNew => "rix_str_new",
			Self::Add => "rix_add",
			Self::StructNew => "rix_struct_new",
			Self::FieldGet => "rix_field_get",
			Self::FieldSet => "rix_field_set",
			Self::EnumNew => "rix_enum_new",
			Self::EnumSlotGet => "rix_enum_slot_get",
			Self::EnumSlotSet => "rix_enum_slot_set",
			Self::EnumTag => "rix_enum_tag",
			Self::Trap => "rix_trap",
		}
	}

	pub const fn arity(self) -> usize {
		match self {
			Self::Print => 1,
			Self::Panic => 1,
			Self::StrNew => 2,
			Self::Add => 2,
			Self::StructNew => 2,
			Self::FieldGet => 3,    // (obj: Tagged, name_ptr: *const u8, name_len: i64)
			Self::FieldSet => 4,    // (obj: Tagged, name_ptr: *const u8, name_len: i64, val: Tagged)
			Self::EnumNew => 3,     // (enum_id: i64, variant_idx: i64, slot_count: i64)
			Self::EnumSlotGet => 2, // (val: Tagged, slot_idx: i64)
			Self::EnumSlotSet => 3, // (val: Tagged, slot_idx: i64, item: Tagged)
			Self::EnumTag => 2,     // (val: Tagged, expected_enum_id: i64) -> Tagged int
			Self::Trap => 0,
		}
	}
}