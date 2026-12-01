use lasso::Rodeo;
use rix_abi::HeapKind;

use crate::FxIndexSet;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{ItableLayout, RixModule, RixProcedure, RixTerm};
use crate::parser::frontend::ast::{AstRepo, FnDecl, ItemId, ItemKind, Param, Symbol};
use crate::sema::check::types::{CheckedGraph, CheckedModule};
use crate::sema::defs::{DefRegistry, ImplInfo, StructId};
use crate::sema::loader::module::{ModuleGraph, ModuleId};
use crate::sema::types::{OPTION_ENUM_ID, RESULT_ENUM_ID, TypeId, TypeKind};

mod ctrl;
mod expr;
mod patt;
mod proc;
mod stmt;

#[derive(Debug, Clone)]
pub struct RixModuleBuilder {
	module: RixModule,
}

impl RixModuleBuilder {
	pub fn new() -> Self {
		Self {
			module: RixModule {
				structs: Vec::new(),
				itables: Vec::new(),
				functions: Vec::new(),
				string_literals: FxIndexSet::default(),
			},
		}
	}

	pub fn lower_graph(mut self, graph: &ModuleGraph, checked_graph: &CheckedGraph) -> RixModule {
		let registry = &checked_graph.registry;
		self.module.structs = registry.struct_layouts.clone();
		self.module.itables = build_itables(&graph.interner, registry);

		let self_sym = graph.interner.get("self");

		for &mod_id in &graph.order {
			let unit = graph.module(mod_id);
			let resolved = &checked_graph.modules[mod_id];
			self.lower_module_unit(
				mod_id,
				&graph.interner,
				&unit.parsed.ast,
				&unit.parsed.program.items,
				registry,
				resolved,
				self_sym,
			);
		}

		self.module
	}

	#[allow(clippy::too_many_arguments)]
	fn lower_module_unit(
		&mut self,
		mod_id: ModuleId,
		interner: &Rodeo,
		ast: &AstRepo,
		items: &[ItemId],
		registry: &DefRegistry,
		resolved: &CheckedModule,
		self_sym: Option<Symbol>,
	) {
		for &item_id in items {
			match &ast[item_id].kind {
				ItemKind::Fn(decl) => {
					let Some(def) = registry
						.fns
						.iter()
						.find(|f| f.meta.module == mod_id && f.meta.span == decl.span)
					else {
						continue;
					};
					let proc = self.lower_fn(
						interner,
						ast,
						registry,
						resolved,
						decl,
						def.info.mangled_name.clone(),
						None,
						def.info.ret_type,
					);
					self.module.functions.push(proc);
				}
				ItemKind::Impl(impl_decl) => {
					let Some(imp) = registry
						.impl_blocks
						.iter()
						.find(|b| b.module == mod_id && b.span == impl_decl.span)
					else {
						continue;
					};

					for method in &impl_decl.methods {
						let Some(sig) = imp.methods.get(&method.name) else {
							continue;
						};
						let proc = self.lower_fn(
							interner,
							ast,
							registry,
							resolved,
							method,
							sig.mangled_name.clone(),
							self_sym,
							sig.ret_type,
						);
						self.module.functions.push(proc);
					}
				}
				_ => {}
			}
		}
	}

	#[allow(clippy::too_many_arguments)]
	fn lower_fn(
		&mut self,
		interner: &Rodeo,
		ast: &AstRepo,
		registry: &DefRegistry,
		resolved: &CheckedModule,
		decl: &FnDecl,
		proc_name: String,
		self_sym: Option<Symbol>,
		ret_ty: TypeId,
	) -> RixProcedure {
		let mut builder = RixProcedureBuilder::new(
			interner,
			ast,
			registry,
			resolved,
			&mut self.module,
			proc_name,
		);

		let entry = builder.new_block("entry");
		builder.switch_to(entry);

		for param in &decl.params {
			match param {
				Param::SelfParam { .. } => {
					let sym = self_sym.expect("`self` symbol must be interned when lowering impl method");
					builder.add_param(sym);
				}
				Param::Named { name, .. } => {
					builder.add_param(*name);
				}
			}
		}

		if let Some(mut tail) = builder.lower_block(&decl.body) {
			if decl.body.tail_expr.is_none() {
				match registry.types.kind(ret_ty) {
					TypeKind::Option(inner) if inner == TypeId::UNIT => {
						tail = builder.lower_enum_values(OPTION_ENUM_ID, 0, vec![tail]);
					}
					TypeKind::Result { ok, .. } if ok == TypeId::UNIT => {
						tail = builder.lower_enum_values(RESULT_ENUM_ID, 0, vec![tail]);
					}
					_ => {}
				}
			}
			builder.seal_block(RixTerm::Return(tail));
		}

		builder.finish()
	}
}

fn build_itables(interner: &Rodeo, registry: &DefRegistry) -> Vec<ItableLayout> {
	registry
		.impl_blocks
		.iter()
		.filter_map(|imp| lower_itable(interner, registry, imp))
		.collect()
}

fn lower_itable(interner: &Rodeo, registry: &DefRegistry, imp: &ImplInfo) -> Option<ItableLayout> {
	let (heap_kind, concrete_type_id, canonical_target) = match registry.types.kind(imp.target_ty) {
		TypeKind::Struct(id) => (
			HeapKind::Struct as u8,
			id,
			registry.struct_layouts[StructId(id).index()].name.clone(),
		),
		TypeKind::Enum(id) => (
			HeapKind::Enum as u8,
			u32::from(id),
			format!("enum_{id}_{}", interner.resolve(&imp.target_type)),
		),
		_ => return None,
	};

	match imp.interface_id {
		Some(iface_id) => {
			let iface_def = registry.interface_def(iface_id);
			let iface_str = format!(
				"iface_{}_{}",
				iface_id.0,
				interner.resolve(&iface_def.meta.name)
			);

			let mut methods = Vec::with_capacity(iface_def.info.methods.len());
			let mut method_names = Vec::with_capacity(iface_def.info.methods.len());
			for &method_sym in iface_def.info.methods.keys() {
				let sig = imp.methods.get(&method_sym)?;
				methods.push(sig.mangled_name.clone());
				method_names.push(interner.resolve(&method_sym).to_string());
			}

			Some(ItableLayout {
				target_type: canonical_target,
				interface_name: iface_str,
				heap_kind,
				concrete_type_id,
				interface_id: iface_id.0,
				methods,
				method_names,
			})
		}
		None => {
			let mut methods = Vec::new();
			let mut method_names = Vec::new();
			for (&method_sym, sig) in &imp.methods {
				// Only `self`-receiver methods are eligible for dynamic method dispatch.
				if !registry
					.inherent_methods
					.contains_key(&(imp.target_ty, method_sym))
				{
					continue;
				}
				methods.push(sig.mangled_name.clone());
				method_names.push(interner.resolve(&method_sym).to_string());
			}

			if methods.is_empty() {
				return None;
			}

			Some(ItableLayout {
				target_type: canonical_target,
				interface_name: "inherent".to_string(),
				heap_kind,
				concrete_type_id,
				interface_id: u32::MAX,
				methods,
				method_names,
			})
		}
	}
}

impl Default for RixModuleBuilder {
	fn default() -> Self {
		Self::new()
	}
}
