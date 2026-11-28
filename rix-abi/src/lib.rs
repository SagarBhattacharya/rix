#![no_std]

mod heap;
mod mangle;
mod rtfn;
mod tag;

pub use heap::*;
pub use mangle::*;
pub use rtfn::*;
pub use tag::*;

#[cfg(test)]
mod tests {
	use super::heap::*;
	use super::tag::*;
	use core::mem::{align_of, size_of};

	#[repr(align(8))]
	struct AlignedWord(u64);

	#[test]
	fn int_round_trips_and_sign_extension() {
		let max_63 = i64::MAX >> 1;
		let min_63 = i64::MIN >> 1;

		for n in [0, 1, -1, 42, -42, max_63, min_63] {
			let tagged = Tagged::tag_int(n);
			assert!(tagged.is_int(), "expected int tag for {n}");
			assert!(!tagged.is_ptr());
			assert!(!tagged.is_unit());
			assert_eq!(tagged.untag_bool(), None);
			assert_eq!(tagged.untag_int(), n);
		}
	}

	#[test]
	#[should_panic(expected = "overflowed 63-bit")]
	fn int_overflow_panics_in_debug() {
		let _ = Tagged::tag_int(i64::MAX);
	}

	#[test]
	fn immediate_and_pointers_are_disjoint() {
		let aligned = AlignedWord(0xDEAD_BEEF);
		let ptr = &aligned as *const AlignedWord;
		let tagged_ptr = Tagged::from_ptr(ptr);

		assert!(tagged_ptr.is_ptr());
		assert!(!tagged_ptr.is_int());
		assert!(!tagged_ptr.is_unit());
		assert_eq!(tagged_ptr.untag_bool(), None);
		assert_eq!(tagged_ptr.as_ptr::<AlignedWord>(), ptr);

		assert_eq!(Tagged::tag_bool(true), Tagged::TRUE);
		assert_eq!(Tagged::tag_bool(false), Tagged::FALSE);
		assert_eq!(Tagged::TRUE.untag_bool(), Some(true));
		assert_eq!(Tagged::FALSE.untag_bool(), Some(false));
		assert!(!Tagged::TRUE.is_int());
		assert!(!Tagged::TRUE.is_ptr());
		assert!(!Tagged::TRUE.is_unit());

		assert!(Tagged::UNIT.is_unit());
		assert!(!Tagged::UNIT.is_int());
		assert!(!Tagged::UNIT.is_ptr());
		assert_eq!(Tagged::UNIT.untag_bool(), None);

		// Null word (0) must never be treated as a valid heap pointer or int
		let null_word = Tagged(0);
		assert!(!null_word.is_ptr());
		assert!(!null_word.is_int());
		assert!(!null_word.is_unit());
		assert_eq!(null_word.untag_bool(), None);
	}

	#[test]
	#[should_panic(expected = "must not be null")]
	fn null_pointer_panics_in_debug() {
		let _ = Tagged::from_ptr(core::ptr::null::<u64>());
	}

	#[test]
	#[should_panic(expected = "8-byte aligned")]
	fn unaligned_pointer_panics_in_debug() {
		let aligned = AlignedWord(1);
		let unaligned = (&aligned as *const AlignedWord as *const u8).wrapping_add(1);
		let _ = Tagged::from_ptr(unaligned);
	}

	#[test]
	fn heap_header_fields_do_not_bleed() {
		let enum_hdr = HeapHeader::new(HeapKind::Enum, 0x00FF_FFFF, 0);
		assert_eq!(enum_hdr.kind_raw(), HeapKind::Enum as u8);
		assert_eq!(enum_hdr.variant(), 0x00FF_FFFF);
		assert_eq!(enum_hdr.aux(), 0);

		let str_hdr = HeapHeader::new(HeapKind::Str, 0, u32::MAX);
		assert_eq!(str_hdr.kind_raw(), HeapKind::Str as u8);
		assert_eq!(str_hdr.variant(), 0);
		assert_eq!(str_hdr.aux(), u32::MAX);

		let struct_hdr = HeapHeader::new(HeapKind::Struct, 7, 42);
		assert_eq!(struct_hdr.kind_raw(), HeapKind::Struct as u8);
		assert_eq!(struct_hdr.variant(), 7);
		assert_eq!(struct_hdr.aux(), 42);

		assert_eq!(HeapHeader::slot_offset(0), 8);
		assert_eq!(HeapHeader::slot_offset(3), 32);
	}

	#[test]
	fn abi_size_and_alignment_invariants() {
		assert_eq!(size_of::<Tagged>(), 8);
		assert_eq!(align_of::<Tagged>(), 8);
		assert_eq!(size_of::<HeapHeader>(), 8);
		assert_eq!(align_of::<HeapHeader>(), 8);
	}
}
