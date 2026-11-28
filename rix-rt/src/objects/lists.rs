use core::alloc::Layout;
use core::mem::{align_of, size_of};
use core::ptr;
use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::objects::heap::expect_heap_obj;
use crate::utils::gc;
use crate::utils::panic::{abort_with_fmt, abort_with_msg};

/// Heap layout for growable dynamic arrays:
/// `[ HeapHeader | len: u64 | cap: u64 | data: *mut Tagged ]`
#[repr(C)]
pub struct RixList {
	pub header: HeapHeader,
	pub len: u64,
	pub cap: u64,
	pub data: *mut Tagged,
}

/// Allocates a GC-traced backing array of `cap` 64-bit [`Tagged`] slots.
fn alloc_tagged_buffer(cap: usize) -> *mut Tagged {
	let bytes = cap
		.checked_mul(size_of::<Tagged>())
		.unwrap_or_else(|| abort_with_msg("list capacity overflow"));
	let Ok(layout) = Layout::from_size_align(bytes, align_of::<Tagged>()) else {
		abort_with_msg("invalid list buffer layout");
	};
	gc::alloc_traced(layout).cast::<Tagged>()
}

/// Validates that `idx_val` is an `Int` within `0..list.len` and returns it as `usize`.
fn expect_index(list: &RixList, idx_val: Tagged) -> usize {
	if !idx_val.is_int() {
		abort_with_fmt(format_args!(
			"type error: list index must be an Int, found 0x{:x}",
			idx_val.0
		));
	}
	let raw_idx = idx_val.untag_int();
	let len = list.len;
	if raw_idx < 0 || (raw_idx as u64) >= len {
		abort_with_fmt(format_args!(
			"index out of bounds: index {raw_idx} for list of length {len}"
		));
	}
	raw_idx as usize
}

/// Allocates an empty [`RixList`] with pre-allocated capacity `initial_cap`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_list_new(initial_cap: i64) -> Tagged {
	let Ok(cap) = usize::try_from(initial_cap) else {
		abort_with_msg("negative initial list capacity");
	};

	let Ok(layout) = Layout::from_size_align(size_of::<RixList>(), align_of::<RixList>()) else {
		abort_with_msg("invalid RixList layout");
	};

	let data = if cap == 0 {
		ptr::null_mut()
	} else {
		alloc_tagged_buffer(cap)
	};

	let raw = gc::alloc_traced(layout).cast::<RixList>();
	unsafe {
		raw.write(RixList {
			header: HeapHeader::new(HeapKind::List, 0, 0),
			len: 0,
			cap: cap as u64,
			data,
		});
	}

	Tagged::from_ptr(raw)
}

/// Returns the number of elements currently stored in `list` as a tagged integer.
#[unsafe(no_mangle)]
pub extern "C" fn rix_m_list_len(list: Tagged) -> Tagged {
	let list = unsafe { expect_heap_obj::<RixList>(list, HeapKind::List, "list") };
	Tagged::tag_int(list.len as i64)
}

/// Appends `val` to the end of `list`, doubling backing capacity on growth, and returns `unit`.
#[unsafe(no_mangle)]
pub extern "C" fn rix_m_list_push(list: Tagged, val: Tagged) -> Tagged {
	let list = unsafe { expect_heap_obj::<RixList>(list, HeapKind::List, "list") };
	let len = list.len as usize;
	let cap = list.cap as usize;

	if len == cap {
		let new_cap = if cap == 0 {
			4
		} else {
			cap
				.checked_mul(2)
				.unwrap_or_else(|| abort_with_msg("list capacity overflow"))
		};
		let new_data = alloc_tagged_buffer(new_cap);
		if len > 0 {
			unsafe {
				ptr::copy_nonoverlapping(list.data, new_data, len);
			}
		}
		list.data = new_data;
		list.cap = new_cap as u64;
	}

	unsafe {
		list.data.add(len).write(val);
	}
	list.len += 1;
	Tagged::UNIT
}

/// Removes and returns the last element of `list`, aborting if `list` is empty.
#[unsafe(no_mangle)]
pub extern "C" fn rix_m_list_pop(list: Tagged) -> Tagged {
	let list = unsafe { expect_heap_obj::<RixList>(list, HeapKind::List, "list") };
	if list.len == 0 {
		abort_with_msg("cannot pop from empty list");
	}
	let last_idx = (list.len - 1) as usize;
	list.len -= 1;
	unsafe {
		let slot = list.data.add(last_idx);
		let item = *slot;
		slot.write(Tagged::UNIT);
		item
	}
}

/// Returns the element at tagged integer index `idx` in `list` with strict bounds checking.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_list_get(list: Tagged, idx: Tagged) -> Tagged {
	let list = unsafe { expect_heap_obj::<RixList>(list, HeapKind::List, "list") };
	let index = expect_index(list, idx);
	unsafe { *list.data.add(index) }
}

/// Overwrites the element at tagged integer index `idx` in `list` with `val` and returns `val`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_list_set(list: Tagged, idx: Tagged, val: Tagged) -> Tagged {
	let list = unsafe { expect_heap_obj::<RixList>(list, HeapKind::List, "list") };
	let index = expect_index(list, idx);
	unsafe {
		list.data.add(index).write(val);
	}
	val
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn list_push_get_set_pop_and_growth() {
		gc::init();

		let xs = __rix_rt_list_new(0);
		assert_eq!(rix_m_list_len(xs).untag_int(), 0);

		for i in 0..10 {
			assert_eq!(rix_m_list_push(xs, Tagged::tag_int(i * 10)), Tagged::UNIT);
		}
		assert_eq!(rix_m_list_len(xs).untag_int(), 10);

		assert_eq!(__rix_rt_list_get(xs, Tagged::tag_int(3)).untag_int(), 30);
		__rix_rt_list_set(xs, Tagged::tag_int(3), Tagged::tag_int(999));
		assert_eq!(__rix_rt_list_get(xs, Tagged::tag_int(3)).untag_int(), 999);

		assert_eq!(rix_m_list_pop(xs).untag_int(), 90);
		assert_eq!(rix_m_list_len(xs).untag_int(), 9);
	}
}
