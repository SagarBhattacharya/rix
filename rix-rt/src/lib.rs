pub mod gc;
mod structs;
mod enums;

use std::alloc::Layout;
use std::{ptr, slice};
use std::str;

use rix_abi::{HeapHeader, HeapKind, Tagged};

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
		
		let data_ptr = unsafe { 
			(self as *const Self).add(1).cast::<u8>() 
		};
		
		let bytes = unsafe { slice::from_raw_parts(data_ptr, len) };
		unsafe { str::from_utf8_unchecked(bytes) }
	}
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_print(val: Tagged) -> Tagged {
	if val.is_int() {
		println!("{}", val.untag_int());
	} else if let Some(b) = val.untag_bool() {
		println!("{b}");
	} else if val.is_unit() {
		println!("unit");
	} else if val.is_ptr() {
		let header = unsafe { *val.as_ptr::<HeapHeader>() };
		match header.kind() {
			Some(HeapKind::Str) => {
				let s = unsafe { (&*val.as_ptr::<RixStr>()).as_str() };
				println!("{s}");
			}
			Some(kind) => println!("<{kind:?} 0x{:x}>", val.0),
			None => println!("<heap kind={} 0x{:x}>", header.kind_raw(), val.0),
		}
	} else {
		println!("<unknown 0x{:x}>", val.0);
	}

	Tagged::UNIT
}

/// Allocates a new `RixStr` on the atomic GC heap by concatenating `a` and `b`.
fn alloc_str_concat(a: &str, b: &str) -> Tagged {
	let total_len = a.len() + b.len();
	let byte_len = u32::try_from(total_len)
		.expect("string length exceeds u32::MAX");
	
	let alloc_size = size_of::<HeapHeader>() + total_len + 1;
	let layout = Layout::from_size_align(alloc_size, 8)
		.expect("invalid RixStr layout");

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
	assert!(len >= 0, "negative string literal length");
	let len = len as usize;
	let src = if len == 0 {
		""
	} else {
		assert!(!ptr.is_null(), "null string literal pointer");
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
		let mut lhs_buf = String::new();
		let mut rhs_buf = String::new();
		let a = format_for_concat(lhs, &mut lhs_buf);
		let b = format_for_concat(rhs, &mut rhs_buf);
		return alloc_str_concat(a, b);
	}

	panic!("runtime type error: invalid operands for `+` (0x{:x}, 0x{:x})", lhs.0, rhs.0);
}



/// Borrows `val` directly if it is already a `RixStr`, or formats scalar values into `scratch`.
fn format_for_concat(val: Tagged, scratch: &mut String) -> &str {
	if val.is_str() {
		return unsafe { (&*val.as_ptr::<RixStr>()).as_str() };
	}
	
	if val.is_int() {
		*scratch = val.untag_int().to_string();
	} else if let Some(b) = val.untag_bool() {
		*scratch = b.to_string();
	} else if val.is_unit() {
		return "unit";
	} else {
		panic!("runtime type error: cannot interpolate value 0x{:x}", val.0);
	}
	scratch.as_str()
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
		println!("rix_main => {}", result.untag_int());
	}
	0
}