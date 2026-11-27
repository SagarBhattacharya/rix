use std::collections::HashMap;
use indexmap::IndexMap;
use rix_abi::BuiltinFn;

use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{
	AstRepo, EnumDecl, FieldDef, FnDecl, ItemKind,
	Param, Program, Span, StructDecl, Symbol, TypeAnn,
	VariantKind,
};
use crate::frontend::semantic::tables::{
	EnumInfo, FnSigInfo, ResolvedModule, SemaError,
	StructInfo, VariantInfo, VariantShape,
};
use crate::frontend::semantic::types::{TypeId, TypePool};

pub fn collect_top_level(
	ast: &AstRepo,
	program: &Program,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	// Pre-register struct and enum names first so fields/signatures can reference
	// mutually recursive or forward-declared user types.
	let mut type_names: HashMap<Symbol, DeclaredType> = HashMap::new();

	for &item_id in &program.items {
		let item = &ast[item_id];
		match &item.kind {
			ItemKind::Struct(decl) => {
				if let Some(prev_span) = find_type_span(&type_names, decl.name) {
					errors.push(SemaError::with_note(
						format!("duplicate type `{}`", ast.resolve(decl.name)),
						decl.span,
						prev_span,
						"first defined here",
					));
					continue;
				}
				let type_id = u32::try_from(type_names.len()).expect("too many structs");
				type_names.insert(decl.name, DeclaredType::Struct(type_id, decl.span));
			}
			ItemKind::Enum(decl) => {
				if let Some(prev_span) = find_type_span(&type_names, decl.name) {
					errors.push(SemaError::with_note(
						format!("duplicate type `{}`", ast.resolve(decl.name)),
						decl.span,
						prev_span,
						"first defined here",
					));
					continue;
				}
				let enum_id = u16::try_from(type_names.len()).expect("enum count exceeds u16::MAX");
				type_names.insert(decl.name, DeclaredType::Enum(enum_id, decl.span));
			}
			_ => {}
		}
	}

	let mut struct_id_seq = 0u32;
	let mut enum_id_seq = 0u16;

	for &item_id in &program.items {
		let item = &ast[item_id];
		match &item.kind {
			ItemKind::Struct(decl) => {
				if resolved.struct_defs.contains_key(&decl.name) {
					continue;
				}
				let type_id = struct_id_seq;
				struct_id_seq += 1;
				resolved.types.intern_struct(type_id, decl.name);
				type_names.insert(decl.name, DeclaredType::Struct(type_id, decl.span));
				register_struct(ast, decl, type_id, &type_names, resolved, errors);
			}
			ItemKind::Enum(decl) => {
				if resolved.enum_defs.contains_key(&decl.name) {
					continue;
				}
				let enum_id = enum_id_seq;
				enum_id_seq += 1;
				resolved.types.intern_enum(enum_id, decl.name);
				type_names.insert(decl.name, DeclaredType::Enum(enum_id, decl.span));
				register_enum(ast, decl, enum_id, &type_names, resolved, errors);
			}
			ItemKind::Fn(decl) => {
				register_fn(ast, decl, &type_names, resolved, errors);
			}
			ItemKind::Error => {
				// Parse error already reported by frontend.
			}
			ItemKind::Interface(_) | ItemKind::Impl(_) => {
				errors.push(SemaError::new(
					"interfaces and impl blocks are not yet supported in semantic analysis",
					item.span,
				));
			}
		}
	}

	let main_sig = ast
		.lookup("main")
		.and_then(|sym| resolved.fn_sigs.get(&sym));

	match main_sig {
		Some(sig) if sig.params.is_empty() => {}
		Some(sig) => {
			errors.push(SemaError::new(
				format!("`main` must take 0 arguments, found {}", sig.params.len()),
				sig.span,
			));
		}
		None => {
			errors.push(SemaError::new(
				"missing entry point `fn main()`",
				Span::default(),
			));
		}
	}
}

