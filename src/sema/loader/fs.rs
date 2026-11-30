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
