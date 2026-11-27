use indexmap::IndexSet;

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixModule, RixTerm};
use crate::frontend::ast::{AstRepo, ItemKind, Param, Program};
use crate::frontend::semantic::tables::ResolvedModule;

mod proc;
mod expr;
mod stmt;
mod ctrl;
mod patt;

#[derive(Debug, Clone)]
pub struct RixModuleBuilder {
	module: RixModule,
}

impl RixModuleBuilder {
	pub fn new() -> Self {
		Self {
			module: RixModule {
				structs: Vec::new(),
				functions: Vec::new(),
				string_literals: IndexSet::new(),
			},
		}
	}

	pub fn lower(
		mut self,
		ast: &AstRepo,
		resolved: &ResolvedModule,
		program: &Program,
	) -> RixModule {
		self.module.structs = resolved.struct_layouts.clone();

		for &item_id in &program.items {
			let ItemKind::Fn(decl) = &ast[item_id].kind else {
				continue;
			};

			let proc = {
				let mut builder = RixProcedureBuilder::new(
					ast,
					resolved,
					&mut self.module,
					ast.resolve(decl.name).to_string(),
				);

				let entry = builder.new_block("entry");
				builder.switch_to(entry);

				for param in &decl.params {
					if let Param::Named { name, .. } = param {
						builder.add_param(*name);
					}
				}

				if let Some(tail) = builder.lower_block(&decl.body) {
					builder.seal_block(RixTerm::Return(tail));
				}

				builder.finish()
			};
			self.module.functions.push(proc);
		}

		self.module
	}
}

impl Default for RixModuleBuilder {
	fn default() -> Self {
		Self::new()
	}
}