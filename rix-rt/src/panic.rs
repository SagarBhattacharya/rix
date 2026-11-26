use core::ffi::c_void;
use core::fmt::{self, Write};

unsafe extern "C" {
	fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
	fn exit(status: i32) -> !;
}

const STDOUT_FD: i32 = 1;
const STDERR_FD: i32 = 2;

pub(crate) fn write_bytes(fd: i32, mut bytes: &[u8]) {
	while !bytes.is_empty() {
		let written = unsafe {
			write(fd, bytes.as_ptr().cast::<c_void>(), bytes.len())
		};

		if written <= 0 {
			break;
		}
		bytes = &bytes[written as usize..];
	}
}

#[inline]
pub(crate) fn write_stdout(s: &str) {
	write_bytes(STDOUT_FD, s.as_bytes());
}

#[inline]
pub(crate) fn writeln_stdout(s: &str) {
	write_stdout(s);
	write_bytes(STDOUT_FD, b"\n");
}

pub(crate) fn writeln_stdout_fmt(args: fmt::Arguments<'_>) {
	let mut buf = StackWriter::<256>::new();
	let _ = buf.write_fmt(args);
	writeln_stdout(buf.as_str());
}

pub(crate) fn abort_with_msg(msg: &str) -> ! {
	write_bytes(STDERR_FD, b"rix runtime error: ");
	write_bytes(STDERR_FD, msg.as_bytes());
	write_bytes(STDERR_FD, b"\n");
	unsafe { exit(1) }
}

pub(crate) fn abort_with_fmt(args: fmt::Arguments<'_>) -> ! {
	let mut buf = StackWriter::<256>::new();
	let _ = buf.write_fmt(args);
	abort_with_msg(buf.as_str())
}

/// Fixed-capacity stack buffer implementing `core::fmt::Write` without heap allocation.
struct StackWriter<const N: usize> {
	buf: [u8; N],
	len: usize,
}

impl<const N: usize> StackWriter<N> {
	const fn new() -> Self {
		Self {
			buf: [0; N],
			len: 0,
		}
	}

	fn as_str(&self) -> &str {
		// Safety: only valid UTF-8 slices from `Write::write_str` are appended,
		// truncated only on char boundaries.
		unsafe { core::str::from_utf8_unchecked(&self.buf[..self.len]) }
	}
}

impl<const N: usize> Write for StackWriter<N> {
	fn write_str(&mut self, s: &str) -> fmt::Result {
		let rem = N - self.len;
		if rem == 0 {
			return Ok(());
		}
		let mut take = s.len().min(rem);
		while take > 0 && !s.is_char_boundary(take) {
			take -= 1;
		}
		self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
		self.len += take;
		Ok(())
	}
}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

#[cfg(not(test))]
#[panic_handler]
fn panic_handler(info: &core::panic::PanicInfo<'_>) -> ! {
	abort_with_fmt(format_args!("internal panic: {info}"))
}