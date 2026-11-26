use std::collections::HashMap;
use indexmap::IndexSet;
use rix_abi::RuntimeFn;

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixModule, RixTerm};
use crate::frontend::ast::{ItemKind, Param, Program, Span};

mod proc;
mod expr;
mod stmt;
mod ctrl;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerError {
	pub message: String,
	pub span: Span,
}

pub struct RixModuleBuilder {
	module: RixModule,
}

impl RixModuleBuilder {
	pub fn new() -> Self {
		Self {
			module: RixModule {
				functions: Vec::new(),
				string_literals: IndexSet::new(),
			},
		}
	}

	pub fn lower(
		mut self,
		program: &Program,
	) -> Result<RixModule, LowerError> {
		let fn_arities = Self::collect_signatures(program)?;

		for item in &program.items {
			let ItemKind::Fn(decl) = &item.kind else {
				continue;
			};

			let func = {
				let mut builder = RixProcedureBuilder::new(
					&mut self.module,
					&fn_arities,
					decl.name.clone(),
				);

				let entry = builder.new_block("entry");
				builder.switch_to(entry);

				for param in &decl.params {
					let Param::Named { name, span, .. } = param else {
						return Err(LowerError {
							message: "`self` parameters are unsupported in Slice 1".into(),
							span: decl.span,
						});
					};

					if builder.is_declared_in_current(name) {
						return Err(LowerError {
							message: format!("duplicate parameter `{name}`"),
							span: *span,
						});
					}

					builder.add_param(name);
				}

				if let Some(tail) = builder.lower_block(&decl.body)? {
					builder.seal_block(RixTerm::Return(tail));
				}

				builder.finish()
			};

			self.module.functions.push(func);
		}

		Ok(self.module)
	}

	fn collect_signatures(program: &Program) -> Result<HashMap<String, usize>, LowerError> {
		let mut fn_arities = HashMap::new();

		for item in &program.items {
			match &item.kind {
				ItemKind::Fn(decl) => {
					if RuntimeFn::from_builtin_name(&decl.name).is_some() {
						return Err(LowerError {
							message: format!("cannot redefine built-in function `{}`", decl.name),
							span: decl.span,
						});
					}

					if fn_arities.insert(decl.name.clone(), decl.params.len()).is_some() {
						return Err(LowerError {
							message: format!("duplicate function `{}`", decl.name),
							span: decl.span,
						});
					}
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

		match fn_arities.get("main") {
			Some(&0) => Ok(fn_arities),
			Some(&n) => Err(LowerError {
				message: format!("`main` must take 0 arguments, found {n}"),
				span: Span::default(),
			}),
			None => Err(LowerError {
				message: "missing entry point `fn main()`".into(),
				span: Span::default(),
			}),
		}
	}
}