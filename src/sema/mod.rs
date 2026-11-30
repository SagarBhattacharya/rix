pub mod check;
pub mod collect;
pub mod defs;
pub mod loader;
pub mod types;

use crate::diagnostics::{DiagBag, SourceMap};
use check::types::CheckedGraph;
use loader::ModuleGraph;

/// Runs multi-module declaration collection and type checking across `graph`.
pub fn analyze_graph(graph: &ModuleGraph, sources: &SourceMap, diag: &mut DiagBag) -> CheckedGraph {
	let collected = collect::collect_graph(graph, sources, diag);
	check::check_graph(graph, sources, collected, diag)
}

#[cfg(test)]
mod tests {
	use std::io;
	use std::path::{Path, PathBuf};

	use rustc_hash::FxHashMap;

	use super::*;
	use crate::diagnostics::{render_diagnostics, SourceBuffer};
	use loader::fs::FileProvider;
	use loader::{LoaderConfig, load_graph};

	#[derive(Default)]
	struct MemoryFs(FxHashMap<PathBuf, SourceBuffer>);

	impl MemoryFs {
		fn add(&mut self, path: &str, src: &str) {
			self
				.0
				.insert(PathBuf::from(path), SourceBuffer::from_str(src));
		}
	}

	impl FileProvider for MemoryFs {
		fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
			if self.0.contains_key(path) {
				Ok(path.to_path_buf())
			} else {
				Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
			}
		}

		fn is_file(&self, path: &Path) -> bool {
			self.0.contains_key(path)
		}

		fn read_source(&self, path: &Path) -> io::Result<SourceBuffer> {
			self
				.0
				.get(path)
				.cloned()
				.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
		}
	}

	#[test]
	fn checks_module_path_calls_and_transitive_struct_access() {
		let mut fs = MemoryFs::default();
		fs.add(
			"/app/users/db.rix",
			r#"
				pub struct User { id: Int, name: Str }
				impl User {
					pub fn new(id: Int, name: Str) -> User { User { id: id, name: name } }
					pub fn tag(self) -> Str { "${self.name}#${self.id}" }
					fn secret(self) -> Int { self.id }
				}
				pub fn fetch(id: Int) -> User { User::new(id, "sagar") }
			"#,
		);
		// `User` is NOT imported by name here, yet `u.id` and `u.tag()` resolve transitively.
		fs.add(
			"/app/main.rix",
			r#"
				import "users/db";
				fn main() -> Int {
					final u = db::fetch(7);
					print(u.tag());
					u.id
				}
			"#,
		);

		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();
		let graph = load_graph(
			Path::new("/app/main.rix"),
			&LoaderConfig::default(),
			&fs,
			&mut sources,
			&mut diag,
		)
		.expect("graph loads");
		assert!(!diag.has_errors());

		let checked = analyze_graph(&graph, &sources, &mut diag);
		assert!(!diag.has_errors(), "unexpected errors: {:?}", diag.items());
		assert_eq!(checked.modules.len(), 2);
	}

	#[test]
	fn rejects_private_module_calls_and_private_methods() {
		let mut fs = MemoryFs::default();
		fs.add(
			"/app/users/db.rix",
			r#"
				pub struct User { id: Int }
				impl User {
					fn hidden_ctor() -> User { User { id: 1 } }
					fn hidden_method(self) -> Int { self.id }
				}
				pub fn make() -> User { User::hidden_ctor() }
				fn hidden_fn() -> Int { 42 }
			"#,
		);
		fs.add(
			"/app/main.rix",
			r#"
				import "users/db";
				import { User } from "users/db";
				fn main() -> Int {
					final a = db::hidden_fn();
					final b = User::hidden_ctor();
					final u = db::make();
					u.hidden_method()
				}
			"#,
		);

		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();
		let graph = load_graph(
			Path::new("/app/main.rix"),
			&LoaderConfig::default(),
			&fs,
			&mut sources,
			&mut diag,
		)
		.expect("graph loads");

		let _ = analyze_graph(&graph, &sources, &mut diag);
		assert_eq!(diag.error_count(), 3);
		assert!(
			diag.items()[0]
				.message
				.contains("`hidden_fn` in module `users/db.rix` is private")
		);
		assert!(
			diag.items()[1]
				.message
				.contains("method `hidden_ctor` on `User` is private")
		);
		assert!(
			diag.items()[2]
				.message
				.contains("method `hidden_method` on `User` is private")
		);
	}

	#[test]
	fn enforces_definite_returns_and_warns_on_unreachable_code() {
		let mut fs = MemoryFs::default();
		fs.add(
			"/app/main.rix",
			r#"
				fn missing_else_tail(flag: Bool) -> Int {
					if flag {
						return 1;
					}
				}

				fn missing_return_stmt(flag: Bool) -> Int {
					if flag {
						return 1;
					}
					var x = 0;
				}

				fn valid_branches(flag: Bool) -> Int {
					if flag {
						return 1;
					} else {
						return 2;
					}
				}

				fn with_dead_code() -> Int {
					return 10;
					final x = 20;
					x
				}

				fn fallible_unit() throws Str {}

				fn main() -> Int { 0 }
			"#,
		);

		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();
		let graph = load_graph(
			Path::new("/app/main.rix"),
			&LoaderConfig::default(),
			&fs,
			&mut sources,
			&mut diag,
		)
			.expect("graph loads");

		let _ = analyze_graph(&graph, &sources, &mut diag);
		assert_eq!(diag.error_count(), 2);
		assert!(
			diag.items()[0]
				.message
				.contains("mismatched types: expected `Int`, found `Unit`")
		);
		assert!(
			diag.items()[1]
				.message
				.contains("missing return value: expected `Int`")
		);
		assert!(
			diag
				.items()
				.iter()
				.any(|d| d.severity == crate::diagnostics::Severity::Warning
					&& d.message.contains("unreachable code"))
		);
	}
}
