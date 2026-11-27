use crate::{HeapHeader, HeapKind};

/// Uniform 64-bit value representation used across the Rix ABI and runtime.
/// Bit `0` = `1` denotes a 63-bit signed integer; `0b000` (non-zero) denotes an 8-byte aligned pointer.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tagged(pub i64);

impl Tagged {
	pub const INT_TAG: i64 = 1;
	pub const INT_SHIFT: u32 = 1;

	pub const UNIT: Self = Self(0b100);
	pub const FALSE: Self = Self(0b010);
	pub const TRUE: Self = Self(0b110);

	/// Encodes a signed 63-bit integer into a [`Tagged`] word, asserting no overflow in debug builds.
	#[inline]
	pub const fn tag_int(n: i64) -> Self {
		debug_assert!(
			(n << 1) >> 1 == n,
			"integer overflowed 63-bit tagged range"
		);
		Self((n << Self::INT_SHIFT) | Self::INT_TAG)
	}

	/// Fallibly encodes `n` as a 63-bit tagged integer, returning `None` if it exceeds the 63-bit range.
	#[inline]
	pub const fn try_tag_int(n: i64) -> Option<Self> {
		if (n << 1) >> 1 == n {
			Some(Self((n << Self::INT_SHIFT) | Self::INT_TAG))
		} else {
			None
		}
	}

	/// Encodes a boolean into [`Tagged::TRUE`] or [`Tagged::FALSE`].
	#[inline]
	pub const fn tag_bool(b: bool) -> Self {
		if b { Self::TRUE } else { Self::FALSE }
	}

	/// Wraps a non-null, 8-byte aligned heap pointer into a [`Tagged`] value.
	#[inline]
	pub fn from_ptr<T>(ptr: *const T) -> Self {
		let addr = ptr as usize;
		debug_assert!(addr != 0, "heap pointer must not be null");
		debug_assert!(addr & 0b111 == 0, "heap pointer must be 8-byte aligned");
		Self(addr as i64)
	}

	/// Returns `true` if this word holds an immediate 63-bit signed integer.
	#[inline]
	pub const fn is_int(self) -> bool {
		(self.0 & 1) != 0
	}

	/// Returns `true` if this word holds a non-null, 8-byte aligned heap pointer.
	#[inline]
	pub const fn is_ptr(self) -> bool {
		(self.0 & 0b111) == 0 && self.0 != 0
	}

	/// Returns `true` if this word is the immediate [`Tagged::UNIT`] sentinel.
	#[inline]
	pub const fn is_unit(self) -> bool {
		self.0 == Self::UNIT.0
	}

	/// Reads the [`HeapKind`] from the object header if `self` is a valid heap pointer.
	#[inline]
	pub fn heap_kind(self) -> Option<HeapKind> {
		if !self.is_ptr() {
			return None;
		}
		let header = unsafe { *self.as_ptr::<HeapHeader>() };
		header.kind()
	}

	/// Decodes a 63-bit signed integer via arithmetic right shift.
	#[inline]
	pub const fn untag_int(self) -> i64 {
		self.0 >> Self::INT_SHIFT
	}

	/// Decodes [`Tagged::TRUE`] or [`Tagged::FALSE`] into `Some(bool)`, returning `None` otherwise.
	#[inline]
	pub const fn untag_bool(self) -> Option<bool> {
		match self.0 {
			x if x == Self::TRUE.0 => Some(true),
			x if x == Self::FALSE.0 => Some(false),
			_ => None,
		}
	}

	/// Reinterprets a pointer-tagged word as a raw pointer to `T`.
	#[inline]
	pub const fn as_ptr<T>(self) -> *const T {
		self.0 as usize as *const T
	}
}