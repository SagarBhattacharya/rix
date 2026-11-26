use core::alloc::Layout;
use core::{slice, str};
use rix_abi::{HeapHeader, HeapKind, Tagged};
use crate::gc;
use crate::panic::{abort_with_msg, abort_with_fmt};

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

#[repr(C)]
pub struct RixStruct {
	pub header: HeapHeader,
}

impl RixStruct {
	#[inline]
	unsafe fn slot_ptr(&self, index: usize) -> *mut Tagged {
		let base = (self as *const Self).cast::<u8>();
		unsafe {
			base
				.add(HeapHeader::slot_offset(index))
				.cast::<Tagged>()
				.cast_mut()
		}
	}

	#[inline]
	pub unsafe fn get_field(&self, index: usize) -> Tagged {
		debug_assert!(index < self.header.aux() as usize);
		unsafe { *self.slot_ptr(index) }
	}

	#[inline]
	pub unsafe fn set_field(&self, index: usize, val: Tagged) {
		debug_assert!(index < self.header.aux() as usize);
		unsafe { self.slot_ptr(index).write(val) };
	}
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_struct_new(type_id: i64, field_count: i64) -> Tagged {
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
		raw.cast::<HeapHeader>()
			.write(HeapHeader::new(HeapKind::Struct, type_id, count_u32));

		let inst = &*raw.cast::<RixStruct>();
		for i in 0..count {
			inst.set_field(i, Tagged::UNIT);
		}
	}

	Tagged::from_ptr(raw)
}

unsafe fn resolve_field_slot(obj: Tagged, name_ptr: *const u8, name_len: i64) -> (&'static RixStruct, usize) {
	unsafe extern "C" {
		static rix_struct_table: *const StructDesc;
		static rix_struct_count: u64;
	}

	if !obj.is_ptr() {
		abort_with_fmt(format_args!(
			"type error: expected struct instance, found 0x{:x}",
			obj.0
		));
	}

	let header = unsafe { *obj.as_ptr::<HeapHeader>() };
	if header.kind() != Some(HeapKind::Struct) {
		abort_with_fmt(format_args!(
			"type error: expected struct instance, found heap kind {}",
			header.kind_raw()
		));
	}

	let type_id = header.variant() as u64;
	let table_len = unsafe { rix_struct_count };
	if type_id >= table_len {
		abort_with_fmt(format_args!("corrupt struct type_id {type_id}"));
	}

	let target_bytes = unsafe { slice::from_raw_parts(name_ptr, name_len as usize) };
	let target_name = unsafe { str::from_utf8_unchecked(target_bytes) };

	let desc = unsafe { &*rix_struct_table.add(type_id as usize) };
	let fields = unsafe { slice::from_raw_parts(desc.fields, desc.field_count as usize) };

	for (idx, field) in fields.iter().enumerate() {
		let f_bytes = unsafe { slice::from_raw_parts(field.ptr, field.len as usize) };
		if f_bytes == target_bytes {
			let inst = unsafe { &*obj.as_ptr::<RixStruct>() };
			return (inst, idx);
		}
	}

	abort_with_fmt(format_args!(
		"struct (type_id={type_id}) has no field `{target_name}`"
	));
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_field_get(obj: Tagged, name_ptr: *const u8, name_len: i64) -> Tagged {
	let (inst, slot) = unsafe { resolve_field_slot(obj, name_ptr, name_len) };
	unsafe { inst.get_field(slot) }
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_field_set(
	obj: Tagged,
	name_ptr: *const u8,
	name_len: i64,
	val: Tagged,
) -> Tagged {
	let (inst, slot) = unsafe { resolve_field_slot(obj, name_ptr, name_len) };
	unsafe { inst.set_field(slot, val) };
	val
}