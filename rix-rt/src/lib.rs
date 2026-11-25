pub mod gc;

use std::slice;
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