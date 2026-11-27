use core::alloc::Layout;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicU8, Ordering};
use crate::utils::panic::abort_with_msg;

#[link(name = "gc")]
unsafe extern "C" {
	fn GC_init();
	fn GC_malloc(size: usize) -> *mut u8;
	fn GC_malloc_atomic(size: usize) -> *mut u8;
}

const GC_UNINIT: u8 = 0;
const GC_INITING: u8 = 1;
const GC_READY: u8 = 2;

static GC_STATE: AtomicU8 = AtomicU8::new(GC_UNINIT);

/// Initializes Boehm GC exactly once in a thread-safe, `#![no_std]`-compatible manner.
#[inline]
pub fn init() {
	if GC_STATE.load(Ordering::Acquire) == GC_READY {
		return;
	}
	if GC_STATE
		.compare_exchange(GC_UNINIT, GC_INITING, Ordering::AcqRel, Ordering::Acquire)
		.is_ok()
	{
		unsafe { GC_init() };
		GC_STATE.store(GC_READY, Ordering::Release);
	} else {
		while GC_STATE.load(Ordering::Acquire) != GC_READY {
			spin_loop();
		}
	}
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