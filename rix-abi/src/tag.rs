use crate::{HeapHeader, HeapKind};

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tagged(pub i64);

impl Tagged {
	pub const INT_TAG: i64 = 1;
	pub const INT_SHIFT: u32 = 1;
	pub const BOOL_SHIFT: u32 = 2;
	
	pub const UNIT: Self = Self(0b100);
	pub const FALSE: Self = Self(0b010);
	pub const TRUE: Self = Self(0b110);

	#[inline]
	pub const fn tag_int(n: i64) -> Self {
		debug_assert!(
			(n << 1) >> 1 == n,
			"integer overflowed 63-bit tagged range"
		);
		Self((n << Self::INT_SHIFT) | Self::INT_TAG)
	}

	#[inline]
	pub const fn tag_bool(b: bool) -> Self {
		if b { Self::TRUE } else { Self::FALSE }
	}

	#[inline]
	pub fn from_ptr<T>(ptr: *const T) -> Self {
		let addr = ptr as usize;
		debug_assert!(
			addr != 0,
			"heap pointer must not be null"
		);
		debug_assert!(
			addr & 0b111 == 0,
			"heap pointer must be 8-byte aligned"
		);
		Self(addr as i64)
	}

	#[inline]
	pub const fn is_int(self) -> bool {
		(self.0 & 1) != 0
	}

	#[inline]
	pub fn is_str(self) -> bool {
		if !self.is_ptr() {
			return false;
		}
		let header = unsafe { *self.as_ptr::<HeapHeader>() };
		header.kind() == Some(HeapKind::Str)
	}

	#[inline]
	pub const fn is_ptr(self) -> bool {
		(self.0 & 0b111) == 0 && self.0 != 0
	}

	#[inline]
	pub const fn is_unit(self) -> bool {
		self.0 == Self::UNIT.0
	}

	#[inline]
	pub const fn untag_int(self) -> i64 {
		self.0 >> Self::INT_SHIFT
	}

	#[inline]
	pub const fn untag_bool(self) -> Option<bool> {
		match self.0 {
			x if x == Self::TRUE.0 => Some(true),
			x if x == Self::FALSE.0 => Some(false),
			_ => None,
		}
	}

	#[inline]
	pub const fn as_ptr<T>(self) -> *const T {
		self.0 as usize as *const T
	}
}

