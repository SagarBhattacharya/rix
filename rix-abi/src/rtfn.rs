#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeFn {
	Print,
	StrNew,
	Add
}

impl RuntimeFn {
	pub const BUILTINS: &[Self] = &[
		Self::Print,
		Self::StrNew,
		Self::Add,
	];

	/// Maps a built-in identifier in `.rix` source to a runtime intrinsic.
	/// Internal helpers (like `rix_alloc`) return `None` here so user code can't call them directly.
	pub fn from_builtin_name(name: &str) -> Option<Self> {
		match name {
			"print" => Some(Self::Print),
			_ => None,
		}
	}

	/// Exact `#[unsafe(no_mangle)]` symbol exported by `rix-rt`.
	pub const fn symbol(self) -> &'static str {
		match self {
			Self::Print => "rix_print",
			Self::StrNew => "rix_str_new",
			Self::Add => "rix_add",
		}
	}

	/// Number of 64-bit `Tagged` arguments expected by the C-ABI function.
	pub const fn arity(self) -> usize {
		match self {
			Self::Print => 1,
			Self::StrNew => 2,
			Self::Add => 2,
		}
	}
}