use std::collections::HashMap;
use indexmap::IndexMap;
use rix_abi::RuntimeFn;

use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{
	AstRepo, EnumDecl, FieldDef, FnDecl, ItemKind,
	Param, Program, Span, StructDecl, TypeAnn,
	VariantKind,
};
use crate::frontend::semantic::tables::{
	EnumInfo, FnSigInfo, ResolvedModule, RixType,
	SemaError, StructInfo, VariantInfo, VariantShape,
};

pub fn collect_top_level(
	ast: &AstRepo,
	program: &Program,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	// Pre-register struct and enum names first so fields/signatures can reference
	// mutually recursive or forward-declared user types.
	let mut type_names: HashMap<String, TypeKind> = HashMap::new();

	for &item_id in &program.items {
		let item = &ast[item_id];
		match &item.kind {
			ItemKind::Struct(decl) => {
				if let Some(prev_span) = find_type_span(&type_names, &decl.name) {
					errors.push(SemaError::with_note(
						format!("duplicate type `{}`", decl.name),
						decl.span,
						prev_span,
						"first defined here",
					));
					continue;
				}
				let type_id = u32::try_from(type_names.len()).expect("too many structs");
				type_names.insert(decl.name.clone(), TypeKind::Struct(type_id, decl.span));
			}
			ItemKind::Enum(decl) => {
				if let Some(prev_span) = find_type_span(&type_names, &decl.name) {
					errors.push(SemaError::with_note(
						format!("duplicate type `{}`", decl.name),
						decl.span,
						prev_span,
						"first defined here",
					));
					continue;
				}
				let enum_id = u16::try_from(type_names.len()).expect("enum count exceeds u16::MAX");
				type_names.insert(decl.name.clone(), TypeKind::Enum(enum_id, decl.span));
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
				type_names.insert(decl.name.clone(), TypeKind::Struct(type_id, decl.span));
				register_struct(decl, type_id, &type_names, resolved, errors);
			}
			ItemKind::Enum(decl) => {
				if resolved.enum_defs.contains_key(&decl.name) {
					continue;
				}
				let enum_id = enum_id_seq;
				enum_id_seq += 1;
				type_names.insert(decl.name.clone(), TypeKind::Enum(enum_id, decl.span));
				register_enum(decl, enum_id, &type_names, resolved, errors);
			}
			ItemKind::Fn(decl) => {
				register_fn(decl, &type_names, resolved, errors);
			}
			ItemKind::Error => {
				// Parse error already reported by frontend.
			}
			ItemKind::Trait(_) | ItemKind::Impl(_) => {
				errors.push(SemaError::new(
					"traits and impl blocks are not yet supported in semantic analysis",
					item.span,
				));
			}
		}
	}

	match resolved.fn_sigs.get("main") {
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
pub enum TypeKind {
	Struct(u32, Span),
	Enum(u16, Span),
}

fn find_type_span(types: &HashMap<String, TypeKind>, name: &str) -> Option<Span> {
	types.get(name).map(|kind| match *kind {
		TypeKind::Struct(_, span) | TypeKind::Enum(_, span) => span,
	})
}

fn register_struct(
	decl: &StructDecl,
	type_id: u32,
	types: &HashMap<String, TypeKind>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let mut fields: IndexMap<String, RixType> = IndexMap::with_capacity(decl.fields.len());
	let mut field_spans: HashMap<String, Span> = HashMap::with_capacity(decl.fields.len());

	for field in &decl.fields {
		if let Some(&prev_span) = field_spans.get(&field.name) {
			errors.push(SemaError::with_note(
				format!("duplicate field `{}` in struct `{}`", field.name, decl.name),
				field.span,
				prev_span,
				"first defined here",
			));
			continue;
		}
		let ty = resolve_type_ann(&field.type_ann, types, errors);
		field_spans.insert(field.name.clone(), field.span);
		fields.insert(field.name.clone(), ty);
	}

	resolved.struct_layouts.push(StructLayout {
		name: decl.name.clone(),
		fields: fields.keys().cloned().collect(),
	});

	resolved.struct_defs.insert(
		decl.name.clone(),
		StructInfo {
			type_id,
			fields,
			span: decl.span,
		},
	);
}

fn register_enum(
	decl: &EnumDecl,
	enum_id: u16,
	types: &HashMap<String, TypeKind>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let mut variants: HashMap<String, VariantInfo> = HashMap::with_capacity(decl.variants.len());

	for var_def in &decl.variants {
		if let Some(prev) = variants.get(&var_def.name) {
			errors.push(SemaError::with_note(
				format!("duplicate variant `{}` in enum `{}`", var_def.name, decl.name),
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
					.map(|ann| resolve_type_ann(ann, types, errors))
					.collect(),
			),
			VariantKind::Struct(field_defs) => {
				let fields = collect_variant_fields(decl, &var_def.name, field_defs, types, errors);
				VariantShape::Struct { fields }
			}
		};

		variants.insert(
			var_def.name.clone(),
			VariantInfo {
				variant_idx,
				shape,
				span: var_def.span,
			},
		);
	}

	resolved.enum_defs.insert(
		decl.name.clone(),
		EnumInfo {
			enum_id,
			variants,
			span: decl.span,
		},
	);
}

fn collect_variant_fields(
	decl: &EnumDecl,
	variant_name: &str,
	field_defs: &[FieldDef],
	types: &HashMap<String, TypeKind>,
	errors: &mut Vec<SemaError>,
) -> IndexMap<String, RixType> {
	let mut fields = IndexMap::with_capacity(field_defs.len());
	let mut spans: HashMap<String, Span> = HashMap::with_capacity(field_defs.len());

	for f in field_defs {
		if let Some(&prev_span) = spans.get(&f.name) {
			errors.push(SemaError::with_note(
				format!(
					"duplicate field `{}` in variant `{}::{}`",
					f.name, decl.name, variant_name
				),
				f.span,
				prev_span,
				"first defined here",
			));
			continue;
		}
		let ty = resolve_type_ann(&f.type_ann, types, errors);
		spans.insert(f.name.clone(), f.span);
		fields.insert(f.name.clone(), ty);
	}

	fields
}

fn register_fn(
	decl: &FnDecl,
	types: &HashMap<String, TypeKind>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	if RuntimeFn::from_builtin_name(&decl.name).is_some() {
		errors.push(SemaError::new(
			format!("cannot redefine built-in function `{}`", decl.name),
			decl.span,
		));
		return;
	}

	if let Some(prev) = resolved.fn_sigs.get(&decl.name) {
		errors.push(SemaError::with_note(
			format!("duplicate function `{}`", decl.name),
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
				params.push(RixType::Unknown);
			}
			Param::Named { type_ann, .. } => {
				let ty = type_ann
					.as_ref()
					.map_or(RixType::Unknown, |ann| resolve_type_ann(ann, types, errors));
				params.push(ty);
			}
		}
	}

	let ret_type = decl
		.ret_type
		.as_ref()
		.map_or(RixType::Unknown, |ann| resolve_type_ann(ann, types, errors));

	resolved.fn_sigs.insert(
		decl.name.clone(),
		FnSigInfo {
			params,
			ret_type,
			span: decl.span,
		},
	);
}

pub fn resolve_type_ann(
	ann: &TypeAnn,
	types: &HashMap<String, TypeKind>,
	errors: &mut Vec<SemaError>,
) -> RixType {
	match ann.name.as_str() {
		"Int" => {
			reject_type_args(ann, errors);
			RixType::Int
		}
		"Float" => {
			reject_type_args(ann, errors);
			RixType::Float
		}
		"Bool" => {
			reject_type_args(ann, errors);
			RixType::Bool
		}
		"Str" => {
			reject_type_args(ann, errors);
			RixType::Str
		}
		"Unit" => {
			reject_type_args(ann, errors);
			RixType::Unit
		}
		"List" => {
			if ann.args.len() != 1 {
				errors.push(SemaError::new(
					format!("`List` expects 1 type argument, found {}", ann.args.len()),
					ann.span,
				));
				return RixType::List(Box::new(RixType::Unknown));
			}
			let inner = resolve_type_ann(&ann.args[0], types, errors);
			RixType::List(Box::new(inner))
		}
		other => match types.get(other) {
			Some(&TypeKind::Struct(id, _)) => {
				reject_type_args(ann, errors);
				RixType::Struct(id)
			}
			Some(&TypeKind::Enum(id, _)) => {
				reject_type_args(ann, errors);
				RixType::Enum(id)
			}
			None => {
				errors.push(SemaError::new(
					format!("unknown type `{other}`"),
					ann.span,
				));
				RixType::Unknown
			}
		},
	}
}

fn reject_type_args(ann: &TypeAnn, errors: &mut Vec<SemaError>) {
	if !ann.args.is_empty() {
		errors.push(SemaError::new(
			format!("type `{}` does not take type arguments", ann.name),
			ann.span,
		));
	}
}