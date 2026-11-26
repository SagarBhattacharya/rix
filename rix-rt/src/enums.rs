use std::alloc::Layout;
use rix_abi::{HeapHeader, HeapKind, Tagged};
use crate::gc;

#[repr(C)]
pub struct RixEnum {
	pub header: HeapHeader,
}

impl RixEnum {
	#[inline]
	pub const fn enum_id(&self) -> u16 {
		(self.header.aux() >> 16) as u16
	}

	#[inline]
	pub const fn slot_count(&self) -> usize {
		(self.header.aux() & 0xFFFF) as usize
	}

	#[inline]
	unsafe fn slot_ptr(&self, index: usize) -> *mut Tagged {
		let base = (self as *const Self).cast::<u8>();
		unsafe { 
			base
				.add(HeapHeader::slot_offset(index))
				.cast::<Tagged>()
				.cast_mut() 
		}
	}

	#[inline]
	pub unsafe fn get_slot(&self, index: usize) -> Tagged {
		debug_assert!(index < self.slot_count());
		unsafe { *self.slot_ptr(index) }
	}

	#[inline]
	pub unsafe fn set_slot(&self, index: usize, val: Tagged) {
		debug_assert!(index < self.slot_count());
		unsafe { self.slot_ptr(index).write(val) };
	}
}

unsafe fn expect_enum(val: Tagged) -> &'static RixEnum {
	if !val.is_ptr() {
		panic!("runtime type error: expected enum instance, found 0x{:x}", val.0);
	}
	let header = unsafe { *val.as_ptr::<HeapHeader>() };
	if header.kind() != Some(HeapKind::Enum) {
		panic!(
			"runtime type error: expected enum instance, found heap kind {}",
			header.kind_raw()
		);
	}
	unsafe { &*val.as_ptr::<RixEnum>() }
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_new(enum_id: i64, variant_idx: i64, slot_count: i64) -> Tagged {
	let enum_id = u16::try_from(enum_id).expect("enum_id exceeds u16::MAX");
	let variant = u32::try_from(variant_idx).expect("invalid variant_idx");
	let count = usize::try_from(slot_count).expect("negative enum slot_count");
	let count_u16 = u16::try_from(count).expect("enum slot_count exceeds u16::MAX");

	let aux = (u32::from(enum_id) << 16) | u32::from(count_u16);
	let alloc_size = HeapHeader::slot_offset(count);
	let layout = Layout::from_size_align(alloc_size, 8)
		.expect("invalid RixEnum layout");

	let raw = gc::alloc_traced(layout);
	unsafe {
		raw.cast::<HeapHeader>()
			.write(HeapHeader::new(HeapKind::Enum, variant, aux));

		let inst = &*raw.cast::<RixEnum>();
		for i in 0..count {
			inst.set_slot(i, Tagged::UNIT);
		}
	}

	Tagged::from_ptr(raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_slot_get(val: Tagged, slot_idx: i64) -> Tagged {
	let inst = unsafe { expect_enum(val) };
	let idx = usize::try_from(slot_idx).expect("negative enum slot index");
	assert!(idx < inst.slot_count(), "enum slot index {idx} out of bounds");
	unsafe { inst.get_slot(idx) }
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_slot_set(val: Tagged, slot_idx: i64, item: Tagged) -> Tagged {
	let inst = unsafe { expect_enum(val) };
	let idx = usize::try_from(slot_idx).expect("negative enum slot index");
	assert!(idx < inst.slot_count(), "enum slot index {idx} out of bounds");
	unsafe { inst.set_slot(idx, item) };
	item
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_tag(val: Tagged, expected_enum_id: i64) -> Tagged {
	let inst = unsafe { expect_enum(val) };
	let expected = u16::try_from(expected_enum_id).expect("invalid expected enum_id");
	assert_eq!(
		inst.enum_id(),
		expected,
		"runtime type error: mismatched enum type (expected {}, found {})",
		expected,
		inst.enum_id()
	);
	Tagged::tag_int(i64::from(inst.header.variant()))
}