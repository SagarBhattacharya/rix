use core::alloc::Layout;
use core::{slice, str};
use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::objects::heap::{expect_heap_obj, read_inline_slot, write_inline_slot};
use crate::utils::gc;
use crate::utils::panic::{abort_with_fmt, abort_with_msg};

/// Static descriptor emitted in `.rodata` by QBE codegen for each `struct` in the module.
#[repr(C)]
pub struct StructDesc {
	pub field_count: u64,
	/// Pointer to an array of `field_count` `(ptr: *const u8, len: u64)` pairs.
	pub fields: *const FieldDesc,
}

#[repr(C)]
pub struct FieldDesc {
	pub ptr: *const u8,
	pub len: u64,
}

/// Heap layout for nominal struct instances:
/// `[ HeapHeader | field_0: Tagged | ... | field_N: Tagged ]`
#[repr(C)]
pub struct RixStruct {
	pub header: HeapHeader,
}

impl RixStruct {
	/// Reads the [`Tagged`] value stored at field slot `index`.
	///
	/// # Safety
	/// `index` must be less than `self.header.aux()`.
	#[inline]
	pub unsafe fn get_field(&self, index: usize) -> Tagged {
		debug_assert!(index < self.header.aux() as usize);
		unsafe { read_inline_slot(self, index) }
	}

	/// Writes `val` into field slot `index`.
	///
	/// # Safety
	/// `index` must be less than `self.header.aux()`.
	#[inline]
	pub unsafe fn set_field(&self, index: usize, val: Tagged) {
		debug_assert!(index < self.header.aux() as usize);
		unsafe { write_inline_slot(self, index, val) };
	}
}

/// Allocates a new GC-traced struct instance initialized with [`Tagged::UNIT`] fields.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_struct_new(type_id: i64, field_count: i64) -> Tagged {
	let Ok(type_id) = u32::try_from(type_id) else {
		abort_with_msg("invalid struct type_id");
	};
	let Ok(count) = usize::try_from(field_count) else {
		abort_with_msg("negative struct field_count");
	};
	let Ok(count_u32) = u32::try_from(count) else {
		abort_with_msg("struct field_count exceeds u32::MAX");
	};

	let alloc_size = HeapHeader::slot_offset(count);
	let Ok(layout) = Layout::from_size_align(alloc_size, 8) else {
		abort_with_msg("invalid RixStruct layout");
	};

	let raw = gc::alloc_traced(layout);
	unsafe {
		raw
			.cast::<HeapHeader>()
			.write(HeapHeader::new(HeapKind::Struct, type_id, count_u32));

		let inst = &*raw.cast::<RixStruct>();
		for i in 0..count {
			inst.set_field(i, Tagged::UNIT);
		}
	}

	Tagged::from_ptr(raw)
}

unsafe fn resolve_field_slot(
	obj: Tagged,
	name_ptr: *const u8,
	name_len: i64,
) -> (&'static RixStruct, usize) {
	unsafe extern "C" {
		static rix_struct_table: *const StructDesc;
		static rix_struct_count: u64;
	}

	let inst = unsafe { expect_heap_obj::<RixStruct>(obj, HeapKind::Struct, "struct instance") };

	let Ok(len) = usize::try_from(name_len) else {
		abort_with_msg("negative struct field name length");
	};
	let target_bytes = if len == 0 {
		&[][..]
	} else {
		if name_ptr.is_null() {
			abort_with_msg("null struct field name pointer");
		}
		unsafe { slice::from_raw_parts(name_ptr, len) }
	};

	let type_id = inst.header.variant() as u64;
	let table_len = unsafe { rix_struct_count };
	if type_id >= table_len {
		abort_with_fmt(format_args!("corrupt struct type_id {type_id}"));
	}

	let desc = unsafe { &*rix_struct_table.add(type_id as usize) };
	let fields = unsafe { slice::from_raw_parts(desc.fields, desc.field_count as usize) };

	for (idx, field) in fields.iter().enumerate() {
		let f_bytes = unsafe { slice::from_raw_parts(field.ptr, field.len as usize) };
		if f_bytes == target_bytes {
			return (inst, idx);
		}
	}

	let target_name = unsafe { str::from_utf8_unchecked(target_bytes) };
	abort_with_fmt(format_args!(
		"struct (type_id={type_id}) has no field `{target_name}`"
	));
}

/// Looks up field `(name_ptr, name_len)` on `obj` and returns its [`Tagged`] value.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_field_get(obj: Tagged, name_ptr: *const u8, name_len: i64) -> Tagged {
	let (inst, slot) = unsafe { resolve_field_slot(obj, name_ptr, name_len) };
	unsafe { inst.get_field(slot) }
}

/// Looks up field `(name_ptr, name_len)` on `obj`, writes `val`, and returns `val`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_field_set(
	obj: Tagged,
	name_ptr: *const u8,
	name_len: i64,
	val: Tagged,
) -> Tagged {
	let (inst, slot) = unsafe { resolve_field_slot(obj, name_ptr, name_len) };
	unsafe { inst.set_field(slot, val) };
	val
}

#[cfg(test)]
mod tests {
	use super::*;

	unsafe impl Sync for FieldDesc {}
	unsafe impl Sync for StructDesc {}

	#[repr(transparent)]
	struct SyncTablePtr(*const StructDesc);
	unsafe impl Sync for SyncTablePtr {}

	static TEST_FIELDS: [FieldDesc; 2] = [
		FieldDesc {
			ptr: b"x".as_ptr(),
			len: 1,
		},
		FieldDesc {
			ptr: b"y".as_ptr(),
			len: 1,
		},
	];

	static TEST_TABLE: [StructDesc; 1] = [StructDesc {
		field_count: 2,
		fields: TEST_FIELDS.as_ptr(),
	}];

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_struct_table: SyncTablePtr = SyncTablePtr(TEST_TABLE.as_ptr());

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_struct_count: u64 = 1;

	#[test]
	fn struct_new_field_set_and_get() {
		gc::init();

		let pt = __rix_rt_struct_new(0, 2);
		assert!(__rix_rt_field_get(pt, b"x".as_ptr(), 1).is_unit());

		__rix_rt_field_set(pt, b"x".as_ptr(), 1, Tagged::tag_int(15));
		__rix_rt_field_set(pt, b"y".as_ptr(), 1, Tagged::tag_int(30));

		assert_eq!(__rix_rt_field_get(pt, b"x".as_ptr(), 1).untag_int(), 15);
		assert_eq!(__rix_rt_field_get(pt, b"y".as_ptr(), 1).untag_int(), 30);
	}
}