#[derive(Clone, Copy)]
pub enum DeclaredType {
	Struct(u32, Span),
	Enum(u16, Span),
}

fn find_type_span(types: &HashMap<Symbol, DeclaredType>, name: Symbol) -> Option<Span> {
	types.get(&name).map(|kind| match *kind {
		DeclaredType::Struct(_, span) | DeclaredType::Enum(_, span) => span,
	})
}

fn register_struct(
	ast: &AstRepo,
	decl: &StructDecl,
	type_id: u32,
	types: &HashMap<Symbol, DeclaredType>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let mut fields: IndexMap<Symbol, TypeId> = IndexMap::with_capacity(decl.fields.len());
	let mut field_spans: HashMap<Symbol, Span> = HashMap::with_capacity(decl.fields.len());

	for field in &decl.fields {
		if let Some(&prev_span) = field_spans.get(&field.name) {
			errors.push(SemaError::with_note(
				format!(
					"duplicate field `{}` in struct `{}`",
					ast.resolve(field.name),
					ast.resolve(decl.name)
				),
				field.span,
				prev_span,
				"first defined here",
			));
			continue;
		}
		let ty = resolve_type_ann(ast, &field.type_ann, types, &mut resolved.types, errors);
		field_spans.insert(field.name, field.span);
		fields.insert(field.name, ty);
	}

	resolved.struct_layouts.push(StructLayout {
		name: ast.resolve(decl.name).to_string(),
		fields: fields.keys().map(|&s| ast.resolve(s).to_string()).collect(),
	});

	resolved.struct_defs.insert(
		decl.name,
		StructInfo {
			type_id,
			fields,
			span: decl.span,
		},
	);
}

fn register_enum(
	ast: &AstRepo,
	decl: &EnumDecl,
	enum_id: u16,
	types: &HashMap<Symbol, DeclaredType>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let mut variants: HashMap<Symbol, VariantInfo> = HashMap::with_capacity(decl.variants.len());

	for var_def in &decl.variants {
		if let Some(prev) = variants.get(&var_def.name) {
			errors.push(SemaError::with_note(
				format!(
					"duplicate variant `{}` in enum `{}`",
					ast.resolve(var_def.name),
					ast.resolve(decl.name)
				),
				var_def.span,
				prev.span,
				"first defined here",
			));
			continue;
		}

		let variant_idx = variants.len() as u32;
		let shape = match &var_def.kind {
			VariantKind::Unit => VariantShape::Unit,
			VariantKind::Tuple(anns) => VariantShape::Tuple(
				anns.iter()
					.map(|ann| resolve_type_ann(ast, ann, types, &mut resolved.types, errors))
					.collect(),
			),
			VariantKind::Struct(field_defs) => {
				let fields = collect_variant_fields(
					ast,
					decl.name,
					var_def.name,
					field_defs,
					types,
					&mut resolved.types,
					errors,
				);
				VariantShape::Struct { fields }
			}
		};

		variants.insert(
			var_def.name,
			VariantInfo {
				variant_idx,
				shape,
				span: var_def.span,
			},
		);
	}

	resolved.enum_defs.insert(
		decl.name,
		EnumInfo {
			enum_id,
			variants,
			span: decl.span,
		},
	);
}

fn collect_variant_fields(
	ast: &AstRepo,
	enum_name: Symbol,
	variant_name: Symbol,
	field_defs: &[FieldDef],
	types: &HashMap<Symbol, DeclaredType>,
	pool: &mut TypePool,
	errors: &mut Vec<SemaError>,
) -> IndexMap<Symbol, TypeId> {
	let mut fields = IndexMap::with_capacity(field_defs.len());
	let mut spans: HashMap<Symbol, Span> = HashMap::with_capacity(field_defs.len());

	for f in field_defs {
		if let Some(&prev_span) = spans.get(&f.name) {
			errors.push(SemaError::with_note(
				format!(
					"duplicate field `{}` in variant `{}::{}`",
					ast.resolve(f.name),
					ast.resolve(enum_name),
					ast.resolve(variant_name)
				),
				f.span,
				prev_span,
				"first defined here",
			));
			continue;
		}
		let ty = resolve_type_ann(ast, &f.type_ann, types, pool, errors);
		spans.insert(f.name, f.span);
		fields.insert(f.name, ty);
	}

	fields
}

