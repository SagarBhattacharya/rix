pub mod provider;
pub mod config;
pub mod module;
pub mod resolve;
pub mod graph;

#[cfg(test)]
mod tests {
	use std::path::{Path, PathBuf};
	use crate::diagnostics::{DiagBag, FileId, SourceMap};
	use crate::sema::loader::config::LoaderConfig;
	use crate::sema::loader::module::ModuleGraph;
	use super::provider::memory::MemoryFileProvider;
	
	#[test]
	fn loads_diamond_imports_with_canonical_paths_and_shared_symbols() {
		let mut fs = MemoryFileProvider::default();
		fs.add("/stdlib/io.rix", "pub fn print_line() {}");
		fs.add(
			"/app/shared/util.rix",
			"import \"std/io\";\npub fn helper() -> Int { 1 }",
		);
		fs.add(
			"/app/users/db.rix",
			"import \"../shared/util\";\npub fn fetch() -> Int { 2 }",
		);
		fs.add(
			"/app/main.rix",
			r#"
				import "users/db";
				import { helper } from "package/shared/util";
				fn main() -> Int { 0 }
			"#,
		);

		let cfg = LoaderConfig {
			std_root: Some(PathBuf::from("/stdlib")),
			package_root: Some(PathBuf::from("/app")),
		};
		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();

		let graph = ModuleGraph::load(
			Path::new("/app/main.rix"),
			&cfg,
			&fs,
			&mut sources,
			&mut diag,
		).expect("graph should load");

		assert!(!diag.has_errors(), "unexpected errors: {:?}", diag.items());
		assert_eq!(graph.modules.len(), 4);
		assert_eq!(*graph.order.last().unwrap(), graph.entry);

		let paths: Vec<&str> = graph
			.modules
			.iter()
			.map(|m| m.canonical_path.as_str())
			.collect();
		assert_eq!(paths, vec!["main", "users$db", "shared$util", "std$io"]);

		// Shared Rodeo produces identical Symbol handles across separate files.
		let sym_in_util = graph.modules[FileId(2)]
			.parsed
			.ast
			.lookup("helper")
			.unwrap();
		let sym_in_main = graph.modules[FileId(0)]
			.parsed
			.ast
			.lookup("helper")
			.unwrap();
		assert_eq!(sym_in_util, sym_in_main);
	}

	#[test]
	fn detects_import_cycles_and_tags_file_id() {
		let mut fs = MemoryFileProvider::default();
		fs.add("/app/a.rix", "import \"b\";\nfn main() {}");
		fs.add("/app/b.rix", "import \"a\";");

		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();
		let _ = ModuleGraph::load(
			Path::new("/app/a.rix"),
			&LoaderConfig::default(),
			&fs,
			&mut sources,
			&mut diag,
		);

		assert_eq!(diag.error_count(), 1);
		assert_eq!(diag.items()[0].file, FileId(1));
		assert!(diag.items()[0].message.contains("import cycle detected"));
	}

	#[test]
	fn reports_missing_package_root_and_imported_syntax_errors() {
		let mut fs = MemoryFileProvider::default();
		fs.add("/app/broken.rix", "fn bad( {}");
		fs.add(
			"/app/main.rix",
			"import \"broken\";\nimport \"package/core\";\nfn main() {}",
		);

		let mut sources = SourceMap::new();
		let mut diag = DiagBag::new();
		let _ = ModuleGraph::load(
			Path::new("/app/main.rix"),
			&LoaderConfig::default(),
			&fs,
			&mut sources,
			&mut diag,
		);

		assert_eq!(diag.error_count(), 2);
		assert_eq!(diag.items()[0].file, FileId(1));
		assert_eq!(diag.items()[1].file, FileId(0));
		assert!(diag.items()[1].message.contains("RIX_PACKAGE_PATH"));
	}
}
