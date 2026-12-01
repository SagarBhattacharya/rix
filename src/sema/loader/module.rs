use std::path::{Path, PathBuf};
use std::sync::Arc;

use lasso::Rodeo;
use rustc_hash::FxHashMap;
use typed_index_collections::TiVec;

use crate::diagnostics::{DiagBag, FileId, LoadError, SourceMap};
use crate::parser::frontend::ast::{ItemId, Span};
use crate::parser::ParsedUnit;
use crate::sema::loader::config::LoaderConfig;
use crate::sema::loader::provider::FileProvider;
use crate::sema::loader::graph::GraphLoader;

pub type ModuleId = FileId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedImport {
	pub item_id: ItemId,
	pub target: ModuleId,
}

#[derive(Debug, Clone)]
pub struct ModuleUnit {
	pub id: ModuleId,
	/// Deterministic logical module path used for mangling.
	pub canonical_path: String,
	pub fs_path: PathBuf,
	pub parsed: ParsedUnit,
	pub imports: Vec<ResolvedImport>,
}

#[derive(Debug, Clone)]
pub struct ModuleGraph {
	pub entry: ModuleId,
	pub modules: TiVec<ModuleId, ModuleUnit>,
	/// Topological order: dependencies before dependents; entry is last.
	pub order: Vec<ModuleId>,
	pub interner: Arc<Rodeo>,
}

impl ModuleGraph {
	#[inline]
	pub fn module(&self, id: ModuleId) -> &ModuleUnit {
		&self.modules[id]
	}

	pub fn load(
		entry_path: &Path,
		config: &LoaderConfig,
		provider: &dyn FileProvider,
		sources: &mut SourceMap,
		diag: &mut DiagBag,
	) -> Option<ModuleGraph> {
		let canonical_entry = match provider.canonicalize(entry_path) {
			Ok(path) => path,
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
}
