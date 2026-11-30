mod decls;
mod impls;

use rustc_hash::FxHashMap;
use typed_index_collections::{TiVec, ti_vec};

use crate::diagnostics::{DiagBag, SemaError, SourceMap};
use crate::parser::frontend::ast::{ImportKind, ItemId, ItemKind, Param, Span, Symbol, TypeAnn};
use crate::sema::defs::{DefId, DefRegistry, InterfaceId, ModuleScope};
use crate::sema::loader::{ModuleGraph, ModuleId};
use crate::sema::types::{TypeId, resolve_type_ann};

pub struct CollectedGraph {
	pub registry: DefRegistry,
	pub scopes: TiVec<ModuleId, ModuleScope>,
}

pub(crate) struct GraphCollector<'a> {
	pub graph: &'a ModuleGraph,
	pub sources: &'a SourceMap,
	pub diag: &'a mut DiagBag,
	pub registry: DefRegistry,
	pub scopes: TiVec<ModuleId, ModuleScope>,
	pub local_items: FxHashMap<(ModuleId, ItemId), DefId>,
}

pub fn collect_graph(
	graph: &ModuleGraph,
	sources: &SourceMap,
	diag: &mut DiagBag,
) -> CollectedGraph {
	let mod_count = graph.modules.len();
	let mut collector = GraphCollector {
		graph,
		sources,
		diag,
		registry: DefRegistry::new(),
		scopes: ti_vec![ModuleScope::default(); mod_count],
		local_items: FxHashMap::default(),
	};

	collector.run();
	CollectedGraph {
		registry: collector.registry,
		scopes: collector.scopes,
	}
}

impl<'a> GraphCollector<'a> {
	fn run(&mut self) {
		// Pass 1: Pre-register all nominal types & free functions across all modules.
		for &mod_id in &self.graph.order {
			self.preregister_module(mod_id);
		}

		// Pass 2: Resolve `import` items and bind visible (`pub`) symbols into each ModuleScope.
		for &mod_id in &self.graph.order {
			self.process_module_imports(mod_id);
		}

		// Pass 3: Resolve struct fields, enum variants, interface signatures, and fn signatures.
		for &mod_id in &self.graph.order {
			self.resolve_module_decls(mod_id);
		}

		// Pass 4: Validate inherent and interface `impl` blocks across modules.
		let mut seen_impls: FxHashMap<(InterfaceId, TypeId), Span> = FxHashMap::default();
		for &mod_id in &self.graph.order {
			let impls: Vec<_> = self
				.graph
				.module(mod_id)
				.parsed
				.program
				.items
				.iter()
				.filter_map(|&id| match &self.graph.module(mod_id).parsed.ast[id].kind {
					ItemKind::Impl(decl) => Some(decl.clone()),
					_ => None,
				})
				.collect();

			for decl in impls {
				self.register_impl(mod_id, &decl, &mut seen_impls);
			}
		}

		self.verify_entry_point();
	}

	fn process_module_imports(&mut self, mod_id: ModuleId) {
		let unit = self.graph.module(mod_id);
		let import_targets: FxHashMap<ItemId, ModuleId> = unit
			.imports
			.iter()
			.map(|ri| (ri.item_id, ri.target))
			.collect();

		let import_items: Vec<ItemId> = unit
			.parsed
			.program
			.items
			.iter()
			.copied()
			.filter(|&id| matches!(unit.parsed.ast[id].kind, ItemKind::Import(_)))
			.collect();

		for item_id in import_items {
			let Some(&target_id) = import_targets.get(&item_id) else {
				continue;
			};
			let decl = match &self.graph.module(mod_id).parsed.ast[item_id].kind {
				ItemKind::Import(d) => d.clone(),
				_ => unreachable!(),
			};

			match &decl.kind {
				ImportKind::Module { alias } => {
					let Some(local_sym) =
						alias.or_else(|| self.graph.interner.get(decl.default_binding_name()))
					else {
						continue;
					};
					if self.scopes[mod_id]
						.modules
						.insert(local_sym, target_id)
						.is_some()
					{
						self.emit_in(
							mod_id,
							SemaError::DuplicateImportBinding {
								name: self.sym_name(local_sym).to_string(),
								span: decl.span,
							},
						);
					}
				}
				ImportKind::Named(items) => {
					let target_module_name = self.sources.name(target_id).to_string();
					for item in items {
						let local_sym = item.alias.unwrap_or(item.name);
						let orig_str = self.sym_name(item.name).to_string();

						let Some(&(def_id, is_pub, def_span)) =
							self.scopes[target_id].declared_items.get(&item.name)
						else {
							self.emit_in(
								mod_id,
								SemaError::UnresolvedImportItem {
									name: orig_str,
									module: target_module_name.clone(),
									span: item.span,
								},
							);
							continue;
						};

						if !is_pub {
							self.emit_in(
								mod_id,
								SemaError::PrivateImportItem {
									name: orig_str,
									module: target_module_name.clone(),
									span: item.span,
									defined_at: def_span,
								},
							);
							continue;
						}

						match def_id {
							DefId::Fn(fn_id) => {
								if self.scopes[mod_id].values.contains_key(&local_sym) {
									self.emit_in(
										mod_id,
										SemaError::DuplicateImportBinding {
											name: self.sym_name(local_sym).to_string(),
											span: item.span,
										},
									);
								} else {
									self.scopes[mod_id].values.insert(local_sym, fn_id);
								}
							}
							DefId::Struct(_) | DefId::Enum(_) | DefId::Interface(_) => {
								if self.scopes[mod_id].types.contains_key(&local_sym) {
									self.emit_in(
										mod_id,
										SemaError::DuplicateImportBinding {
											name: self.sym_name(local_sym).to_string(),
											span: item.span,
										},
									);
								} else {
									self.scopes[mod_id].types.insert(local_sym, def_id);
								}
							}
						}
					}
				}
			}
		}
	}

