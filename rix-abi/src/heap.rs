#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeapKind {
	Str = 1,
	Struct = 2,
	Enum = 3,
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapHeader(pub i64);

impl HeapHeader {
	// Kind [8B] + Variant [24B] + Aux [32B]
	pub const fn new(kind: HeapKind, variant: u32, aux: u32) -> Self {
		debug_assert!(variant <= 0x00FF_FFFF);
		Self((
			(kind as u64) << 56 |
		  ((variant as u64) & 0x00FF_FFFF) << 32 |
		  aux as u64
		) as i64)
	}

	pub const fn kind(&self) -> Option<HeapKind> {
		match self.kind_raw() {
			1 => Some(HeapKind::Str),
			2 => Some(HeapKind::Struct),
			3 => Some(HeapKind::Enum),
			_ => None,
		}
	}

	pub const fn kind_raw(&self) -> u8 {
		((self.0 as u64) >> 56) as u8
	}

	pub const fn variant(&self) -> u32 {
		(((self.0 as u64) >> 32) & 0x00FF_FFFF) as u32
	}

	pub const fn aux(&self) -> u32 {
		(self.0 as u64) as u32
	}

	pub const fn slot_offset(index: usize) -> usize {
		8 + (index * 8)
	}
}