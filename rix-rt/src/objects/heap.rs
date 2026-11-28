use crate::utils::panic::abort_with_fmt;
use rix_abi::{HeapHeader, HeapKind, Tagged};

/// Validates that `val` is a non-null heap pointer of kind `expected` and casts it to `&'static mut T`.
///
/// # Safety
/// `T` must be `#[repr(C)]` starting with a [`HeapHeader`] matching `expected`.
pub unsafe fn expect_heap_obj<T>(
	val: Tagged,
	expected: HeapKind,
	type_name: &str,
) -> &'static mut T {
	if !val.is_ptr() {
		abort_with_fmt(format_args!(
			"type error: expected {type_name}, found 0x{:x}",
			val.0
		));
	}

	let header = unsafe { *val.as_ptr::<HeapHeader>() };
	if header.kind() != Some(expected) {
		abort_with_fmt(format_args!(
			"type error: expected {type_name}, found heap kind {}",
			header.kind_raw()
		));
	}

	unsafe { &mut *(val.as_ptr::<T>().cast_mut()) }
}

/// Reads the inline [`Tagged`] payload slot at `index` immediately following [`HeapHeader`].
///
/// # Safety
/// `obj` must point to a valid heap object allocated with at least `index + 1` inline slots.
#[inline]
pub unsafe fn read_inline_slot<T>(obj: &T, index: usize) -> Tagged {
	let base = (obj as *const T).cast::<u8>();
	unsafe { *base.add(HeapHeader::slot_offset(index)).cast::<Tagged>() }
}

/// Writes `val` into the inline [`Tagged`] payload slot at `index` immediately following [`HeapHeader`].
///
/// # Safety
/// `obj` must point to a valid heap object allocated with at least `index + 1` inline slots.
#[inline]
pub unsafe fn write_inline_slot<T>(obj: &T, index: usize, val: Tagged) {
	let base = (obj as *const T).cast::<u8>();
	unsafe {
		base
			.add(HeapHeader::slot_offset(index))
			.cast::<Tagged>()
			.cast_mut()
			.write(val);
	}
}
