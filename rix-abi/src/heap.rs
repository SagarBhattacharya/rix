use core::mem::size_of;
use crate::Tagged;

/// Discriminant stored in the top 8 bits of a [`HeapHeader`] identifying the heap layout.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeapKind {
	Str = 1,
	Struct = 2,
	Enum = 3,
	List = 4,
}

impl HeapKind {
	/// Decodes a raw `u8` tag into a known [`HeapKind`].
	#[inline]
	pub const fn from_u8(raw: u8) -> Option<Self> {
		match raw {
			1 => Some(Self::Str),
			2 => Some(Self::Struct),
			3 => Some(Self::Enum),
			4 => Some(Self::List),
			_ => None,
		}
	}
}

/// 64-bit header placed at offset 0 of every heap-allocated Rix object.
/// Bit layout: `[ kind: 8 bits | variant: 24 bits | aux: 32 bits ]`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapHeader(pub i64);

impl HeapHeader {
	/// Packs a [`HeapKind`], 24-bit `variant` ID, and 32-bit `aux` metadata into a header word.
	pub const fn new(kind: HeapKind, variant: u32, aux: u32) -> Self {
		debug_assert!(variant <= 0x00FF_FFFF);
		Self((
			(kind as u64) << 56 |
				((variant as u64) & 0x00FF_FFFF) << 32 |
				aux as u64
		) as i64)
	}

	/// Returns the decoded [`HeapKind`], or `None` if the tag byte is unrecognized.
	#[inline]
	pub const fn kind(&self) -> Option<HeapKind> {
		HeapKind::from_u8(self.kind_raw())
	}

	/// Extracts the raw 8-bit heap kind tag.
	#[inline]
	pub const fn kind_raw(&self) -> u8 {
		((self.0 as u64) >> 56) as u8
	}

	/// Extracts the 24-bit variant or nominal type identifier.
	#[inline]
	pub const fn variant(&self) -> u32 {
		(((self.0 as u64) >> 32) & 0x00FF_FFFF) as u32
	}

	/// Extracts the 32-bit auxiliary payload (such as byte length or field count).
	#[inline]
	pub const fn aux(&self) -> u32 {
		(self.0 as u64) as u32
	}

	/// Computes the byte offset from the start of a heap object to inline [`Tagged`] slot `index`.
	#[inline]
	pub const fn slot_offset(index: usize) -> usize {
		size_of::<Self>() + (index * size_of::<Tagged>())
	}
}