	fn verify_entry_point(&mut self) {
		let entry = self.graph.entry;
		let main_fn = self
			.graph
			.interner
			.get("main")
			.and_then(|sym| self.scopes[entry].values.get(&sym).copied());

		match main_fn {
			Some(fn_id) => {
				let sig = &self.registry.fn_def(fn_id).info;
				if !sig.params.is_empty() {
					self.emit_in(
						entry,
						SemaError::InvalidMainArity {
							found: sig.params.len(),
							span: sig.span,
						},
					);
				}
			}
			None => {
				self.emit_in(entry, SemaError::MissingEntryPoint);
			}
		}
	}

	#[inline]
	pub(super) fn sym_name(&self, sym: Symbol) -> &'a str {
		self.graph.interner.resolve(&sym)
	}

	#[inline]
	pub(super) fn ty_name(&self, id: TypeId) -> String {
		self.registry.types.display(id, &self.graph.interner)
	}

	#[inline]
	pub(super) fn emit_in(&mut self, mod_id: ModuleId, err: SemaError) {
		self.diag.emit_in(mod_id, err);
	}

	pub(super) fn def_span(&self, def: DefId) -> Span {
		match def {
			DefId::Struct(id) => self.registry.struct_def(id).meta.span,
			DefId::Enum(id) => self.registry.enum_def(id).meta.span,
			DefId::Interface(id) => self.registry.interface_def(id).meta.span,
			DefId::Fn(id) => self.registry.fn_def(id).meta.span,
		}
	}

	pub(super) fn resolve_ann(&mut self, mod_id: ModuleId, ann: &TypeAnn) -> TypeId {
		let scope = &self.scopes[mod_id];
		let mut errors = Vec::new();
		let ty = resolve_type_ann(
			&self.graph.interner,
			ann,
			&|sym| scope.lookup_nominal(sym),
			&mut self.registry.types,
			&mut errors,
		);
		for err in errors {
			self.emit_in(mod_id, err);
		}
		ty
	}

	pub(super) fn collect_method_params(
		&mut self,
		mod_id: ModuleId,
		raw_params: &[Param],
	) -> (bool, Vec<TypeId>) {
		let mut has_self = false;
		let mut params = Vec::with_capacity(raw_params.len());

		for (idx, param) in raw_params.iter().enumerate() {
			match param {
				Param::SelfParam { span } => {
					if idx == 0 {
						has_self = true;
					} else {
						self.emit_in(mod_id, SemaError::SelfNotFirstParam { span: *span });
					}
				}
				Param::Named { type_ann, .. } => {
					let ty = type_ann
						.as_ref()
						.map_or(TypeId::UNKNOWN, |ann| self.resolve_ann(mod_id, ann));
					params.push(ty);
				}
			}
		}

		(has_self, params)
	}

	pub(super) fn resolve_callable_return(
		&mut self,
		mod_id: ModuleId,
		ret_type: Option<&TypeAnn>,
		throws_type: Option<&TypeAnn>,
		default_ret: TypeId,
	) -> TypeId {
		let ok = match ret_type {
			Some(ann) => self.resolve_ann(mod_id, ann),
			None if throws_type.is_some() => TypeId::UNIT,
			None => default_ret,
		};
		match throws_type {
			Some(err_ann) => {
				let err = self.resolve_ann(mod_id, err_ann);
				self.registry.types.intern_result(ok, err)
			}
			None => ok,
		}
	}
}

#[cfg(test)]
mod tests {
	use std::io;
	use std::path::{Path, PathBuf};

	use rustc_hash::FxHashMap;

	use super::*;
	use crate::diagnostics::{FileId, SourceBuffer};
	use crate::sema::loader::fs::FileProvider;
	use crate::sema::loader::{LoaderConfig, load_graph};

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
	fn collects_cross_module_types_imports_and_mangled_names() {
		let mut fs = MemoryFs::default();
		fs.add(
			"/app/users/db.rix",
			r#"
				pub struct User { id: Int }
				impl User {
					pub fn new(id: Int) -> User { User { id: id } }
					fn secret(self) -> Int { self.id }
				}
				pub fn fetch(id: Int) -> User { User::new(id) }
				fn private_helper() {}
			"#,
		);
		fs.add(
			"/app/main.rix",
			r#"
				import "users/db";
				import { User, fetch as load_user } from "users/db";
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
		assert!(!diag.has_errors());

		let collected = collect_graph(&graph, &sources, &mut diag);
		assert!(!diag.has_errors(), "unexpected errors: {:?}", diag.items());

		let db_sym = graph.interner.get("db").unwrap();
		let user_sym = graph.interner.get("User").unwrap();
		let load_sym = graph.interner.get("load_user").unwrap();

		assert_eq!(collected.scopes[graph.entry].modules[&db_sym], FileId(1));
		assert!(collected.scopes[graph.entry].types.contains_key(&user_sym));
		let fn_id = collected.scopes[graph.entry].values[&load_sym];
		assert_eq!(
			collected.registry.fn_def(fn_id).info.mangled_name,
			"users$db$fetch"
		);
	}

	#[test]
	fn rejects_importing_private_or_missing_items() {
		let mut fs = MemoryFs::default();
		fs.add("/app/lib.rix", "fn secret() {}");
		fs.add(
			"/app/main.rix",
			r#"
				import { secret, missing } from "lib";
				fn main() {}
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

		let _ = collect_graph(&graph, &sources, &mut diag);
		assert_eq!(diag.error_count(), 2);
		assert!(diag.items()[0].message.contains("is private"));
		assert!(diag.items()[1].message.contains("cannot find `missing`"));
	}
}
