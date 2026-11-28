use core::alloc::Layout;
use core::{ptr, slice, str};
use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::utils::gc;
use crate::utils::panic::{abort_with_fmt, abort_with_msg};

/// Heap layout for strings:
/// `[ HeapHeader (8 bytes) | UTF-8 bytes (`header.aux()` len) | '\0' ]`
#[repr(C)]
pub struct RixStr {
	pub header: HeapHeader,
}

impl RixStr {
	/// Borrows the underlying UTF-8 string slice following the header.
	///
	/// # Safety
	/// `self` must point to a valid `RixStr` whose `header.aux()` matches the
	/// initialized UTF-8 byte count immediately following the header.
	#[inline]
	pub unsafe fn as_str(&self) -> &str {
		let len = self.header.aux() as usize;
		let data_ptr = unsafe { (self as *const Self).add(1).cast::<u8>() };
		let bytes = unsafe { slice::from_raw_parts(data_ptr, len) };
		unsafe { str::from_utf8_unchecked(bytes) }
	}
}

/// Allocates a new `RixStr` on the atomic GC heap by concatenating `a` and `b`.
pub fn alloc_str_concat(a: &str, b: &str) -> Tagged {
	let total_len = a.len() + b.len();
	let Ok(byte_len) = u32::try_from(total_len) else {
		abort_with_msg("string length exceeds u32::MAX");
	};

	let alloc_size = size_of::<HeapHeader>() + total_len + 1;
	let Ok(layout) = Layout::from_size_align(alloc_size, 8) else {
		abort_with_msg("invalid RixStr layout");
	};

	let raw = gc::alloc_atomic(layout);
	unsafe {
		raw
			.cast::<HeapHeader>()
			.write(HeapHeader::new(HeapKind::Str, 0, byte_len));

		let dst = raw.add(size_of::<HeapHeader>());
		if !a.is_empty() {
			ptr::copy_nonoverlapping(a.as_ptr(), dst, a.len());
		}
		if !b.is_empty() {
			ptr::copy_nonoverlapping(b.as_ptr(), dst.add(a.len()), b.len());
		}
		dst.add(total_len).write(0);
	}

	Tagged::from_ptr(raw)
}

/// Allocates a GC-managed string from a static UTF-8 byte slice `(ptr, len)`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_str_new(ptr: *const u8, len: i64) -> Tagged {
	let Ok(len) = usize::try_from(len) else {
		abort_with_msg("negative string literal length");
	};
	let src = if len == 0 {
		""
	} else {
		if ptr.is_null() {
			abort_with_msg("null string literal pointer");
		}
		let bytes = unsafe { slice::from_raw_parts(ptr, len) };
		unsafe { str::from_utf8_unchecked(bytes) }
	};
	alloc_str_concat(src, "")
}

/// Performs dynamic `+` addition on two integers or string/scalar concatenation.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_add(lhs: Tagged, rhs: Tagged) -> Tagged {
	if lhs.is_int() && rhs.is_int() {
		let sum = lhs.untag_int().wrapping_add(rhs.untag_int());
		let Some(tagged) = Tagged::try_tag_int(sum) else {
			abort_with_msg("integer overflow in `+`");
		};
		return tagged;
	}

	if lhs.heap_kind() == Some(HeapKind::Str) || rhs.heap_kind() == Some(HeapKind::Str) {
		let mut lhs_buf = itoa::Buffer::new();
		let mut rhs_buf = itoa::Buffer::new();
		let a = format_for_concat(lhs, &mut lhs_buf);
		let b = format_for_concat(rhs, &mut rhs_buf);
		return alloc_str_concat(a, b);
	}

	abort_with_fmt(format_args!(
		"type error: invalid operands for `+` (0x{:x}, 0x{:x})",
		lhs.0, rhs.0
	));
}

/// Borrows `val` directly if it is already a `RixStr`, or formats scalar values on the stack.
fn format_for_concat(val: Tagged, scratch: &mut itoa::Buffer) -> &str {
	if val.heap_kind() == Some(HeapKind::Str) {
		return unsafe { (&*val.as_ptr::<RixStr>()).as_str() };
	}

	if val.is_int() {
		scratch.format(val.untag_int())
	} else if let Some(b) = val.untag_bool() {
		if b { "true" } else { "false" }
	} else if val.is_unit() {
		"unit"
	} else {
		abort_with_fmt(format_args!(
			"type error: cannot interpolate value 0x{:x}",
			val.0
		));
	}
}
