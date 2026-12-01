use rix_abi::BuiltinFn;
use rustc_hash::FxHashMap;

use crate::FxIndexMap;
use crate::backend::rix_ir::StructLayout;
use crate::diagnostics::SemaError;
use crate::parser::frontend::ast::{
	EnumDecl, FieldDef, FnDecl, InterfaceDecl, ItemId, ItemKind, Param, Span, StructDecl, Symbol,
	VariantKind,
};
use crate::sema::collect::GraphCollector;
use crate::sema::defs::{
	DefId, DefMeta, EnumId, EnumInfo, FnId, FnSigInfo, GlobalDef, InterfaceId, InterfaceInfo,
	InterfaceMethodInfo, StructId, StructInfo, VariantInfo, VariantShape,
};
use crate::sema::loader::module::ModuleId;
use crate::sema::types::TypeId;

impl GraphCollector<'_> {
	/// Pass 1: Pre-register nominal types and free functions into `DefRegistry`
	/// and record them in the owning module's `ModuleScope`.
	pub(super) fn preregister_module(&mut self, mod_id: ModuleId) {
		let is_entry = mod_id == self.graph.entry;
		let items: Vec<ItemId> = self.graph.module(mod_id).parsed.program.items.clone();

		for item_id in items {
			let unit = self.graph.module(mod_id);
			let item = &unit.parsed.ast[item_id];
			let is_pub = item.is_pub;

			match &item.kind {
				ItemKind::Struct(decl) => {
					if !self.check_local_type_slot(mod_id, decl.name, decl.span) {
						continue;
					}
					let id = self.registry.structs.push_and_get_key(GlobalDef {
						meta: DefMeta {
							module: mod_id,
							name: decl.name,
							is_pub,
							span: decl.span,
						},
						info: StructInfo::default(),
					});
					self.registry.struct_layouts.push(StructLayout {
						name: format!("{}${}", unit.canonical_path, self.sym_name(decl.name)),
						fields: Vec::new(),
					});
					self.registry.types.intern_struct(id.0, decl.name);

					let def = DefId::Struct(id);
					self.scopes[mod_id].types.insert(decl.name, def);
					self.scopes[mod_id]
						.declared_items
						.insert(decl.name, (def, is_pub, decl.span));
					self.local_items.insert((mod_id, item_id), def);
				}

				ItemKind::Enum(decl) => {
					if !self.check_local_type_slot(mod_id, decl.name, decl.span) {
						continue;
					}
					let enum_num = u16::try_from(self.registry.enums.len() + 2)
						.expect("too many enums across module graph");
					let id = EnumId(enum_num);
					self.registry.enums.push(GlobalDef {
						meta: DefMeta {
							module: mod_id,
							name: decl.name,
							is_pub,
							span: decl.span,
						},
						info: EnumInfo::default(),
					});
					self.registry.types.intern_enum(id.0, decl.name);

					let def = DefId::Enum(id);
					self.scopes[mod_id].types.insert(decl.name, def);
					self.scopes[mod_id]
						.declared_items
						.insert(decl.name, (def, is_pub, decl.span));
					self.local_items.insert((mod_id, item_id), def);
				}

				ItemKind::Interface(decl) => {
					if !self.check_local_type_slot(mod_id, decl.name, decl.span) {
						continue;
					}
					let id = self.registry.interfaces.push_and_get_key(GlobalDef {
						meta: DefMeta {
							module: mod_id,
							name: decl.name,
							is_pub,
							span: decl.span,
						},
						info: InterfaceInfo::default(),
					});
					self.registry.types.intern_interface(id.0, decl.name);

					let def = DefId::Interface(id);
					self.scopes[mod_id].types.insert(decl.name, def);
					self.scopes[mod_id]
						.declared_items
						.insert(decl.name, (def, is_pub, decl.span));
					self.local_items.insert((mod_id, item_id), def);
				}

				ItemKind::Fn(decl) => {
					let fn_name = self.sym_name(decl.name);
					if BuiltinFn::from_name(fn_name).is_some() {
						self.emit_in(
							mod_id,
							SemaError::RedefineBuiltin {
								name: fn_name.to_string(),
								span: decl.span,
							},
						);
						continue;
					}
					if let Some(&prev_fn) = self.scopes[mod_id].values.get(&decl.name) {
						self.emit_in(
							mod_id,
							SemaError::DuplicateFunction {
								name: fn_name.to_string(),
								span: decl.span,
								first_defined: self.registry.fn_def(prev_fn).meta.span,
							},
						);
						continue;
					}

					let mangled_name = if is_entry && fn_name == "main" {
						"main".to_string()
					} else {
						format!("{}${fn_name}", unit.canonical_path)
					};

					let id = self.registry.fns.push_and_get_key(GlobalDef {
						meta: DefMeta {
							module: mod_id,
							name: decl.name,
							is_pub,
							span: decl.span,
						},
						info: FnSigInfo {
							mangled_name,
							params: Vec::new(),
							ret_type: TypeId::UNKNOWN,
							span: decl.span,
						},
					});

					let def = DefId::Fn(id);
					self.scopes[mod_id].values.insert(decl.name, id);
					self.scopes[mod_id]
						.declared_items
						.insert(decl.name, (def, is_pub, decl.span));
					self.local_items.insert((mod_id, item_id), def);
				}

				ItemKind::Import(_) | ItemKind::Impl(_) | ItemKind::Error => {}
			}
		}
	}

	fn check_local_type_slot(&mut self, mod_id: ModuleId, name: Symbol, span: Span) -> bool {
		let name_str = self.sym_name(name);
		if matches!(name_str, "Option" | "Result") {
			self.emit_in(
				mod_id,
				SemaError::ReservedBuiltinType {
					name: name_str.to_string(),
					span,
				},
			);
			return false;
		}
		if let Some(&prev_def) = self.scopes[mod_id].types.get(&name) {
			let first_defined = self.def_span(prev_def);
			self.emit_in(
				mod_id,
				SemaError::DuplicateType {
					name: name_str.to_string(),
					span,
					first_defined,
				},
			);
			return false;
		}
		true
	}

	/// Pass 3: Resolve struct fields, enum variants, interface method signatures, and fn signatures.
	pub(super) fn resolve_module_decls(&mut self, mod_id: ModuleId) {
		let items: Vec<ItemId> = self.graph.module(mod_id).parsed.program.items.clone();

		for item_id in items {
			let Some(&def_id) = self.local_items.get(&(mod_id, item_id)) else {
				continue;
			};

			match def_id {
				DefId::Struct(struct_id) => {
					let decl = match &self.graph.module(mod_id).parsed.ast[item_id].kind {
						ItemKind::Struct(d) => d.clone(),
						_ => unreachable!(),
					};
					self.resolve_struct_fields(mod_id, struct_id, &decl);
				}
				DefId::Enum(enum_id) => {
					let decl = match &self.graph.module(mod_id).parsed.ast[item_id].kind {
						ItemKind::Enum(d) => d.clone(),
						_ => unreachable!(),
					};
					self.resolve_enum_variants(mod_id, enum_id, &decl);
				}
				DefId::Interface(iface_id) => {
					let decl = match &self.graph.module(mod_id).parsed.ast[item_id].kind {
						ItemKind::Interface(d) => d.clone(),
						_ => unreachable!(),
					};
					self.resolve_interface_methods(mod_id, iface_id, &decl);
				}
				DefId::Fn(fn_id) => {
					let decl = match &self.graph.module(mod_id).parsed.ast[item_id].kind {
						ItemKind::Fn(d) => d.clone(),
						_ => unreachable!(),
					};
					self.resolve_fn_sig(mod_id, fn_id, &decl);
				}
			}
		}
	}

	fn resolve_struct_fields(&mut self, mod_id: ModuleId, struct_id: StructId, decl: &StructDecl) {
		let mut fields: FxIndexMap<Symbol, TypeId> =
			FxIndexMap::with_capacity_and_hasher(decl.fields.len(), Default::default());
		let mut field_spans: FxHashMap<Symbol, Span> =
			FxHashMap::with_capacity_and_hasher(decl.fields.len(), Default::default());

		for field in &decl.fields {
			if let Some(&prev_span) = field_spans.get(&field.name) {
				self.emit_in(
					mod_id,
					SemaError::DuplicateStructField {
						field: self.sym_name(field.name).to_string(),
						struct_name: self.sym_name(decl.name).to_string(),
						span: field.span,
						first_defined: prev_span,
					},
				);
				continue;
			}
			let ty = self.resolve_ann(mod_id, &field.type_ann);
			field_spans.insert(field.name, field.span);
			fields.insert(field.name, ty);
		}

		self.registry.struct_layouts[struct_id.index()].fields = fields
			.keys()
			.map(|&s| self.sym_name(s).to_string())
			.collect();
		self.registry.structs[struct_id].info.fields = fields;
	}

	fn resolve_enum_variants(&mut self, mod_id: ModuleId, enum_id: EnumId, decl: &EnumDecl) {
		let mut variants: FxHashMap<Symbol, VariantInfo> =
			FxHashMap::with_capacity_and_hasher(decl.variants.len(), Default::default());

		for var_def in &decl.variants {
			if let Some(prev) = variants.get(&var_def.name) {
				self.emit_in(
					mod_id,
					SemaError::DuplicateEnumVariant {
						variant: self.sym_name(var_def.name).to_string(),
						enum_name: self.sym_name(decl.name).to_string(),
						span: var_def.span,
						first_defined: prev.span,
					},
				);
				continue;
			}

			let variant_idx = variants.len() as u32;
			let shape = match &var_def.kind {
				VariantKind::Unit => VariantShape::Unit,
				VariantKind::Tuple(anns) => VariantShape::Tuple(
					anns
						.iter()
						.map(|ann| self.resolve_ann(mod_id, ann))
						.collect(),
				),
				VariantKind::Struct(field_defs) => VariantShape::Struct {
					fields: self.collect_variant_fields(mod_id, decl.name, var_def.name, field_defs),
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

		self.registry.enum_def_mut(enum_id).info.variants = variants;
	}

	fn collect_variant_fields(
		&mut self,
		mod_id: ModuleId,
		enum_name: Symbol,
		variant_name: Symbol,
		field_defs: &[FieldDef],
	) -> FxIndexMap<Symbol, TypeId> {
		let mut fields = FxIndexMap::with_capacity_and_hasher(field_defs.len(), Default::default());
		let mut spans: FxHashMap<Symbol, Span> =
			FxHashMap::with_capacity_and_hasher(field_defs.len(), Default::default());

		for f in field_defs {
			if let Some(&prev_span) = spans.get(&f.name) {
				self.emit_in(
					mod_id,
					SemaError::DuplicateVariantField {
						field: self.sym_name(f.name).to_string(),
						enum_name: self.sym_name(enum_name).to_string(),
						variant: self.sym_name(variant_name).to_string(),
						span: f.span,
						first_defined: prev_span,
					},
				);
				continue;
			}
			let ty = self.resolve_ann(mod_id, &f.type_ann);
			spans.insert(f.name, f.span);
			fields.insert(f.name, ty);
		}

		fields
	}

	fn resolve_interface_methods(
		&mut self,
		mod_id: ModuleId,
		iface_id: InterfaceId,
		decl: &InterfaceDecl,
	) {
		let iface_str = self.sym_name(decl.name);
		let mut methods: FxIndexMap<Symbol, InterfaceMethodInfo> =
			FxIndexMap::with_capacity_and_hasher(decl.methods.len(), Default::default());

		for sig in &decl.methods {
			let method_str = self.sym_name(sig.name);
			if let Some(prev) = methods.get(&sig.name) {
				self.emit_in(
					mod_id,
					SemaError::DuplicateInterfaceMethod {
						method: method_str.to_string(),
						interface: iface_str.to_string(),
						span: sig.span,
						first_defined: prev.span,
					},
				);
				continue;
			}

			let (has_self, params) = self.collect_method_params(mod_id, &sig.params);
			if !has_self {
				self.emit_in(
					mod_id,
					SemaError::InterfaceMethodMissingSelf {
						method: method_str.to_string(),
						interface: iface_str.to_string(),
						span: sig.span,
					},
				);
			}

			let ret_type = self.resolve_callable_return(
				mod_id,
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

		self.registry.interfaces[iface_id].info.methods = methods;
	}

	fn resolve_fn_sig(&mut self, mod_id: ModuleId, fn_id: FnId, decl: &FnDecl) {
		let mut params = Vec::with_capacity(decl.params.len());
		for param in &decl.params {
			match param {
				Param::SelfParam { span } => {
					self.emit_in(mod_id, SemaError::SelfOutsideImpl { span: *span });
					params.push(TypeId::UNKNOWN);
				}
				Param::Named { type_ann, .. } => {
					let ty = type_ann
						.as_ref()
						.map_or(TypeId::UNKNOWN, |ann| self.resolve_ann(mod_id, ann));
					params.push(ty);
				}
			}
		}

		let ret_type = self.resolve_callable_return(
			mod_id,
			decl.ret_type.as_ref(),
			decl.throws_type.as_ref(),
			TypeId::UNKNOWN,
		);

		let info = &mut self.registry.fns[fn_id].info;
		info.params = params;
		info.ret_type = ret_type;
	}
}