fn register_fn(
	ast: &AstRepo,
	decl: &FnDecl,
	types: &HashMap<Symbol, DeclaredType>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let fn_name = ast.resolve(decl.name);
	if BuiltinFn::from_name(fn_name).is_some() {
		errors.push(SemaError::new(
			format!("cannot redefine built-in function `{fn_name}`"),
			decl.span,
		));
		return;
	}

	if let Some(prev) = resolved.fn_sigs.get(&decl.name) {
		errors.push(SemaError::with_note(
			format!("duplicate function `{fn_name}`"),
			decl.span,
			prev.span,
			"first defined here",
		));
		return;
	}

	let mut params = Vec::with_capacity(decl.params.len());
	for param in &decl.params {
		match param {
			Param::SelfParam { span } => {
				errors.push(SemaError::new(
					"`self` parameter is only valid inside `impl` blocks",
					*span,
				));
				params.push(TypeId::UNKNOWN);
			}
			Param::Named { type_ann, .. } => {
				let ty = type_ann.as_ref().map_or(TypeId::UNKNOWN, |ann| {
					resolve_type_ann(ast, ann, types, &mut resolved.types, errors)
				});
				params.push(ty);
			}
		}
	}

	let ret_type = decl.ret_type.as_ref().map_or(TypeId::UNKNOWN, |ann| {
		resolve_type_ann(ast, ann, types, &mut resolved.types, errors)
	});

	resolved.fn_sigs.insert(
		decl.name,
		FnSigInfo {
			params,
			ret_type,
			span: decl.span,
		},
	);
}

pub fn resolve_type_ann(
	ast: &AstRepo,
	ann: &TypeAnn,
	types: &HashMap<Symbol, DeclaredType>,
	pool: &mut TypePool,
	errors: &mut Vec<SemaError>,
) -> TypeId {
	let name = ast.resolve(ann.name);
	match name {
		"Int" => {
			reject_type_args(ast, ann, errors);
			TypeId::INT
		}
		"Float" => {
			reject_type_args(ast, ann, errors);
			TypeId::FLOAT
		}
		"Bool" => {
			reject_type_args(ast, ann, errors);
			TypeId::BOOL
		}
		"Str" => {
			reject_type_args(ast, ann, errors);
			TypeId::STR
		}
		"Unit" => {
			reject_type_args(ast, ann, errors);
			TypeId::UNIT
		}
		"List" => {
			if ann.args.len() != 1 {
				errors.push(SemaError::new(
					format!("`List` expects 1 type argument, found {}", ann.args.len()),
					ann.span,
				));
				return pool.intern_list(TypeId::UNKNOWN);
			}
			let inner = resolve_type_ann(ast, &ann.args[0], types, pool, errors);
			pool.intern_list(inner)
		}
		other => match types.get(&ann.name) {
			Some(&DeclaredType::Struct(id, _)) => {
				reject_type_args(ast, ann, errors);
				pool.intern_struct(id, ann.name)
			}
			Some(&DeclaredType::Enum(id, _)) => {
				reject_type_args(ast, ann, errors);
				pool.intern_enum(id, ann.name)
			}
			None => {
				errors.push(SemaError::new(
					format!("unknown type `{other}`"),
					ann.span,
				));
				TypeId::UNKNOWN
			}
		},
	}
}

fn reject_type_args(ast: &AstRepo, ann: &TypeAnn, errors: &mut Vec<SemaError>) {
	if !ann.args.is_empty() {
		errors.push(SemaError::new(
			format!("type `{}` does not take type arguments", ast.resolve(ann.name)),
			ann.span,
		));
	}
}