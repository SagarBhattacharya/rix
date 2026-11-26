use core::alloc::Layout;
use rix_abi::{HeapHeader, HeapKind, Tagged};
use crate::gc;
use crate::panic::{abort_with_msg, abort_with_fmt};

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
		abort_with_fmt(format_args!(
			"type error: expected enum instance, found 0x{:x}",
			val.0
		));
	}
	let header = unsafe { *val.as_ptr::<HeapHeader>() };
	if header.kind() != Some(HeapKind::Enum) {
		abort_with_fmt(format_args!(
			"type error: expected enum instance, found heap kind {}",
			header.kind_raw()
		));
	}
	unsafe { &*val.as_ptr::<RixEnum>() }
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_new(enum_id: i64, variant_idx: i64, slot_count: i64) -> Tagged {
	let Ok(enum_id) = u16::try_from(enum_id) else {
		abort_with_msg("enum_id exceeds u16::MAX");
	};
	let Ok(variant) = u32::try_from(variant_idx) else {
		abort_with_msg("invalid variant_idx");
	};
	let Ok(count) = usize::try_from(slot_count) else {
		abort_with_msg("negative enum slot_count");
	};
	let Ok(count_u16) = u16::try_from(count) else {
		abort_with_msg("enum slot_count exceeds u16::MAX");
	};

	let aux = (u32::from(enum_id) << 16) | u32::from(count_u16);
	let alloc_size = HeapHeader::slot_offset(count);
	let Ok(layout) = Layout::from_size_align(alloc_size, 8) else {
		abort_with_msg("invalid RixEnum layout");
	};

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
	let Ok(idx) = usize::try_from(slot_idx) else {
		abort_with_msg("negative enum slot index");
	};
	if idx >= inst.slot_count() {
		abort_with_fmt(format_args!("enum slot index {idx} out of bounds"));
	}
	unsafe { inst.get_slot(idx) }
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_slot_set(val: Tagged, slot_idx: i64, item: Tagged) -> Tagged {
	let inst = unsafe { expect_enum(val) };
	let Ok(idx) = usize::try_from(slot_idx) else {
		abort_with_msg("negative enum slot index");
	};
	if idx >= inst.slot_count() {
		abort_with_fmt(format_args!("enum slot index {idx} out of bounds"));
	}
	unsafe { inst.set_slot(idx, item) };
	item
}

#[unsafe(no_mangle)]
pub extern "C" fn rix_enum_tag(val: Tagged, expected_enum_id: i64) -> Tagged {
	let inst = unsafe { expect_enum(val) };
	let Ok(expected) = u16::try_from(expected_enum_id) else {
		abort_with_msg("invalid expected enum_id");
	};
	if inst.enum_id() != expected {
		abort_with_fmt(format_args!(
			"type error: mismatched enum type (expected {}, found {})",
			expected,
			inst.enum_id()
		));
	}
	Tagged::tag_int(i64::from(inst.header.variant()))
}