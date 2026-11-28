use core::alloc::Layout;
use core::ffi::{c_int, c_void};
use core::hint::spin_loop;
use core::ptr;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::utils::panic::abort_with_msg;

#[repr(C)]
struct GcStackBase {
	mem_base: *mut c_void,
}

#[link(name = "gc")]
unsafe extern "C" {
	fn GC_init();
	fn GC_allow_register_threads();
	fn GC_thread_is_registered() -> c_int;
	fn GC_get_stack_base(sb: *mut GcStackBase) -> c_int;
	fn GC_register_my_thread(sb: *const GcStackBase) -> c_int;
	fn GC_malloc(size: usize) -> *mut u8;
	fn GC_malloc_atomic(size: usize) -> *mut u8;
}

const GC_UNINIT: u8 = 0;
const GC_INITING: u8 = 1;
const GC_READY: u8 = 2;

static GC_STATE: AtomicU8 = AtomicU8::new(GC_UNINIT);

/// Initializes Boehm GC once and registers the calling thread's stack for root scanning.
#[inline]
pub fn init() {
	if GC_STATE.load(Ordering::Acquire) != GC_READY {
		if GC_STATE
			.compare_exchange(GC_UNINIT, GC_INITING, Ordering::AcqRel, Ordering::Acquire)
			.is_ok()
		{
			unsafe {
				GC_init();
				GC_allow_register_threads();
			}
			GC_STATE.store(GC_READY, Ordering::Release);
		} else {
			while GC_STATE.load(Ordering::Acquire) != GC_READY {
				spin_loop();
			}
		}
	}

	unsafe {
		if GC_thread_is_registered() == 0 {
			let mut sb = GcStackBase {
				mem_base: ptr::null_mut(),
			};
			if GC_get_stack_base(&mut sb) == 0 {
				let _ = GC_register_my_thread(&sb);
			}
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
