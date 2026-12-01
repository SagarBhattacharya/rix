use std::sync::Arc;
use typed_index_collections::TiVec;

/// Dense identifier mapping a diagnostics span to a loaded source buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FileId(pub u32);

impl From<usize> for FileId {
	#[inline]
	fn from(idx: usize) -> Self {
		Self(u32::try_from(idx).expect("SourceMap exceeded u32::MAX files"))
	}
}

impl From<FileId> for usize {
	#[inline]
	fn from(id: FileId) -> usize {
		id.0 as usize
	}
}

/// Immutable, cheaply cloneable `'static` backing storage for source files.
#[derive(Debug, Clone)]
pub enum SourceBuffer {
	Owned(Arc<str>),
}

impl SourceBuffer {
	#[inline]
	pub fn from_string(src: String) -> Self {
		Self::Owned(Arc::from(src))
	}

	#[inline]
	pub fn from_str(src: &str) -> Self {
		Self::Owned(Arc::from(src))
	}

	#[inline]
	pub fn as_str(&self) -> &str {
		match self {
			Self::Owned(s) => s,
		}
	}
}

impl From<String> for SourceBuffer {
	#[inline]
	fn from(src: String) -> Self {
		Self::from_string(src)
	}
}

impl From<&str> for SourceBuffer {
	#[inline]
	fn from(src: &str) -> Self {
		Self::from_str(src)
	}
}

impl AsRef<str> for SourceBuffer {
	#[inline]
	fn as_ref(&self) -> &str {
		self.as_str()
	}
}

pub(in crate::diagnostics) struct SourceEntry {
	pub(in crate::diagnostics) name: Arc<str>,
	pub(in crate::diagnostics) buffer: SourceBuffer,
	pub(in crate::diagnostics) ariadne: ariadne::Source<SourceBuffer>,
}

/// Registry of all source files loaded during a compilation session.
#[derive(Default)]
pub struct SourceMap {
	entries: TiVec<FileId, SourceEntry>,
}

impl SourceMap {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn add(&mut self, name: impl Into<Arc<str>>, buffer: impl Into<SourceBuffer>) -> FileId {
		let buffer = buffer.into();
		let ariadne = ariadne::Source::from(buffer.clone());
		self.entries.push_and_get_key(SourceEntry {
			name: name.into(),
			buffer,
			ariadne,
		})
	}

	#[inline]
	pub fn name(&self, id: FileId) -> &str {
		&self.entries[id].name
	}

	#[inline]
	pub fn buffer(&self, id: FileId) -> &SourceBuffer {
		&self.entries[id].buffer
	}

	#[inline]
	pub fn len(&self) -> usize {
		self.entries.len()
	}

	#[inline]
	pub fn is_empty(&self) -> bool {
		self.entries.is_empty()
	}

	#[inline]
	pub(in crate::diagnostics) fn entry(&self, id: FileId) -> Option<&SourceEntry> {
		self.entries.get(id)
	}
}
