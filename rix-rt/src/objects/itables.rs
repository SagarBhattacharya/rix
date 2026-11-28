use core::{slice, str};
use rix_abi::{HeapHeader, HeapKind, Tagged};

use crate::objects::lists::{rix_m_list_len, rix_m_list_pop, rix_m_list_push};
use crate::utils::panic::{abort_with_fmt, abort_with_msg};

/// Sentinel `interface_id` used for inherent `impl Type { ... }` method tables.
const INHERENT_INTERFACE_ID: u64 = u32::MAX as u64;

#[repr(C)]
pub struct MethodNameDesc {
	pub ptr: *const u8,
	pub len: u64,
}

/// Static descriptor emitted in `.rodata` for each `impl` block.
#[repr(C)]
pub struct ItableDesc {
	pub heap_kind: u64,
	pub concrete_type_id: u64,
	pub interface_id: u64,
	pub method_count: u64,
	/// Pointer to an array of `method_count` C-ABI function pointers.
	pub methods: *const usize,
	/// Pointer to an array of `method_count` `(ptr, len)` method name descriptors.
	pub method_names: *const MethodNameDesc,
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

	let (kind_raw, concrete_id) = extract_receiver_type(receiver);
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

/// Resolves a method dynamically by name for a `Type::UNKNOWN` receiver.
#[unsafe(no_mangle)]
pub extern "C" fn __rix_rt_duck_lookup(
	receiver: Tagged,
	name_ptr: *const u8,
	name_len: i64,
) -> usize {
	unsafe extern "C" {
		static rix_itable_table: *const ItableDesc;
		static rix_itable_count: u64;
	}

	if !receiver.is_ptr() {
		abort_with_fmt(format_args!(
			"type error: cannot call method on non-object value 0x{:x}",
			receiver.0
		));
	}

	let Ok(len) = usize::try_from(name_len) else {
		abort_with_msg("negative method name length in duck lookup");
	};
	let target_bytes = if len == 0 {
		&[][..]
	} else {
		if name_ptr.is_null() {
			abort_with_msg("null method name pointer in duck lookup");
		}
		unsafe { slice::from_raw_parts(name_ptr, len) }
	};

	let header = unsafe { *receiver.as_ptr::<HeapHeader>() };
	let kind_raw = header.kind_raw();

	// Fast-path well-known `List` intrinsic methods on untyped receivers.
	if HeapKind::from_u8(kind_raw) == Some(HeapKind::List) {
		return match target_bytes {
			b"len" => rix_m_list_len as *const () as usize,
			b"push" => rix_m_list_push as *const () as usize,
			b"pop" => rix_m_list_pop as *const () as usize,
			_ => {
				let name = unsafe { str::from_utf8_unchecked(target_bytes) };
				abort_with_fmt(format_args!("type error: `List` has no method `{name}`"));
			}
		};
	}

	let (_, concrete_id) = extract_receiver_type(receiver);
	let count = unsafe { rix_itable_count } as usize;
	let entries = if count == 0 {
		&[][..]
	} else {
		unsafe { slice::from_raw_parts(rix_itable_table, count) }
	};

	let kind_u64 = u64::from(kind_raw);

	// 1. Inherent methods (`interface_id == u32::MAX`) shadow interface methods.
	for entry in entries {
		if entry.heap_kind == kind_u64
			&& entry.concrete_type_id == concrete_id
			&& entry.interface_id == INHERENT_INTERFACE_ID
			&& let Some(addr) = find_method_in_entry(entry, target_bytes)
		{
			return addr;
		}
	}

	// 2. Interface implementations on `(kind_u64, concrete_id)`.
	let mut matched_addr: Option<usize> = None;
	for entry in entries {
		if entry.heap_kind == kind_u64
			&& entry.concrete_type_id == concrete_id
			&& entry.interface_id != INHERENT_INTERFACE_ID
			&& let Some(addr) = find_method_in_entry(entry, target_bytes)
		{
			if matched_addr.is_some() {
				let name = unsafe { str::from_utf8_unchecked(target_bytes) };
				abort_with_fmt(format_args!(
					"type error: ambiguous dynamic call to `{name}` (implemented by multiple interfaces)"
				));
			}
			matched_addr = Some(addr);
		}
	}

	if let Some(addr) = matched_addr {
		return addr;
	}

	let name = unsafe { str::from_utf8_unchecked(target_bytes) };
	abort_with_fmt(format_args!(
		"type error: object (kind={kind_raw}, id={concrete_id}) has no method `{name}`"
	));
}

fn extract_receiver_type(receiver: Tagged) -> (u8, u64) {
	let header = unsafe { *receiver.as_ptr::<HeapHeader>() };
	let kind_raw = header.kind_raw();
	let concrete_id = match HeapKind::from_u8(kind_raw) {
		Some(HeapKind::Struct) => u64::from(header.variant()),
		Some(HeapKind::Enum) => u64::from(header.aux() >> 16),
		_ => abort_with_fmt(format_args!(
			"type error: heap kind {} does not support methods",
			kind_raw
		)),
	};
	(kind_raw, concrete_id)
}

fn find_method_in_entry(entry: &ItableDesc, target_bytes: &[u8]) -> Option<usize> {
	let count = entry.method_count as usize;
	if count == 0 {
		return None;
	}
	let names = unsafe { slice::from_raw_parts(entry.method_names, count) };
	for (idx, desc) in names.iter().enumerate() {
		let m_bytes = unsafe { slice::from_raw_parts(desc.ptr, desc.len as usize) };
		if m_bytes == target_bytes {
			let addr = unsafe { *entry.methods.add(idx) };
			if addr == 0 {
				abort_with_msg("null function pointer in interface table");
			}
			return Some(addr);
		}
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	unsafe impl Sync for MethodNameDesc {}
	unsafe impl Sync for ItableDesc {}

	#[repr(transparent)]
	struct SyncItablePtr(*const ItableDesc);
	unsafe impl Sync for SyncItablePtr {}

	extern "C" fn dummy_area(_recv: Tagged) -> Tagged {
		Tagged::tag_int(42)
	}

	static TEST_METHODS: [extern "C" fn(Tagged) -> Tagged; 1] = [dummy_area];
	static TEST_NAMES: [MethodNameDesc; 1] = [MethodNameDesc {
		ptr: b"area".as_ptr(),
		len: 4,
	}];

	static TEST_ITABLES: [ItableDesc; 1] = [ItableDesc {
		heap_kind: HeapKind::Struct as u64,
		concrete_type_id: 0,
		interface_id: 7,
		method_count: 1,
		methods: TEST_METHODS.as_ptr().cast::<usize>(),
		method_names: TEST_NAMES.as_ptr(),
	}];

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_itable_table: SyncItablePtr = SyncItablePtr(TEST_ITABLES.as_ptr());

	#[allow(non_upper_case_globals)]
	#[unsafe(no_mangle)]
	static rix_itable_count: u64 = 1;

	#[test]
	fn itable_and_duck_lookup_resolve_matching_method() {
		crate::utils::gc::init();
		let obj = crate::objects::structs::__rix_rt_struct_new(0, 0);
		assert_eq!(
			__rix_rt_itable_lookup(obj, 7, 0),
			dummy_area as *const () as usize
		);
		assert_eq!(
			__rix_rt_duck_lookup(obj, b"area".as_ptr(), 4),
			dummy_area as *const () as usize
		);
	}
}
