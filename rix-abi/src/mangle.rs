use core::fmt::{self, Display, Formatter};

/// Single source of truth for all linker-visible symbol names in Rix.
pub struct Mangler;

impl Mangler {
	/// Global struct descriptor array symbol.
	pub const STRUCT_DESCS: &'static str = "rix_struct_descs";
	/// Exported pointer to `rix_struct_descs`.
	pub const STRUCT_TABLE: &'static str = "rix_struct_table";
	/// Exported count of registered structs.
	pub const STRUCT_COUNT: &'static str = "rix_struct_count";

	/// Global itable descriptor array symbol.
	pub const ITABLE_DESCS: &'static str = "rix_itable_descs";
	/// Exported pointer to `rix_itable_descs`.
	pub const ITABLE_TABLE: &'static str = "rix_itable_table";
	/// Exported count of registered itables.
	pub const ITABLE_COUNT: &'static str = "rix_itable_count";

	/// Mangled symbol for a free function (`rix_main`, `rix_fn_foo`).
	#[inline]
	pub const fn free_fn(name: &str) -> FreeFnSym<'_> {
		FreeFnSym(name)
	}

	/// Unprefixed IR identifier for an interface method (`Circle__Shape__area`).
	#[inline]
	pub const fn impl_method_id<'a>(
		target_type: &'a str,
		interface_name: &'a str,
		method: &'a str,
	) -> ImplMethodId<'a> {
		ImplMethodId {
			target_type,
			interface_name,
			method,
		}
	}

	/// Mangled linker symbol for a method implemented on `target_type` for `interface_name`.
	#[inline]
	pub const fn impl_method<'a>(
		target_type: &'a str,
		interface_name: &'a str,
		method: &'a str,
	) -> ImplMethodSym<'a> {
		ImplMethodSym {
			target_type,
			interface_name,
			method,
		}
	}

	/// Mangled symbol for the static vtable / itable of `(target_type, interface_name)`.
	#[inline]
	pub const fn itable<'a>(target_type: &'a str, interface_name: &'a str) -> ItableSym<'a> {
		ItableSym {
			prefix: "rix_vt_",
			target_type,
			interface_name,
		}
	}

	/// Mangled symbol for the method pointer array backing an itable.
	#[inline]
	pub const fn itable_methods<'a>(
		target_type: &'a str,
		interface_name: &'a str,
	) -> ItableSym<'a> {
		ItableSym {
			prefix: "rix_vtm_",
			target_type,
			interface_name,
		}
	}

	/// Mangled symbol for interned string literal `idx`.
	#[inline]
	pub const fn string_lit(idx: usize) -> StringLitSym {
		StringLitSym(idx)
	}

	/// Mangled symbol for struct `type_id` field `field_idx` name bytes.
	#[inline]
	pub const fn struct_field_name(type_id: usize, field_idx: usize) -> StructFieldNameSym {
		StructFieldNameSym { type_id, field_idx }
	}

	/// Mangled symbol for struct `type_id` field descriptor table.
	#[inline]
	pub const fn struct_fields_table(type_id: usize) -> StructFieldsTableSym {
		StructFieldsTableSym(type_id)
	}
}

pub struct FreeFnSym<'a>(&'a str);

impl Display for FreeFnSym<'_> {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		if self.0 == "main" {
			f.write_str("rix_main")
		} else {
			write!(f, "rix_fn_{}", self.0)
		}
	}
}

pub struct ImplMethodId<'a> {
	target_type: &'a str,
	interface_name: &'a str,
	method: &'a str,
}

impl Display for ImplMethodId<'_> {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(
			f,
			"{}__{}__{}",
			self.target_type, self.interface_name, self.method
		)
	}
}

pub struct ImplMethodSym<'a> {
	target_type: &'a str,
	interface_name: &'a str,
	method: &'a str,
}

impl Display for ImplMethodSym<'_> {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(
			f,
			"rix_fn_{}__{}__{}",
			self.target_type, self.interface_name, self.method
		)
	}
}

pub struct ItableSym<'a> {
	prefix: &'static str,
	target_type: &'a str,
	interface_name: &'a str,
}

impl Display for ItableSym<'_> {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(
			f,
			"{}{}__{}",
			self.prefix, self.target_type, self.interface_name
		)
	}
}

pub struct StringLitSym(usize);

impl Display for StringLitSym {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "rix_str_{}", self.0)
	}
}

pub struct StructFieldNameSym {
	type_id: usize,
	field_idx: usize,
}

impl Display for StructFieldNameSym {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "rix_sfield_{}_{}", self.type_id, self.field_idx)
	}
}

pub struct StructFieldsTableSym(usize);

impl Display for StructFieldsTableSym {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "rix_sfields_{}", self.0)
	}
}