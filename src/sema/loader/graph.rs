use std::path::{Path, PathBuf};
use lasso::Rodeo;
use rustc_hash::FxHashMap;
use typed_index_collections::TiVec;
use crate::diagnostics::{DiagBag, LoadError, SourceMap};
use crate::parser::frontend::ast::{ItemId, ItemKind, Span};
use crate::parser::Parser;
use crate::sema::loader::config::LoaderConfig;
use crate::sema::loader::provider::FileProvider;
use crate::sema::loader::module::{ModuleId, ModuleUnit, ResolvedImport};
use crate::sema::loader::resolve::{resolve_import, ResolvedTarget};

pub(super) struct GraphLoader<'a> {
	pub(super) config: &'a LoaderConfig,
	pub(super) provider: &'a dyn FileProvider,
	pub(super) sources: &'a mut SourceMap,
	pub(super) diag: &'a mut DiagBag,
	pub(super) entry_root: PathBuf,
	pub(super) interner: Rodeo,
	pub(super) by_path: FxHashMap<PathBuf, ModuleId>,
	pub(super) modules: TiVec<ModuleId, ModuleUnit>,
	pub(super) visiting: Vec<ModuleId>,
	pub(super) order: Vec<ModuleId>,
}

impl GraphLoader<'_> {
	pub(super) fn load_file(
		&mut self,
		fs_path: &Path,
		display_name: &str,
		canonical_path: String,
		import_span: Span,
	) -> Option<ModuleId> {
		if let Some(&existing) = self.by_path.get(fs_path) {
			if let Some(cycle_start) =
				self.visiting.iter().position(|&id| id == existing)
			{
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
			Ok(buffer) => buffer,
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

		let parsed = Parser::parse(id, &buffer, &mut self.interner, self.diag);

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
			.filter_map(|&item_id| {
				match &self.modules[id].parsed.ast[item_id].kind {
					ItemKind::Import(decl) => Some((
						item_id,
						decl.path.clone(),
						decl.path_span,
					)),
					_ => None,
				}
			})
			.collect();

		let prev_file = self.diag.current_file();
		self.diag.set_current_file(id);

		let mut resolved_imports =
			Vec::with_capacity(import_specs.len());

		for (item_id, raw_path, path_span) in import_specs {
			let Some(target) = self.resolve_import(
				fs_path,
				&raw_path,
				path_span,
			) else {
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
		resolve_import(
			self.config,
			self.provider,
			&self.entry_root,
			importer_path,
			raw_path,
			span,
			self.diag,
		)
	}
}