use rix_abi::{HeapKind, Mangler};

use crate::FxIndexSet;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{ItableLayout, RixModule, RixProcedure, RixTerm};
use crate::frontend::ParsedUnit;
use crate::frontend::ast::{AstRepo, FnDecl, ItemKind, Param, Symbol};
use crate::frontend::semantic::check::types::CheckedModule;
use crate::frontend::semantic::collect::syms::ImplInfo;
use crate::frontend::semantic::collect::types::{OPTION_ENUM_ID, RESULT_ENUM_ID, TypeId, TypeKind};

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

	pub fn lower(mut self, parsed_unit: &ParsedUnit, resolved: &CheckedModule) -> RixModule {
		self.module.structs = resolved.struct_layouts.clone();
		self.module.itables = build_itables(&parsed_unit.ast, resolved);

		let self_sym = parsed_unit.ast.lookup("self");

		for &item_id in &parsed_unit.program.items {
			match &parsed_unit.ast[item_id].kind {
				ItemKind::Fn(decl) => {
					let proc = self.lower_fn(
						&parsed_unit.ast,
						resolved,
						decl,
						parsed_unit.ast.resolve(decl.name).to_string(),
						None,
						resolved.fn_sigs[&decl.name].ret_type,
					);
					self.module.functions.push(proc);
				}
				ItemKind::Impl(impl_decl) => {
					let target_str = parsed_unit.ast.resolve(impl_decl.target_type);

					for method in &impl_decl.methods {
						let method_str = parsed_unit.ast.resolve(method.name);
						let mangled_name = match impl_decl.interface_name {
							Some(iface_sym) => {
								Mangler::impl_method_id(target_str, parsed_unit.ast.resolve(iface_sym), method_str)
									.to_string()
							}
							None => Mangler::inherent_method_id(target_str, method_str).to_string(),
						};
						let ret_ty = resolved
							.impl_blocks
							.iter()
							.find(|imp| imp.span == impl_decl.span)
							.and_then(|imp| imp.methods.get(&method.name))
							.expect("method signature must be collected")
							.ret_type;
						let proc = self.lower_fn(
							&parsed_unit.ast,
							resolved,
							method,
							mangled_name,
							self_sym,
							ret_ty,
						);
						self.module.functions.push(proc);
					}
				}
				_ => {}
			}
		}

		self.module
	}

	fn lower_fn(
		&mut self,
		ast: &AstRepo,
		resolved: &CheckedModule,
		decl: &FnDecl,
		proc_name: String,
		self_sym: Option<Symbol>,
		ret_ty: TypeId,
	) -> RixProcedure {
		let mut builder = RixProcedureBuilder::new(ast, resolved, &mut self.module, proc_name);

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
				match resolved.types.kind(ret_ty) {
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

fn build_itables(ast: &AstRepo, resolved: &CheckedModule) -> Vec<ItableLayout> {
	resolved
		.impl_blocks
		.iter()
		.filter_map(|imp| lower_itable(ast, resolved, imp))
		.collect()
}

fn lower_itable(ast: &AstRepo, resolved: &CheckedModule, imp: &ImplInfo) -> Option<ItableLayout> {
	let (heap_kind, concrete_type_id) = match resolved.types.kind(imp.target_ty) {
		TypeKind::Struct(id) => (HeapKind::Struct as u8, id),
		TypeKind::Enum(id) => (HeapKind::Enum as u8, u32::from(id)),
		_ => return None,
	};

	let target_str = ast.resolve(imp.target_type);

	match imp.interface_name {
		Some(iface_sym) => {
			let iface_info = resolved.interface_defs.get(&iface_sym)?;
			let iface_str = ast.resolve(iface_sym);

			let mut methods = Vec::with_capacity(iface_info.methods.len());
			let mut method_names = Vec::with_capacity(iface_info.methods.len());
			for &method_sym in iface_info.methods.keys() {
				let method_str = ast.resolve(method_sym);
				methods.push(Mangler::impl_method_id(target_str, iface_str, method_str).to_string());
				method_names.push(method_str.to_string());
			}

			Some(ItableLayout {
				target_type: target_str.to_string(),
				interface_name: iface_str.to_string(),
				heap_kind,
				concrete_type_id,
				interface_id: iface_info.interface_id,
				methods,
				method_names,
			})
		}
		None => {
			let mut methods = Vec::new();
			let mut method_names = Vec::new();
			for &method_sym in imp.methods.keys() {
				// Only `self`-receiver methods are eligible for dynamic method dispatch.
				if !resolved
					.inherent_methods
					.contains_key(&(imp.target_ty, method_sym))
				{
					continue;
				}
				let method_str = ast.resolve(method_sym);
				methods.push(Mangler::inherent_method_id(target_str, method_str).to_string());
				method_names.push(method_str.to_string());
			}

			if methods.is_empty() {
				return None;
			}

			Some(ItableLayout {
				target_type: target_str.to_string(),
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
