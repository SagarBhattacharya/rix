use rustc_hash::FxHashSet;

use crate::FxIndexMap;
use crate::errors::SemaError;
use crate::frontend::ast::{
	EnumInitPayload, EnumPatternPayload, ExprId, FieldInit, MatchArm, PatternId, PatternKind, Span,
	Symbol,
};
use crate::frontend::semantic::check::{Checker, LocalBinding};
use crate::frontend::semantic::collect::syms::VariantShape;
use crate::frontend::semantic::collect::types::{TypeId, TypeKind};

impl Checker<'_> {
	pub(super) fn check_enum_init(
		&mut self,
		span: Span,
		enum_name: Symbol,
		variant: Symbol,
		payload: &EnumInitPayload,
	) -> TypeId {
		let enum_str = self.sym_name(enum_name);
		let var_str = self.sym_name(variant);

		let Some(enum_info) = self.env.enum_defs.get(&enum_name).cloned() else {
			self.check_enum_payload_exprs(payload);
			self.errors.push(SemaError::UndefinedEnum {
				name: enum_str.to_string(),
				span,
			});
			return TypeId::UNKNOWN;
		};

		let enum_ty = self.env.types.intern_enum(enum_info.enum_id, enum_name);

		let Some(var_info) = enum_info.variants.get(&variant) else {
			self.check_enum_payload_exprs(payload);
			self.errors.push(SemaError::UndefinedEnumVariant {
				enum_name: enum_str.to_string(),
				variant: var_str.to_string(),
				span,
			});
			return enum_ty;
		};

		match (&var_info.shape, payload) {
			(VariantShape::Unit, EnumInitPayload::Unit) => {}
			(VariantShape::Tuple(expected_tys), EnumInitPayload::Tuple(exprs)) => {
				if exprs.len() != expected_tys.len() {
					self.errors.push(SemaError::EnumTupleArityMismatch {
						enum_name: enum_str.to_string(),
						variant: var_str.to_string(),
						expected: expected_tys.len(),
						found: exprs.len(),
						span,
					});
				}
				for (&expr_id, &expected) in exprs.iter().zip(expected_tys) {
					let actual = self.check_expr(expr_id);
					if !self.env.is_assignable(expected, actual) {
						self.errors.push(SemaError::EnumTuplePayloadTypeMismatch {
							expected: self.ty_name(expected),
							found: self.ty_name(actual),
							span: self.ast[expr_id].span,
						});
					}
				}
				for &expr_id in exprs.iter().skip(expected_tys.len()) {
					self.check_expr(expr_id);
				}
			}
			(VariantShape::Struct { fields }, EnumInitPayload::Struct(inits)) => {
				self.check_variant_struct_inits(span, enum_name, variant, fields, inits);
			}
			_ => {
				self.check_enum_payload_exprs(payload);
				self.errors.push(SemaError::EnumPayloadKindMismatch {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					span,
				});
			}
		}

		enum_ty
	}

	fn check_enum_payload_exprs(&mut self, payload: &EnumInitPayload) {
		match payload {
			EnumInitPayload::Unit => {}
			EnumInitPayload::Tuple(exprs) => {
				for &e in exprs {
					self.check_expr(e);
				}
			}
			EnumInitPayload::Struct(inits) => {
				for f in inits {
					self.check_expr(f.value);
				}
			}
		}
	}

	fn check_variant_struct_inits(
		&mut self,
		span: Span,
		enum_name: Symbol,
		variant: Symbol,
		declared: &FxIndexMap<Symbol, TypeId>,
		inits: &[FieldInit],
	) {
		let enum_str = self.sym_name(enum_name);
		let var_str = self.sym_name(variant);
		let mut seen = FxHashSet::with_capacity_and_hasher(inits.len(), Default::default());

		for init in inits {
			let val_ty = self.check_expr(init.value);
			let field_str = self.sym_name(init.name);
			let Some(&expected_ty) = declared.get(&init.name) else {
				self.errors.push(SemaError::UnknownVariantField {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					field: field_str.to_string(),
					span: init.span,
				});
				continue;
			};
			if !seen.insert(init.name) {
				self.errors.push(SemaError::DuplicateVariantFieldInit {
					field: field_str.to_string(),
					span: init.span,
				});
				continue;
			}
			if !self.env.is_assignable(expected_ty, val_ty) {
				self.errors.push(SemaError::FieldInitTypeMismatch {
					field: field_str.to_string(),
					expected: self.ty_name(expected_ty),
					found: self.ty_name(val_ty),
					span: self.ast[init.value].span,
				});
			}
		}

		let missing: Vec<&str> = declared
			.keys()
			.filter(|k| !seen.contains(*k))
			.map(|&k| self.sym_name(k))
			.collect();
		if !missing.is_empty() {
			self.errors.push(SemaError::MissingVariantFields {
				enum_name: enum_str.to_string(),
				variant: var_str.to_string(),
				missing: missing.join(", "),
				span,
			});
		}
	}

	pub(super) fn check_match(
		&mut self,
		match_id: ExprId,
		scrutinee: ExprId,
		arms: &[MatchArm],
	) -> TypeId {
		let match_span = self.ast[match_id].span;
		let scrutinee_ty = self.check_expr(scrutinee);

		if arms.is_empty() {
			self.errors.push(SemaError::EmptyMatch { span: match_span });
			return TypeId::UNKNOWN;
		}

		let mut unified_body_ty: Option<TypeId> = None;
		for arm in arms {
			self.push_scope();
			self.check_pattern(arm.pattern, scrutinee_ty);
			let body_ty = self.check_expr(arm.body);
			self.pop_scope();

			unified_body_ty = Some(match unified_body_ty {
				None => body_ty,
				Some(prev) if prev == body_ty => prev,
				Some(_) => TypeId::UNKNOWN,
			});
		}

		let exhaustive = self.verify_exhaustiveness(match_span, scrutinee_ty, arms);
		self.exhaustive_matches[match_id] = exhaustive;

		unified_body_ty.unwrap_or(TypeId::UNKNOWN)
	}

	fn check_pattern(&mut self, pattern_id: PatternId, expected_ty: TypeId) {
		let pattern = &self.ast[pattern_id];
		match &pattern.kind {
			PatternKind::Wildcard => {}

			PatternKind::Ident(name) => {
				if self.current_binding(*name).is_some() {
					self.errors.push(SemaError::DuplicatePatternBinding {
						name: self.sym_name(*name).to_string(),
						span: pattern.span,
					});
					return;
				}
				self.bind(
					*name,
					LocalBinding::Immutable {
						ty: expected_ty,
						span: pattern.span,
					},
				);
			}

			PatternKind::Int(_) => {
				if !matches!(expected_ty, TypeId::INT | TypeId::UNKNOWN) {
					self.errors.push(SemaError::PatternTypeMismatch {
						expected: self.ty_name(expected_ty),
						found: "Int",
						span: pattern.span,
					});
				}
			}

			PatternKind::Bool(_) => {
				if !matches!(expected_ty, TypeId::BOOL | TypeId::UNKNOWN) {
					self.errors.push(SemaError::PatternTypeMismatch {
						expected: self.ty_name(expected_ty),
						found: "Bool",
						span: pattern.span,
					});
				}
			}

			PatternKind::Struct { name, fields } => {
				let struct_str = self.sym_name(*name);
				let Some(info) = self.env.struct_defs.get(name).cloned() else {
					self.errors.push(SemaError::UndefinedStructInPattern {
						name: struct_str.to_string(),
						span: pattern.span,
					});
					return;
				};
				if let TypeKind::Struct(expected_id) = self.env.types.kind(expected_ty)
					&& expected_id != info.type_id
				{
					self.errors.push(SemaError::StructPatternTypeMismatch {
						name: struct_str.to_string(),
						span: pattern.span,
					});
				}

				for fp in fields {
					let field_str = self.sym_name(fp.name);
					let Some(&field_ty) = info.fields.get(&fp.name) else {
						self.errors.push(SemaError::UnknownStructField {
							struct_name: struct_str.to_string(),
							field: field_str.to_string(),
							span: fp.span,
						});
						continue;
					};
					match fp.pattern {
						Some(sub_pat) => self.check_pattern(sub_pat, field_ty),
						None => {
							if self.current_binding(fp.name).is_some() {
								self.errors.push(SemaError::DuplicatePatternBinding {
									name: field_str.to_string(),
									span: fp.span,
								});
							} else {
								self.bind(
									fp.name,
									LocalBinding::Immutable {
										ty: field_ty,
										span: fp.span,
									},
								);
							}
						}
					}
				}
			}

			PatternKind::Enum {
				enum_name,
				variant,
				payload,
			} => {
				let enum_str = self.sym_name(*enum_name);
				let var_str = self.sym_name(*variant);
				let Some(enum_info) = self.env.enum_defs.get(enum_name).cloned() else {
					self.errors.push(SemaError::UndefinedEnumInPattern {
						name: enum_str.to_string(),
						span: pattern.span,
					});
					return;
				};
				if let TypeKind::Enum(expected_id) = self.env.types.kind(expected_ty)
					&& expected_id != enum_info.enum_id
				{
					self.errors.push(SemaError::EnumPatternTypeMismatch {
						name: enum_str.to_string(),
						span: pattern.span,
					});
				}

				let Some(var_info) = enum_info.variants.get(variant).cloned() else {
					self.errors.push(SemaError::UndefinedEnumVariant {
						enum_name: enum_str.to_string(),
						variant: var_str.to_string(),
						span: pattern.span,
					});
					return;
				};

				match (&var_info.shape, payload) {
					(VariantShape::Unit, EnumPatternPayload::Unit) => {}
					(VariantShape::Tuple(item_tys), EnumPatternPayload::Tuple(sub_pats)) => {
						if sub_pats.len() != item_tys.len() {
							self.errors.push(SemaError::EnumTupleArityMismatch {
								enum_name: enum_str.to_string(),
								variant: var_str.to_string(),
								expected: item_tys.len(),
								found: sub_pats.len(),
								span: pattern.span,
							});
						}
						for (&sub_pat, &item_ty) in sub_pats.iter().zip(item_tys) {
							self.check_pattern(sub_pat, item_ty);
						}
					}
					(VariantShape::Struct { fields }, EnumPatternPayload::Struct(fps)) => {
						for fp in fps {
							let field_str = self.sym_name(fp.name);
							let Some(&field_ty) = fields.get(&fp.name) else {
								self.errors.push(SemaError::UnknownVariantField {
									enum_name: enum_str.to_string(),
									variant: var_str.to_string(),
									field: field_str.to_string(),
									span: fp.span,
								});
								continue;
							};
							match fp.pattern {
								Some(sub_pat) => self.check_pattern(sub_pat, field_ty),
								None => {
									if self.current_binding(fp.name).is_some() {
										self.errors.push(SemaError::DuplicatePatternBinding {
											name: field_str.to_string(),
											span: fp.span,
										});
									} else {
										self.bind(
											fp.name,
											LocalBinding::Immutable {
												ty: field_ty,
												span: fp.span,
											},
										);
									}
								}
							}
						}
					}
					_ => {
						self.errors.push(SemaError::EnumPatternKindMismatch {
							enum_name: enum_str.to_string(),
							variant: var_str.to_string(),
							span: pattern.span,
						});
					}
				}
			}

			PatternKind::Float(_) | PatternKind::Str(_) => {
				self
					.errors
					.push(SemaError::UnsupportedLiteralPattern { span: pattern.span });
			}

			PatternKind::Error => {}
		}
	}

	fn verify_exhaustiveness(
		&mut self,
		match_span: Span,
		scrutinee_ty: TypeId,
		arms: &[MatchArm],
	) -> bool {
		if arms.iter().any(|arm| self.is_irrefutable(arm.pattern)) {
			return true;
		}

		// Infer enum type from arms if scrutinee is gradually typed (`Unknown`).
		let effective_ty = if scrutinee_ty == TypeId::UNKNOWN {
			arms
				.iter()
				.find_map(|arm| match &self.ast[arm.pattern].kind {
					PatternKind::Enum { enum_name, .. } => self
						.env
						.enum_defs
						.get(enum_name)
						.map(|e| self.env.types.intern_enum(e.enum_id, *enum_name)),
					_ => None,
				})
				.unwrap_or(TypeId::UNKNOWN)
		} else {
			scrutinee_ty
		};

		match self.env.types.kind(effective_ty) {
			TypeKind::Enum(enum_id) => {
				let Some((enum_sym, enum_info)) = self
					.env
					.enum_defs
					.iter()
					.find(|(_, info)| info.enum_id == enum_id)
					.map(|(&s, i)| (s, i.clone()))
				else {
					return false;
				};

				let mut covered = FxHashSet::default();
				for arm in arms {
					if let PatternKind::Enum {
						enum_name: pat_enum,
						variant,
						payload,
					} = &self.ast[arm.pattern].kind
						&& *pat_enum == enum_sym
						&& self.is_payload_irrefutable(payload)
					{
						covered.insert(*variant);
					}
				}

				let enum_str = self.sym_name(enum_sym);
				let mut missing: Vec<String> = enum_info
					.variants
					.keys()
					.filter(|v| !covered.contains(*v))
					.map(|&v| format!("{enum_str}::{}", self.sym_name(v)))
					.collect();
				missing.sort();

				if !missing.is_empty() {
					self.errors.push(SemaError::NonExhaustiveMatch {
						missing: format!("`{}` not covered", missing.join("`, `")),
						span: match_span,
					});
					return false;
				}
				true
			}

			TypeKind::Bool => {
				let mut has_true = false;
				let mut has_false = false;
				for arm in arms {
					match self.ast[arm.pattern].kind {
						PatternKind::Bool(true) => has_true = true,
						PatternKind::Bool(false) => has_false = true,
						_ => {}
					}
				}
				if !has_true || !has_false {
					let missing = match (has_true, has_false) {
						(false, false) => "`true` and `false`",
						(false, true) => "`true`",
						(true, false) => "`false`",
						(true, true) => unreachable!(),
					};
					self.errors.push(SemaError::NonExhaustiveMatch {
						missing: format!("{missing} not covered"),
						span: match_span,
					});
					return false;
				}
				true
			}

			TypeKind::Int
			| TypeKind::Float
			| TypeKind::Str
			| TypeKind::Unit
			| TypeKind::List(_)
			| TypeKind::Struct(_)
			| TypeKind::Interface(_) => {
				self.errors.push(SemaError::NonExhaustiveMatch {
					missing: "wildcard `_` arm required".to_string(),
					span: match_span,
				});
				false
			}

			// Gradually typed (`Unknown`) scrutinee without enum arms: allow, emit `__rix_rt_trap` fallback.
			TypeKind::Option(_) | TypeKind::Result { .. } | TypeKind::Unknown => false,
		}
	}

	fn is_irrefutable(&self, pattern_id: PatternId) -> bool {
		match &self.ast[pattern_id].kind {
			PatternKind::Wildcard | PatternKind::Ident(_) => true,
			PatternKind::Struct { fields, .. } => fields
				.iter()
				.all(|fp| fp.pattern.is_none_or(|sub| self.is_irrefutable(sub))),
			_ => false,
		}
	}

	fn is_payload_irrefutable(&self, payload: &EnumPatternPayload) -> bool {
		match payload {
			EnumPatternPayload::Unit => true,
			EnumPatternPayload::Tuple(pats) => pats.iter().all(|&p| self.is_irrefutable(p)),
			EnumPatternPayload::Struct(fps) => fps
				.iter()
				.all(|fp| fp.pattern.is_none_or(|sub| self.is_irrefutable(sub))),
		}
	}
}
