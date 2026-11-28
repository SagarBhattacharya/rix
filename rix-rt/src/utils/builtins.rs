use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::objects::lists::RixList;
use crate::objects::strings::RixStr;
use crate::utils::panic::{abort_with_fmt, abort_with_msg, writeln_stdout, writeln_stdout_fmt};

/// Prints a human-readable representation of `val` followed by a newline and returns `unit`.
#[unsafe(no_mangle)]
pub extern "C" fn rix_bi_print(val: Tagged) -> Tagged {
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
			Some(HeapKind::List) => {
				let list = unsafe { &*val.as_ptr::<RixList>() };
				writeln_stdout_fmt(format_args!("<List len={}>", list.len));
			}
			Some(kind) => writeln_stdout_fmt(format_args!("<{kind:?} 0x{:x}>", val.0)),
			None => writeln_stdout_fmt(format_args!(
				"<heap kind={} 0x{:x}>",
				header.kind_raw(),
				val.0
			)),
		}
	} else {
		writeln_stdout_fmt(format_args!("<unknown 0x{:x}>", val.0));
	}

	Tagged::UNIT
}

/// Aborts execution with a formatted panic message derived from `val`.
#[unsafe(no_mangle)]
pub extern "C" fn rix_bi_panic(val: Tagged) -> ! {
	if val.heap_kind() == Some(HeapKind::Str) {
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

/// Aborts execution when control reaches an uncovered branch of a non-exhaustive `match`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_trap() -> ! {
	abort_with_msg("non-exhaustive match reached")
}
