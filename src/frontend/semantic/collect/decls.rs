use rix_abi::BuiltinFn;
use rustc_hash::FxHashMap;

use crate::FxIndexMap;
use crate::backend::rix_ir::StructLayout;
use crate::diagnostics::SemaError;
use crate::frontend::ast::{
	EnumDecl, FieldDef, FnDecl, InterfaceDecl, ItemKind, Param, Program, Span, StructDecl, Symbol,
	VariantKind,
};
use crate::frontend::semantic::collect::syms::{
	EnumInfo, FnSigInfo, InterfaceInfo, InterfaceMethodInfo, StructInfo, VariantInfo, VariantShape,
};
use crate::frontend::semantic::collect::types::TypeId;
use crate::frontend::semantic::collect::{Collector, DeclaredType};

impl Collector<'_> {
	pub(super) fn preregister_nominal_types(&mut self, program: &Program) {
		let mut struct_id_seq = 0u32;
		let mut enum_id_seq = 2u16; // 0 = Option, 1 = Result                                                                                     
		let mut interface_id_seq = 0u32;

		for &item_id in &program.items {
			let item = &self.ast[item_id];
			match &item.kind {
				ItemKind::Struct(decl) => {
					if self.reject_reserved_or_duplicate_type(decl.name, decl.span) {
						continue;
					}
					let type_id = struct_id_seq;
					struct_id_seq += 1;
					self.env.types.intern_struct(type_id, decl.name);
					self
						.type_names
						.insert(decl.name, DeclaredType::Struct(type_id, decl.span));
				}
				ItemKind::Enum(decl) => {
					if self.reject_reserved_or_duplicate_type(decl.name, decl.span) {
						continue;
					}
					let enum_id = enum_id_seq;
					enum_id_seq += 1;
					self.env.types.intern_enum(enum_id, decl.name);
					self
						.type_names
						.insert(decl.name, DeclaredType::Enum(enum_id, decl.span));
				}
				ItemKind::Interface(decl) => {
					if self.reject_reserved_or_duplicate_type(decl.name, decl.span) {
						continue;
					}
					let interface_id = interface_id_seq;
					interface_id_seq += 1;
					self.env.types.intern_interface(interface_id, decl.name);
					self
						.type_names
						.insert(decl.name, DeclaredType::Interface(interface_id, decl.span));
				}
				_ => {}
			}
		}
	}

	fn reject_reserved_or_duplicate_type(&mut self, name: Symbol, span: Span) -> bool {
		let name_str = self.sym_name(name);
		if matches!(name_str, "Option" | "Result") {
			self.errors.push(SemaError::ReservedBuiltinType {
				name: name_str.to_string(),
				span,
			});
			return true;
		}
		let prev_span = self.type_names.get(&name).map(|&kind| match kind {
			DeclaredType::Struct(_, s) | DeclaredType::Enum(_, s) | DeclaredType::Interface(_, s) => s,
		});

		if let Some(prev) = prev_span {
			self.errors.push(SemaError::DuplicateType {
				name: name_str.to_string(),
				span,
				first_defined: prev,
			});
			true
		} else {
			false
		}
	}

	pub(super) fn register_struct(&mut self, decl: &StructDecl, type_id: u32) {
		let mut fields: FxIndexMap<Symbol, TypeId> =
			FxIndexMap::with_capacity_and_hasher(decl.fields.len(), Default::default());
		let mut field_spans: FxHashMap<Symbol, Span> =
			FxHashMap::with_capacity_and_hasher(decl.fields.len(), Default::default());

		for field in &decl.fields {
			if let Some(&prev_span) = field_spans.get(&field.name) {
				self.errors.push(SemaError::DuplicateStructField {
					field: self.sym_name(field.name).to_string(),
					struct_name: self.sym_name(decl.name).to_string(),
					span: field.span,
					first_defined: prev_span,
				});
				continue;
			}
			let ty = self.resolve_ann(&field.type_ann);
			field_spans.insert(field.name, field.span);
			fields.insert(field.name, ty);
		}

		self.env.struct_layouts.push(StructLayout {
			name: self.sym_name(decl.name).to_string(),
			fields: fields
				.keys()
				.map(|&s| self.sym_name(s).to_string())
				.collect(),
		});

		self.env.struct_defs.insert(
			decl.name,
			StructInfo {
				type_id,
				fields,
				span: decl.span,
			},
		);
	}

	pub(super) fn register_enum(&mut self, decl: &EnumDecl, enum_id: u16) {
		let mut variants: FxHashMap<Symbol, VariantInfo> =
			FxHashMap::with_capacity_and_hasher(decl.variants.len(), Default::default());

		for var_def in &decl.variants {
			if let Some(prev) = variants.get(&var_def.name) {
				self.errors.push(SemaError::DuplicateEnumVariant {
					variant: self.sym_name(var_def.name).to_string(),
					enum_name: self.sym_name(decl.name).to_string(),
					span: var_def.span,
					first_defined: prev.span,
				});
				continue;
			}

			let variant_idx = variants.len() as u32;
			let shape = match &var_def.kind {
				VariantKind::Unit => VariantShape::Unit,
				VariantKind::Tuple(anns) => {
					VariantShape::Tuple(anns.iter().map(|ann| self.resolve_ann(ann)).collect())
				}
				VariantKind::Struct(field_defs) => VariantShape::Struct {
					fields: self.collect_variant_fields(decl.name, var_def.name, field_defs),
				},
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

		self.env.enum_defs.insert(
			decl.name,
			EnumInfo {
				enum_id,
				variants,
				span: decl.span,
			},
		);
	}

	fn collect_variant_fields(
		&mut self,
		enum_name: Symbol,
		variant_name: Symbol,
		field_defs: &[FieldDef],
	) -> FxIndexMap<Symbol, TypeId> {
		let mut fields = FxIndexMap::with_capacity_and_hasher(field_defs.len(), Default::default());
		let mut spans: FxHashMap<Symbol, Span> =
			FxHashMap::with_capacity_and_hasher(field_defs.len(), Default::default());

		for f in field_defs {
			if let Some(&prev_span) = spans.get(&f.name) {
				self.errors.push(SemaError::DuplicateVariantField {
					field: self.sym_name(f.name).to_string(),
					enum_name: self.sym_name(enum_name).to_string(),
					variant: self.sym_name(variant_name).to_string(),
					span: f.span,
					first_defined: prev_span,
				});
				continue;
			}

			let ty = self.resolve_ann(&f.type_ann);
			spans.insert(f.name, f.span);
			fields.insert(f.name, ty);
		}

		fields
	}

	pub(super) fn register_interface(&mut self, decl: &InterfaceDecl, interface_id: u32) {
		let iface_str = self.sym_name(decl.name);
		let mut methods: FxIndexMap<Symbol, InterfaceMethodInfo> =
			FxIndexMap::with_capacity_and_hasher(decl.methods.len(), Default::default());

		for sig in &decl.methods {
			let method_str = self.sym_name(sig.name);
			if let Some(prev) = methods.get(&sig.name) {
				self.errors.push(SemaError::DuplicateInterfaceMethod {
					method: method_str.to_string(),
					interface: iface_str.to_string(),
					span: sig.span,
					first_defined: prev.span,
				});
				continue;
			}

			let (has_self, params) = self.collect_method_params(&sig.params);
			if !has_self {
				self.errors.push(SemaError::InterfaceMethodMissingSelf {
					method: method_str.to_string(),
					interface: iface_str.to_string(),
					span: sig.span,
				});
			}

			let ret_type = self.resolve_callable_return(
				sig.ret_type.as_ref(),
				sig.throws_type.as_ref(),
				TypeId::UNIT,
			);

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

		self.env.interface_defs.insert(
			decl.name,
			InterfaceInfo {
				interface_id,
				methods,
				span: decl.span,
			},
		);
	}

	pub(super) fn register_fn(&mut self, decl: &FnDecl) {
		let fn_name = self.sym_name(decl.name);
		if BuiltinFn::from_name(fn_name).is_some() {
			self.errors.push(SemaError::RedefineBuiltin {
				name: fn_name.to_string(),
				span: decl.span,
			});
			return;
		}

		if let Some(prev) = self.env.fn_sigs.get(&decl.name) {
			self.errors.push(SemaError::DuplicateFunction {
				name: fn_name.to_string(),
				span: decl.span,
				first_defined: prev.span,
			});
			return;
		}

		let mut params = Vec::with_capacity(decl.params.len());
		for param in &decl.params {
			match param {
				Param::SelfParam { span } => {
					self.errors.push(SemaError::SelfOutsideImpl { span: *span });
					params.push(TypeId::UNKNOWN);
				}
				Param::Named { type_ann, .. } => {
					let ty = type_ann
						.as_ref()
						.map_or(TypeId::UNKNOWN, |ann| self.resolve_ann(ann));
					params.push(ty);
				}
			}
		}

		let ret_type = self.resolve_callable_return(
			decl.ret_type.as_ref(),
			decl.throws_type.as_ref(),
			TypeId::UNKNOWN,
		);

		self.env.fn_sigs.insert(
			decl.name,
			FnSigInfo {
				params,
				ret_type,
				span: decl.span,
			},
		);
	}
}
