pub mod fs;

use std::env;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use lasso::Rodeo;
use rustc_hash::FxHashMap;
use typed_index_collections::TiVec;

use crate::diagnostics::{DiagBag, FileId, LoadError, SourceMap};
use crate::parser::frontend::ast::{ItemId, ItemKind, Span};
use crate::parser::{ParsedUnit, parse_file_shared};
use fs::FileProvider;

pub type ModuleId = FileId;

#[derive(Debug, Clone, Default)]
pub struct LoaderConfig {
	pub std_root: Option<PathBuf>,
	pub package_root: Option<PathBuf>,
}

impl LoaderConfig {
	pub fn from_env() -> Self {
		let std_root = env::var_os("RIX_STD_PATH")
			.map(PathBuf::from)
			.or_else(|| Some(PathBuf::from("std")));
		let package_root = env::var_os("RIX_PACKAGE_PATH").map(PathBuf::from);
		Self {
			std_root,
			package_root,
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImport {
	pub item_id: ItemId,
	pub target: ModuleId,
}

#[derive(Debug, Clone)]
pub struct ModuleUnit {
	pub id: ModuleId,
	/// Deterministic logical module path used for mangling (`main`, `std$io`, `users$db`).
	pub canonical_path: String,
	pub fs_path: PathBuf,
	pub parsed: ParsedUnit,
	pub imports: Vec<ResolvedImport>,
}

#[derive(Debug, Clone)]
pub struct ModuleGraph {
	pub entry: ModuleId,
	pub modules: TiVec<ModuleId, ModuleUnit>,
	/// Topological order (dependencies before dependents; `entry` is last).
	pub order: Vec<ModuleId>,
	pub interner: Arc<Rodeo>,
}

impl ModuleGraph {
	#[inline]
	pub fn module(&self, id: ModuleId) -> &ModuleUnit {
		&self.modules[id]
	}
}

pub fn load_graph(
	entry_path: &Path,
	config: &LoaderConfig,
	provider: &dyn FileProvider,
	sources: &mut SourceMap,
	diag: &mut DiagBag,
) -> Option<ModuleGraph> {
	let canonical_entry = match provider.canonicalize(entry_path) {
		Ok(p) => p,
		Err(err) => {
			diag.emit(LoadError::IoError {
				path: entry_path.display().to_string(),
				reason: err.to_string(),
				span: Span::default(),
			});
			return None;
		}
	};

	let entry_root = canonical_entry
		.parent()
		.map(Path::to_path_buf)
		.unwrap_or_else(|| PathBuf::from("."));

	let mut loader = GraphLoader {
		config,
		provider,
		sources,
		diag,
		entry_root,
		interner: Rodeo::new(),
		by_path: FxHashMap::default(),
		modules: TiVec::new(),
		visiting: Vec::new(),
		order: Vec::new(),
	};

	let entry = loader.load_file(
		&canonical_entry,
		&entry_path.display().to_string(),
		"main".to_string(),
		Span::default(),
	)?;

	let shared_interner = Arc::new(loader.interner);
	for module in &mut loader.modules {
		module
			.parsed
			.ast
			.attach_interner(Arc::clone(&shared_interner));
	}

	Some(ModuleGraph {
		entry,
		modules: loader.modules,
		order: loader.order,
		interner: shared_interner,
	})
}

struct GraphLoader<'a> {
	config: &'a LoaderConfig,
	provider: &'a dyn FileProvider,
	sources: &'a mut SourceMap,
	diag: &'a mut DiagBag,
	entry_root: PathBuf,
	interner: Rodeo,
	by_path: FxHashMap<PathBuf, ModuleId>,
	modules: TiVec<ModuleId, ModuleUnit>,
	visiting: Vec<ModuleId>,
	order: Vec<ModuleId>,
}

impl GraphLoader<'_> {
	fn load_file(
		&mut self,
		fs_path: &Path,
		display_name: &str,
		canonical_path: String,
		import_span: Span,
	) -> Option<ModuleId> {
		if let Some(&existing) = self.by_path.get(fs_path) {
			if let Some(cycle_start) = self.visiting.iter().position(|&id| id == existing) {
				let mut chain: Vec<&str> = self.visiting[cycle_start..]
					.iter()
					.map(|&id| self.sources.name(id))
					.collect();
				chain.push(self.sources.name(existing));
				self.diag.emit(LoadError::ImportCycle {
					cycle: chain.join(" -> "),
					span: import_span,
				});
				return None;
			}
			return Some(existing);
		}

		let buffer = match self.provider.read_source(fs_path) {
			Ok(buf) => buf,
			Err(err) => {
				self.diag.emit(LoadError::IoError {
					path: display_name.to_string(),
					reason: err.to_string(),
					span: import_span,
				});
				return None;
			}
		};

		let id = self.sources.add(display_name, buffer.clone());
		debug_assert_eq!(id.0 as usize, self.modules.len());

		let parsed = parse_file_shared(id, &buffer, &mut self.interner, self.diag);

		self.by_path.insert(fs_path.to_path_buf(), id);
		self.modules.push(ModuleUnit {
			id,
			canonical_path,
			fs_path: fs_path.to_path_buf(),
			parsed,
			imports: Vec::new(),
		});

		self.visiting.push(id);

		let import_specs: Vec<(ItemId, String, Span)> = self.modules[id]
			.parsed
			.program
			.items
			.iter()
			.filter_map(
				|&item_id| match &self.modules[id].parsed.ast[item_id].kind {
					ItemKind::Import(decl) => Some((item_id, decl.path.clone(), decl.path_span)),
					_ => None,
				},
			)
			.collect();

		let prev_file = self.diag.current_file();
		self.diag.set_current_file(id);

		let mut resolved_imports = Vec::with_capacity(import_specs.len());
		for (item_id, raw_path, path_span) in import_specs {
			let Some(target) = self.resolve_import(fs_path, &raw_path, path_span) else {
				continue;
			};

			if let Some(target_id) = self.load_file(
				&target.fs_path,
				&target.display_name,
				target.canonical_path,
				path_span,
			) {
				resolved_imports.push(ResolvedImport {
					item_id,
					target: target_id,
				});
			}
		}

		self.diag.set_current_file(prev_file);
		self.visiting.pop();
		self.modules[id].imports = resolved_imports;
		self.order.push(id);
		Some(id)
	}

	fn resolve_import(
		&mut self,
		importer_path: &Path,
		raw_path: &str,
		span: Span,
	) -> Option<ResolvedTarget> {
		let (base_dir, rel_subpath, namespace) =
			if let Some(rest) = strip_namespace_prefix(raw_path, "std") {
				let root = self
					.config
					.std_root
					.clone()
					.unwrap_or_else(|| PathBuf::from("std"));
				(root, rest, ImportNamespace::Std)
			} else if let Some(rest) = strip_namespace_prefix(raw_path, "package") {
				let Some(root) = self.config.package_root.clone() else {
					self.diag.emit(LoadError::PackageRootUnset {
						path: raw_path.to_string(),
						span,
					});
					return None;
				};
				(root, rest, ImportNamespace::Package)
			} else {
				let parent = importer_path
					.parent()
					.map(Path::to_path_buf)
					.unwrap_or_else(|| PathBuf::from("."));
				(parent, raw_path, ImportNamespace::Local)
			};

		let stem_path = if rel_subpath.is_empty() {
			base_dir
		} else {
			base_dir.join(rel_subpath)
		};

		let file_candidate = append_rix_extension(&stem_path);
		let mod_candidate = stem_path.join("mod.rix");

		for candidate in [&file_candidate, &mod_candidate] {
			if self.provider.is_file(candidate)
				&& let Ok(canon) = self.provider.canonicalize(candidate)
			{
				let canonical_path = match namespace {
					ImportNamespace::Std => format_prefixed_module("std", rel_subpath),
					ImportNamespace::Package => format_prefixed_module("pkg", rel_subpath),
					ImportNamespace::Local => format_local_module(&self.entry_root, &stem_path),
				};
				return Some(ResolvedTarget {
					fs_path: canon,
					display_name: format!("{raw_path}.rix"),
					canonical_path,
				});
			}
		}

		let searched = format!(
			"`{}` or `{}`",
			file_candidate.display(),
			mod_candidate.display()
		);
		self.diag.emit(LoadError::ModuleNotFound {
			path: raw_path.to_string(),
			searched,
			span,
		});
		None
	}
}

enum ImportNamespace {
	Std,
	Package,
	Local,
}

struct ResolvedTarget {
	fs_path: PathBuf,
	display_name: String,
	canonical_path: String,
}

fn strip_namespace_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
	if path == prefix {
		Some("")
	} else {
		path
			.strip_prefix(prefix)
			.and_then(|rest| rest.strip_prefix('/'))
	}
}

