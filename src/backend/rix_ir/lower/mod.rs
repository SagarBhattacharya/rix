use std::collections::{HashMap, HashSet};
use indexmap::IndexSet;
use rix_abi::RuntimeFn;

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixModule, RixTerm, StructLayout};
use crate::frontend::ast::{AstRepo, EnumDecl, ItemKind, Param, Program, Span, StructDecl, VariantKind};

mod proc;
mod expr;
mod stmt;
mod ctrl;
mod patt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerError {
	pub message: String,
	pub span: Span,
}

#[derive(Debug, Clone)]
pub(super) struct StructInfo {
	pub type_id: u32,
	pub fields: HashSet<String>,
}

#[derive(Debug, Clone)]
pub(super) enum VariantShape {
	Unit,
	Tuple(usize),
	Struct(Vec<String>),
}

#[derive(Debug, Clone)]
pub(super) struct VariantInfo {
	pub variant_idx: u32,
	pub shape: VariantShape,
}

#[derive(Debug, Clone)]
pub(super) struct EnumInfo {
	pub enum_id: u16,
	pub variants: HashMap<String, VariantInfo>,
}

#[derive(Debug, Clone)]
pub(super) struct CollectedItems {
	pub fn_arities: HashMap<String, usize>,
	pub struct_defs: HashMap<String, StructInfo>,
	pub enum_defs: HashMap<String, EnumInfo>,
}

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
		program: &Program,
	) -> Result<RixModule, LowerError> {
		let collected = self.collect_top_level(ast, program)?;

		for &item_id in &program.items {
			let ItemKind::Fn(decl) = &ast[item_id].kind else {
				continue;
			};

			let func = {
				let mut builder = RixProcedureBuilder::new(
					ast,
					&mut self.module,
					&collected,
					decl.name.clone(),
				);

				let entry = builder.new_block("entry");
				builder.switch_to(entry);

				for param in &decl.params {
					let Param::Named { name, span, .. } = param else {
						return Err(LowerError {
							message: "`self` parameters are unsupported in Slice 4".into(),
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

	fn collect_top_level(&mut self, ast: &AstRepo, program: &Program) -> Result<CollectedItems, LowerError> {
		let mut fn_arities = HashMap::new();
		let mut struct_defs = HashMap::new();
		let mut enum_defs = HashMap::new();

		for &item_id in &program.items {
			let item = &ast[item_id];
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
				ItemKind::Struct(decl) => {
					self.register_struct(decl, &mut struct_defs)?;
				}
				ItemKind::Enum(decl) => {
					self.register_enum(decl, &mut enum_defs)?;
				}
				ItemKind::Error => {
					return Err(LowerError {
						message: "cannot lower AST containing parse errors".into(),
						span: item.span,
					});
				}
				_ => {
					return Err(LowerError {
						message: "unsupported top-level item in Slice 4".into(),
						span: item.span,
					});
				}
			}
		}

		match fn_arities.get("main") {
			Some(&0) => Ok(CollectedItems {
				fn_arities,
				struct_defs,
				enum_defs,
			}),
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

	fn register_struct(
		&mut self,
		decl: &StructDecl,
		struct_defs: &mut HashMap<String, StructInfo>,
	) -> Result<(), LowerError> {
		if struct_defs.contains_key(&decl.name) {
			return Err(LowerError {
				message: format!("duplicate struct `{}`", decl.name),
				span: decl.span,
			});
		}

		let mut field_set = HashSet::with_capacity(decl.fields.len());
		let mut field_names = Vec::with_capacity(decl.fields.len());

		for field in &decl.fields {
			if !field_set.insert(field.name.clone()) {
				return Err(LowerError {
					message: format!("duplicate field `{}` in struct `{}`", field.name, decl.name),
					span: field.span,
				});
			}
			field_names.push(field.name.clone());
		}

		let type_id = u32::try_from(self.module.structs.len())
			.expect("too many structs");

		self.module.structs.push(StructLayout {
			name: decl.name.clone(),
			fields: field_names,
		});

		struct_defs.insert(
			decl.name.clone(),
			StructInfo {
				type_id,
				fields: field_set,
			},
		);
		Ok(())
	}

	fn register_enum(
		&mut self,
		decl: &EnumDecl,
		enum_defs: &mut HashMap<String, EnumInfo>,
	) -> Result<(), LowerError> {
		if enum_defs.contains_key(&decl.name) {
			return Err(LowerError {
				message: format!("duplicate enum `{}`", decl.name),
				span: decl.span,
			});
		}

		let enum_id = u16::try_from(enum_defs.len())
			.expect("enum count exceeds u16::MAX");

		let mut variants = HashMap::with_capacity(decl.variants.len());
		for (idx, var_def) in decl.variants.iter().enumerate() {
			if variants.contains_key(&var_def.name) {
				return Err(LowerError {
					message: format!("duplicate variant `{}` in enum `{}`", var_def.name, decl.name),
					span: var_def.span,
				});
			}

			let shape = match &var_def.kind {
				VariantKind::Unit => VariantShape::Unit,
				VariantKind::Tuple(types) => VariantShape::Tuple(types.len()),
				VariantKind::Struct(fields) => {
					let mut seen = HashSet::with_capacity(fields.len());
					let mut names = Vec::with_capacity(fields.len());
					for f in fields {
						if !seen.insert(f.name.clone()) {
							return Err(LowerError {
								message: format!(
									"duplicate field `{}` in variant `{}::{}`",
									f.name, decl.name, var_def.name
								),
								span: f.span,
							});
						}
						names.push(f.name.clone());
					}
					VariantShape::Struct(names)
				}
			};

			variants.insert(
				var_def.name.clone(),
				VariantInfo {
					variant_idx: idx as u32,
					shape,
				},
			);
		}

		enum_defs.insert(decl.name.clone(), EnumInfo { enum_id, variants });
		Ok(())
	}
}