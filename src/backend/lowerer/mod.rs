mod module;
mod function;
mod block_builder;

use crate::ast::{ItemKind, Program, Span};
use crate::backend::ir::IrModule;
use crate::backend::lowerer::function::FnLowerer;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerError {
	pub message: String,
	pub span: Span,
}

pub fn lower_program(program: &Program) -> Result<IrModule, LowerError> {
	ModuleLowerer::new().lower(program)
}

pub struct ModuleLowerer {
	module: IrModule,
}

impl ModuleLowerer {
	pub fn new() -> Self {
		Self {
			module: IrModule {
				functions: Vec::new(),
				string_literals: Vec::new(),
			},
		}
	}

	pub fn lower(mut self, program: &Program) -> Result<IrModule, LowerError> {
		for item in &program.items {
			match &item.kind {
				ItemKind::Fn(decl) => {
					let func = FnLowerer::lower_fn(&mut self.module, decl)?;
					self.module.functions.push(func);
				}
				ItemKind::Error => {
					return Err(LowerError {
						message: "cannot lower AST containing parse errors".into(),
						span: item.span,
					});
				}
				_ => {
					return Err(LowerError {
						message: "unsupported top-level item in Slice 1".into(),
						span: item.span,
					});
				}
			}
		}

		Ok(self.module)
	}

	#[allow(dead_code)]
	pub(super) fn intern_string(&mut self, value: String) -> usize {
		if let Some(idx) = self.module.string_literals.iter().position(|s| s == &value) {
			return idx;
		}
		let idx = self.module.string_literals.len();
		self.module.string_literals.push(value);
		idx
	}
}

impl Default for ModuleLowerer {
	fn default() -> Self {
		Self::new()
	}
}