fn append_rix_extension(path: &Path) -> PathBuf {
	let mut os = path.as_os_str().to_os_string();
	os.push(".rix");
	PathBuf::from(os)
}

fn format_prefixed_module(prefix: &str, rel_subpath: &str) -> String {
	let mut out = String::from(prefix);
	for comp in Path::new(rel_subpath).components() {
		if let Component::Normal(seg) = comp {
			out.push('$');
			out.push_str(&seg.to_string_lossy());
		}
	}
	out
}

fn format_local_module(entry_root: &Path, stem_path: &Path) -> String {
	let normalized = normalize_path(stem_path);
	let rel = normalized
		.strip_prefix(entry_root)
		.unwrap_or(normalized.as_path());

	let mut parts = Vec::new();
	for comp in rel.components() {
		match comp {
			Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
			Component::ParentDir => parts.push("up".to_string()),
			_ => {}
		}
	}
	if parts.is_empty() {
		"module".to_string()
	} else {
		parts.join("$")
	}
}

fn normalize_path(path: &Path) -> PathBuf {
	let mut out = PathBuf::new();
	for comp in path.components() {
		match comp {
			Component::CurDir => {}
			Component::ParentDir => {
				out.pop();
			}
			other => out.push(other),
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::diagnostics::SourceBuffer;
	use std::io;

	#[derive(Default)]
	struct MemoryFileProvider {
		files: FxHashMap<PathBuf, SourceBuffer>,
	}

	impl MemoryFileProvider {
		fn add(&mut self, path: &str, src: &str) {
			self
				.files
				.insert(normalize_path(Path::new(path)), SourceBuffer::from_str(src));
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
				.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
		}
	}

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

		let graph = load_graph(
			Path::new("/app/main.rix"),
			&cfg,
			&fs,
			&mut sources,
			&mut diag,
		)
		.expect("graph should load");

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
		let _ = load_graph(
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
		let _ = load_graph(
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
