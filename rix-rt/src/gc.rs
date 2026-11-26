use core::alloc::Layout;
use crate::panic::abort_with_msg;

#[link(name = "gc")]
unsafe extern "C" {
	fn GC_init();
	fn GC_malloc(size: usize) -> *mut u8;
	fn GC_malloc_atomic(size: usize) -> *mut u8;
}

#[inline]
pub fn init() {
	unsafe { GC_init() };
}

/// Allocates GC-traced memory (scanned for interior pointers, zero-initialized by Boehm GC).
#[inline]
pub fn alloc_traced(layout: Layout) -> *mut u8 {
	debug_assert!(layout.align() <= 8, "Boehm GC guarantees 8-byte alignment");
	let ptr = unsafe { GC_malloc(layout.size().max(1)) };
	if ptr.is_null() {
		abort_with_msg("GC_malloc out of memory");
	}
	ptr
}

/// Allocates pointer-free memory (not scanned by GC; used for raw string bytes).
#[inline]
pub fn alloc_atomic(layout: Layout) -> *mut u8 {
	debug_assert!(layout.align() <= 8, "Boehm GC guarantees 8-byte alignment");
	let ptr = unsafe { GC_malloc_atomic(layout.size().max(1)) };
	if ptr.is_null() {
		abort_with_msg("GC_malloc_atomic out of memory");
	}
	ptr
}