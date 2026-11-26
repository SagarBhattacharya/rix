#![cfg_attr(not(test), no_std)]

pub mod gc;
mod panic;
mod structs;
mod enums;

use core::alloc::Layout;
use core::{ptr, slice, str};
use rix_abi::{HeapHeader, HeapKind, Tagged};
use crate::panic::{abort_with_msg, abort_with_fmt, writeln_stdout, writeln_stdout_fmt};

/// Heap layout for strings:
/// `[ HeapHeader (8 bytes) | UTF-8 bytes (`header.aux()` len) | '\0' ]`
#[repr(C)]
pub struct RixStr {
	pub header: HeapHeader,
}

impl RixStr {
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

#[unsafe(no_mangle)]
pub extern "C" fn rix_print(val: Tagged) -> Tagged {
	if val.is_int() {
		let mut buf = itoa::Buffer::new();
		writeln_stdout(buf.format(val.untag_int()));
	} else if let Some(b) = val.untag_bool() {
		writeln_stdout(if b { "true" } else { "false" });
	} else if val.is_unit() {
		writeln_stdout("unit");
	} else if val.is_ptr() {
		let header = unsafe { *val.as_ptr::<HeapHeader>() };
		match header.kind() {
			Some(HeapKind::Str) => {
				let s = unsafe { (&*val.as_ptr::<RixStr>()).as_str() };
				writeln_stdout(s);
			}
			Some(kind) => writeln_stdout_fmt(format_args!("<{kind:?} 0x{:x}>", val.0)),
			None => writeln_stdout_fmt(format_args!("<heap kind={} 0x{:x}>", header.kind_raw(), val.0)),
		}
	} else {
		writeln_stdout_fmt(format_args!("<unknown 0x{:x}>", val.0));
	}

	Tagged::UNIT
}

/// Allocates a new `RixStr` on the atomic GC heap by concatenating `a` and `b`.
fn alloc_str_concat(a: &str, b: &str) -> Tagged {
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
		raw.cast::<HeapHeader>()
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

#[unsafe(no_mangle)]
pub extern "C" fn rix_str_new(ptr: *const u8, len: i64) -> Tagged {
	if len < 0 {
		abort_with_msg("negative string literal length");
	}
	let len = len as usize;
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

#[unsafe(no_mangle)]
pub extern "C" fn rix_add(lhs: Tagged, rhs: Tagged) -> Tagged {
	if lhs.is_int() && rhs.is_int() {
		return Tagged::tag_int(lhs.untag_int() + rhs.untag_int());
	}

	if lhs.is_str() || rhs.is_str() {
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
	if val.is_str() {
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

#[unsafe(no_mangle)]
pub extern "C" fn rix_panic(val: Tagged) -> ! {
	if val.is_str() {
		let s = unsafe { (&*val.as_ptr::<RixStr>()).as_str() };
		abort_with_fmt(format_args!("panic: {s}"));
	} else if val.is_int() {
		let mut buf = itoa::Buffer::new();
		abort_with_fmt(format_args!("panic: {}", buf.format(val.untag_int())));
	} else if let Some(b) = val.untag_bool() {
		abort_with_fmt(format_args!("panic: {b}"));
	} else if val.is_unit() {
		abort_with_msg("panic: unit");
	} else {
		abort_with_fmt(format_args!("panic: <object 0x{:x}>", val.0));
	}
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_trap() -> ! {
	abort_with_msg("non-exhaustive match reached")
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn main() -> i32 {
	unsafe extern "C" {
		fn rix_main() -> Tagged;
	}

	gc::init();
	let result = unsafe { rix_main() };
	if result.is_int() {
		let mut buf = itoa::Buffer::new();
		writeln_stdout_fmt(format_args!("rix_main => {}", buf.format(result.untag_int())));
	}
	0
}