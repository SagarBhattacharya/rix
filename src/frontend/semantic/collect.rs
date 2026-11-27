use indexmap::IndexMap;
use rix_abi::BuiltinFn;
use std::collections::HashMap;

use crate::backend::rix_ir::StructLayout;
use crate::frontend::ast::{
	AstRepo, EnumDecl, FieldDef, FnDecl, ImplBlock, InterfaceDecl, ItemKind,
	Param, Program, Span, StructDecl, Symbol, TypeAnn, VariantKind,
};
use crate::frontend::semantic::tables::{
	EnumInfo, FnSigInfo, ImplInfo, InterfaceInfo, InterfaceMethodInfo,
	ResolvedModule, SemaError, StructInfo, VariantInfo, VariantShape,
};
use crate::frontend::semantic::types::{TypeId, TypePool};

pub fn collect_top_level(
	ast: &AstRepo,
	program: &Program,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	// Pass 1: Pre-register nominal type names (structs, enums, interfaces) so fields and
	// signatures can reference forward-declared or mutually recursive types.
	let mut type_names: HashMap<Symbol, DeclaredType> = HashMap::new();
	let mut struct_id_seq = 0u32;
	let mut enum_id_seq = 0u16;
	let mut interface_id_seq = 0u32;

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
				let type_id = struct_id_seq;
				struct_id_seq += 1;
				resolved.types.intern_struct(type_id, decl.name);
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
				let enum_id = enum_id_seq;
				enum_id_seq += 1;
				resolved.types.intern_enum(enum_id, decl.name);
				type_names.insert(decl.name, DeclaredType::Enum(enum_id, decl.span));
			}
			ItemKind::Interface(decl) => {
				if let Some(prev_span) = find_type_span(&type_names, decl.name) {
					errors.push(SemaError::with_note(
						format!("duplicate type `{}`", ast.resolve(decl.name)),
						decl.span,
						prev_span,
						"first defined here",
					));
					continue;
				}
				let interface_id = interface_id_seq;
				interface_id_seq += 1;
				resolved.types.intern_interface(interface_id, decl.name);
				type_names.insert(decl.name, DeclaredType::Interface(interface_id, decl.span));
			}
			_ => {}
		}
	}

	// Pass 2: Register struct fields, enum variants, interface method signatures, and free fns.
	for &item_id in &program.items {
		let item = &ast[item_id];
		match &item.kind {
			ItemKind::Struct(decl) => {
				if let Some(&DeclaredType::Struct(type_id, span)) = type_names.get(&decl.name)
					&& span == decl.span
				{
					register_struct(ast, decl, type_id, &type_names, resolved, errors);
				}
			}
			ItemKind::Enum(decl) => {
				if let Some(&DeclaredType::Enum(enum_id, span)) = type_names.get(&decl.name)
					&& span == decl.span
				{
					register_enum(ast, decl, enum_id, &type_names, resolved, errors);
				}
			}
			ItemKind::Interface(decl) => {
				if let Some(&DeclaredType::Interface(interface_id, span)) = type_names.get(&decl.name)
					&& span == decl.span
				{
					register_interface(ast, decl, interface_id, &type_names, resolved, errors);
				}
			}
			ItemKind::Fn(decl) => {
				register_fn(ast, decl, &type_names, resolved, errors);
			}
			ItemKind::Impl(_) | ItemKind::Error => {}
		}
	}

	// Pass 3: Validate `impl Interface for TargetType` blocks against registered definitions.
	let mut seen_impls: HashMap<(Symbol, Symbol), Span> = HashMap::new();
	for &item_id in &program.items {
		if let ItemKind::Impl(decl) = &ast[item_id].kind {
			register_impl(ast, decl, &type_names, &mut seen_impls, resolved, errors);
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
	Interface(u32, Span),
}

fn find_type_span(types: &HashMap<Symbol, DeclaredType>, name: Symbol) -> Option<Span> {
	types.get(&name).map(|kind| match *kind {
		DeclaredType::Struct(_, span)
		| DeclaredType::Enum(_, span)
		| DeclaredType::Interface(_, span) => span,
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

fn register_interface(
	ast: &AstRepo,
	decl: &InterfaceDecl,
	interface_id: u32,
	types: &HashMap<Symbol, DeclaredType>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let iface_str = ast.resolve(decl.name);
	let mut methods: IndexMap<Symbol, InterfaceMethodInfo> =
		IndexMap::with_capacity(decl.methods.len());

	for sig in &decl.methods {
		let method_str = ast.resolve(sig.name);
		if let Some(prev) = methods.get(&sig.name) {
			errors.push(SemaError::with_note(
				format!("duplicate method `{method_str}` in interface `{iface_str}`"),
				sig.span,
				prev.span,
				"first defined here",
			));
			continue;
		}

		let (has_self, params) =
			collect_method_params(ast, &sig.params, types, &mut resolved.types, errors);
		if !has_self {
			errors.push(SemaError::new(
				format!(
					"method `{method_str}` in interface `{iface_str}` must take `self` as its first parameter"
				),
				sig.span,
			));
		}

		let ret_type = sig.ret_type.as_ref().map_or(TypeId::UNIT, |ann| {
			resolve_type_ann(ast, ann, types, &mut resolved.types, errors)
		});

		let slot_idx = u32::try_from(methods.len()).expect("too many interface methods");
		methods.insert(
			sig.name,
			InterfaceMethodInfo {
				slot_idx,
				has_self,
				params,
				ret_type,
				span: sig.span,
			},
		);
	}

	resolved.interface_defs.insert(
		decl.name,
		InterfaceInfo {
			interface_id,
			methods,
			span: decl.span,
		},
	);
}

fn register_impl(
	ast: &AstRepo,
	decl: &ImplBlock,
	types: &HashMap<Symbol, DeclaredType>,
	seen_impls: &mut HashMap<(Symbol, Symbol), Span>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let target_str = ast.resolve(decl.target_type);
	let target_ty = match types.get(&decl.target_type) {
		Some(&DeclaredType::Struct(id, _)) => resolved.types.intern_struct(id, decl.target_type),
		Some(&DeclaredType::Enum(id, _)) => resolved.types.intern_enum(id, decl.target_type),
		Some(&DeclaredType::Interface(_, _)) => {
			errors.push(SemaError::new(
				format!("cannot write `impl` block for interface `{target_str}`"),
				decl.span,
			));
			return;
		}
		None => {
			errors.push(SemaError::new(
				format!("undefined target type `{target_str}` in `impl` block"),
				decl.span,
			));
			return;
		}
	};

	match decl.interface_name {
		Some(iface_sym) => {
			register_interface_impl(ast, decl, iface_sym, target_ty, types, seen_impls, resolved, errors);
		}
		None => {
			register_inherent_impl(ast, decl, target_ty, types, resolved, errors);
		}
	}
}

fn register_inherent_impl(
	ast: &AstRepo,
	decl: &ImplBlock,
	target_ty: TypeId,
	types: &HashMap<Symbol, DeclaredType>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let target_str = ast.resolve(decl.target_type);
	let mut block_methods: HashMap<Symbol, FnSigInfo> = HashMap::with_capacity(decl.methods.len());

	for method in &decl.methods {
		let m_str = ast.resolve(method.name);
		let prev_span = resolved
			.inherent_methods
			.get(&(target_ty, method.name))
			.or_else(|| resolved.assoc_fns.get(&(target_ty, method.name)))
			.map(|sig| sig.span);

		if let Some(prev) = prev_span {
			errors.push(SemaError::with_note(
				format!("duplicate inherent item `{m_str}` on `{target_str}`"),
				method.span,
				prev,
				"first defined here",
			));
			continue;
		}

		let (has_self, params) =
			collect_method_params(ast, &method.params, types, &mut resolved.types, errors);
		let ret_type = method.ret_type.as_ref().map_or(TypeId::UNIT, |ann| {
			resolve_type_ann(ast, ann, types, &mut resolved.types, errors)
		});

		let sig = FnSigInfo {
			params,
			ret_type,
			span: method.span,
		};

		if has_self {
			resolved
				.inherent_methods
				.insert((target_ty, method.name), sig.clone());
		} else {
			resolved
				.assoc_fns
				.insert((target_ty, method.name), sig.clone());
		}
		block_methods.insert(method.name, sig);
	}

	resolved.impl_blocks.push(ImplInfo {
		interface_name: None,
		interface_id: None,
		target_type: decl.target_type,
		target_ty,
		methods: block_methods,
		span: decl.span,
	});
}

#[allow(clippy::too_many_arguments)]
fn register_interface_impl(
	ast: &AstRepo,
	decl: &ImplBlock,
	iface_sym: Symbol,
	target_ty: TypeId,
	types: &HashMap<Symbol, DeclaredType>,
	seen_impls: &mut HashMap<(Symbol, Symbol), Span>,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let iface_str = ast.resolve(iface_sym);
	let target_str = ast.resolve(decl.target_type);

	let Some(iface_info) = resolved.interface_defs.get(&iface_sym).cloned() else {
		errors.push(SemaError::new(
			format!("undefined interface `{iface_str}`"),
			decl.span,
		));
		return;
	};

	if let Some(&prev_span) = seen_impls.get(&(iface_sym, decl.target_type)) {
		errors.push(SemaError::with_note(
			format!("conflicting implementations of interface `{iface_str}` for `{target_str}`"),
			decl.span,
			prev_span,
			"first implemented here",
		));
		return;
	}
	seen_impls.insert((iface_sym, decl.target_type), decl.span);

	let mut impl_methods: HashMap<Symbol, FnSigInfo> = HashMap::with_capacity(decl.methods.len());
	let mut all_valid = true;

	for method in &decl.methods {
		let m_str = ast.resolve(method.name);
		if let Some(prev) = impl_methods.get(&method.name) {
			errors.push(SemaError::with_note(
				format!("duplicate method `{m_str}` in `impl {iface_str} for {target_str}`"),
				method.span,
				prev.span,
				"first defined here",
			));
			all_valid = false;
			continue;
		}

		let (has_self, params) =
			collect_method_params(ast, &method.params, types, &mut resolved.types, errors);
		let ret_type = method.ret_type.as_ref().map_or(TypeId::UNIT, |ann| {
			resolve_type_ann(ast, ann, types, &mut resolved.types, errors)
		});

		let Some(expected_sig) = iface_info.methods.get(&method.name) else {
			errors.push(SemaError::new(
				format!("method `{m_str}` is not a member of interface `{iface_str}`"),
				method.span,
			));
			all_valid = false;
			continue;
		};

		if has_self != expected_sig.has_self {
			errors.push(SemaError::with_note(
				format!("method `{m_str}` has mismatched `self` receiver"),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			all_valid = false;
		}

		if params.len() != expected_sig.params.len() {
			errors.push(SemaError::with_note(
				format!(
					"method `{m_str}` expects {} parameter(s), found {}",
					expected_sig.params.len(),
					params.len()
				),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			all_valid = false;
		} else {
			for (idx, (&actual_p, &expected_p)) in params.iter().zip(&expected_sig.params).enumerate() {
				if actual_p != expected_p {
					errors.push(SemaError::with_note(
						format!(
							"parameter {} of `{m_str}` has type `{}`, expected `{}`",
							idx + 1,
							resolved.types.display(actual_p, ast),
							resolved.types.display(expected_p, ast)
						),
						method.span,
						expected_sig.span,
						"declared in interface here",
					));
					all_valid = false;
				}
			}
		}

		if ret_type != expected_sig.ret_type {
			errors.push(SemaError::with_note(
				format!(
					"method `{m_str}` return type `{}` does not match interface return type `{}`",
					resolved.types.display(ret_type, ast),
					resolved.types.display(expected_sig.ret_type, ast)
				),
				method.span,
				expected_sig.span,
				"declared in interface here",
			));
			all_valid = false;
		}

		impl_methods.insert(
			method.name,
			FnSigInfo {
				params,
				ret_type,
				span: method.span,
			},
		);
	}

	let missing: Vec<&str> = iface_info
		.methods
		.keys()
		.filter(|m| !impl_methods.contains_key(*m))
		.map(|&m| ast.resolve(m))
		.collect();
	if !missing.is_empty() {
		errors.push(SemaError::new(
			format!(
				"not all `{iface_str}` methods implemented for `{target_str}`; missing: {}",
				missing.join(", ")
			),
			decl.span,
		));
		all_valid = false;
	}

	if all_valid {
		resolved
			.implemented_interfaces
			.insert((target_ty, iface_info.interface_id));
	}

	resolved.impl_blocks.push(ImplInfo {
		interface_name: Some(iface_sym),
		interface_id: Some(iface_info.interface_id),
		target_type: decl.target_type,
		target_ty,
		methods: impl_methods,
		span: decl.span,
	});
}

fn collect_method_params(
	ast: &AstRepo,
	raw_params: &[Param],
	types: &HashMap<Symbol, DeclaredType>,
	pool: &mut TypePool,
	errors: &mut Vec<SemaError>,
) -> (bool, Vec<TypeId>) {
	let mut has_self = false;
	let mut params = Vec::with_capacity(raw_params.len());

	for (idx, param) in raw_params.iter().enumerate() {
		match param {
			Param::SelfParam { span } => {
				if idx == 0 {
					has_self = true;
				} else {
					errors.push(SemaError::new(
						"`self` must be the first parameter of a method",
						*span,
					));
				}
			}
			Param::Named { type_ann, .. } => {
				let ty = type_ann.as_ref().map_or(TypeId::UNKNOWN, |ann| {
					resolve_type_ann(ast, ann, types, pool, errors)
				});
				params.push(ty);
			}
		}
	}

	(has_self, params)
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
			Some(&DeclaredType::Interface(id, _)) => {
				reject_type_args(ast, ann, errors);
				pool.intern_interface(id, ann.name)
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