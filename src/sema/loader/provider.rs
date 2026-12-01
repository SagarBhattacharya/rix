use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::diagnostics::SourceBuffer;

/// Abstraction over filesystem access for module discovery and source loading.
pub trait FileProvider {
	fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
	fn is_file(&self, path: &Path) -> bool;
	fn read_source(&self, path: &Path) -> io::Result<SourceBuffer>;
}

/// Default [`FileProvider`] backed by `std::fs`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsFileProvider;

impl FileProvider for OsFileProvider {
	fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
		fs::canonicalize(path)
	}

	fn is_file(&self, path: &Path) -> bool {
		path.is_file()
	}

	fn read_source(&self, path: &Path) -> io::Result<SourceBuffer> {
		fs::read_to_string(path).map(SourceBuffer::from_string)
	}
}

#[cfg(test)]
pub mod memory {
	use std::io;
	use std::path::{Path, PathBuf};
	use rustc_hash::FxHashMap;
	use crate::diagnostics::SourceBuffer;
	use crate::sema::loader::provider::FileProvider;
	use crate::sema::loader::resolve::normalize_path;

	#[derive(Default)]
	pub struct MemoryFileProvider {
		files: FxHashMap<PathBuf, SourceBuffer>,
	}

	impl MemoryFileProvider {
		pub fn add(&mut self, path: &str, src: &str) {
			self.files.insert(
				normalize_path(Path::new(path)), 
				SourceBuffer::from_str(src)
			);
		}
	}

	impl FileProvider for MemoryFileProvider {
		fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
			let norm = normalize_path(path);
			if self.files.contains_key(&norm) {
				Ok(norm)
			} else {
				Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
			}
		}

		fn is_file(&self, path: &Path) -> bool {
			self.files.contains_key(&normalize_path(path))
		}

		fn read_source(&self, path: &Path) -> io::Result<SourceBuffer> {
			self
				.files
				.get(&normalize_path(path))
				.cloned()
				.ok_or_else(|| io::Error::new(
					io::ErrorKind::NotFound, 
					"not found")
				)
		}
	}
}