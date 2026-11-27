use core::slice;
use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::utils::panic::{abort_with_fmt, abort_with_msg};

/// Static descriptor emitted in `.rodata` for each `impl Interface for ConcreteType` block.
#[repr(C)]
pub struct ItableDesc {
	pub heap_kind: u64,
	pub concrete_type_id: u64,
	pub interface_id: u64,
	pub method_count: u64,
	/// Pointer to an array of `method_count` C-ABI function pointers ordered by interface declaration.
	pub methods: *const usize,
}

/// Resolves the concrete function pointer address for `receiver` implementing `interface_id` at `slot_idx`.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_itable_lookup(
	receiver: Tagged,
	interface_id: i64,
	slot_idx: i64,
) -> usize {
	unsafe extern "C" {
		static rix_itable_table: *const ItableDesc;
		static rix_itable_count: u64;
	}

	if !receiver.is_ptr() {
		abort_with_fmt(format_args!(
			"type error: expected heap object for interface dispatch, found 0x{:x}",
			receiver.0
		));
	}

	let Ok(iface_id) = u64::try_from(interface_id) else {
		abort_with_msg("invalid interface_id in itable lookup");
	};
	let Ok(slot) = usize::try_from(slot_idx) else {
		abort_with_msg("negative method slot_idx in itable lookup");
	};

	let header = unsafe { *receiver.as_ptr::<HeapHeader>() };
	let kind_raw = header.kind_raw();
	let concrete_id = match HeapKind::from_u8(kind_raw) {
		Some(HeapKind::Struct) => u64::from(header.variant()),
		Some(HeapKind::Enum) => u64::from(header.aux() >> 16),
		_ => abort_with_fmt(format_args!(
			"type error: heap kind {} does not support interfaces",
			kind_raw
		)),
	};

	let count = unsafe { rix_itable_count } as usize;
	if count == 0 {
		abort_with_fmt(format_args!(
			"no interface implementations registered (interface_id={iface_id})"
		));
	}

	let entries = unsafe { slice::from_raw_parts(rix_itable_table, count) };
	let kind_u64 = u64::from(kind_raw);

	for entry in entries {
		if entry.heap_kind == kind_u64
			&& entry.concrete_type_id == concrete_id
			&& entry.interface_id == iface_id
		{
			if slot >= entry.method_count as usize {
				abort_with_fmt(format_args!(
					"interface method slot {slot} out of bounds (count={})",
					entry.method_count
				));
			}
			let fn_addr = unsafe { *entry.methods.add(slot) };
			if fn_addr == 0 {
				abort_with_msg("null function pointer in interface table");
			}
			return fn_addr;
		}
	}

	abort_with_fmt(format_args!(
		"type error: concrete type (kind={kind_raw}, id={concrete_id}) does not implement interface #{iface_id}"
	));
}

#[cfg(test)]
mod tests {
	use super::*;

	unsafe impl Sync for ItableDesc {}

	#[repr(transparent)]
	struct SyncItablePtr(*const ItableDesc);
	unsafe impl Sync for SyncItablePtr {}

	extern "C" fn dummy_area(_recv: Tagged) -> Tagged {
		Tagged::tag_int(42)
	}

	static TEST_METHODS: [extern "C" fn(Tagged) -> Tagged; 1] = [dummy_area];

	static TEST_ITABLES: [ItableDesc; 1] = [ItableDesc {
		heap_kind: HeapKind::Struct as u64,
		concrete_type_id: 0,
		interface_id: 7,
		method_count: 1,
		methods: TEST_METHODS.as_ptr().cast::<usize>(),
	}];

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_itable_table: SyncItablePtr = SyncItablePtr(TEST_ITABLES.as_ptr());

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_itable_count: u64 = 1;

	#[test]
	fn itable_lookup_resolves_matching_struct_and_interface() {
		crate::utils::gc::init();
		let obj = crate::objects::structs::__rix_rt_struct_new(0, 0);
		let addr = __rix_rt_itable_lookup(obj, 7, 0);
		assert_eq!(addr, dummy_area as *const () as usize);
	}
}