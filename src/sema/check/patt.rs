use rustc_hash::FxHashSet;

use crate::FxIndexMap;
use crate::diagnostics::SemaError;
use crate::parser::ast::{
	EnumInitPayload, EnumPatternPayload, ExprId, FieldInit, MatchArm, PatternId, PatternKind, Span,
	Symbol,
};
use crate::sema::check::{Checker, LocalBinding};
use crate::sema::defs::{DefId, EnumId, StructId, VariantShape};
use crate::sema::types::{TypeId, TypeKind};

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

		if matches!(enum_str, "Option" | "Result") {
			return self.check_builtin_enum_init(span, enum_str, var_str, payload);
		}

		let Some(&DefId::Enum(enum_id)) = self.scope.types.get(&enum_name) else {
			self.check_enum_payload_exprs(payload);
			self.errors.push(SemaError::UndefinedEnum {
				name: enum_str.to_string(),
				span,
			});
			return TypeId::UNKNOWN;
		};

		let enum_ty = self.registry.types.intern_enum(enum_id.0, enum_name);
		let variants = self.registry.enum_def(enum_id).info.variants.clone();

		let Some(var_info) = variants.get(&variant) else {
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
					let actual = self.check_expr_expected(expr_id, expected);
					if !self.registry.is_assignable(expected, actual) {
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

	fn check_builtin_enum_init(
		&mut self,
		span: Span,
		enum_str: &str,
		var_str: &str,
		payload: &EnumInitPayload,
	) -> TypeId {
		match (enum_str, var_str) {
			("Option", "Some") => {
				let inner = self.check_single_tuple_init(span, "Option", "Some", payload);
				self.registry.types.intern_option(inner)
			}
			("Option", "None") => {
				if !matches!(payload, EnumInitPayload::Unit) {
					self.check_enum_payload_exprs(payload);
					self.errors.push(SemaError::EnumPayloadKindMismatch {
						enum_name: "Option".to_string(),
						variant: "None".to_string(),
						span,
					});
				}
				self.registry.types.intern_option(TypeId::UNKNOWN)
			}
			("Result", "Ok") => {
				let ok = self.check_single_tuple_init(span, "Result", "Ok", payload);
				self.registry.types.intern_result(ok, TypeId::UNKNOWN)
			}
			("Result", "Err") => {
				let err = self.check_single_tuple_init(span, "Result", "Err", payload);
				self.registry.types.intern_result(TypeId::UNKNOWN, err)
			}
			_ => {
				self.check_enum_payload_exprs(payload);
				self.errors.push(SemaError::UndefinedEnumVariant {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					span,
				});
				match enum_str {
					"Option" => self.registry.types.intern_option(TypeId::UNKNOWN),
					_ => self
						.registry
						.types
						.intern_result(TypeId::UNKNOWN, TypeId::UNKNOWN),
				}
			}
		}
	}

	fn check_single_tuple_init(
		&mut self,
		span: Span,
		enum_str: &str,
		var_str: &str,
		payload: &EnumInitPayload,
	) -> TypeId {
		let EnumInitPayload::Tuple(exprs) = payload else {
			self.check_enum_payload_exprs(payload);
			self.errors.push(SemaError::EnumPayloadKindMismatch {
				enum_name: enum_str.to_string(),
				variant: var_str.to_string(),
				span,
			});
			return TypeId::UNKNOWN;
		};
		if exprs.len() != 1 {
			self.errors.push(SemaError::EnumTupleArityMismatch {
				enum_name: enum_str.to_string(),
				variant: var_str.to_string(),
				expected: 1,
				found: exprs.len(),
				span,
			});
		}
		let mut first = TypeId::UNKNOWN;
		for (i, &expr_id) in exprs.iter().enumerate() {
			let ty = self.check_expr(expr_id);
			if i == 0 {
				first = ty;
			}
		}
		first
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
			let field_str = self.sym_name(init.name);
			let Some(&expected_ty) = declared.get(&init.name) else {
				self.check_expr(init.value);
				self.errors.push(SemaError::UnknownVariantField {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					field: field_str.to_string(),
					span: init.span,
				});
				continue;
			};
			let val_ty = self.check_expr_expected(init.value, expected_ty);
			if !seen.insert(init.name) {
				self.errors.push(SemaError::DuplicateVariantFieldInit {
					field: field_str.to_string(),
					span: init.span,
				});
				continue;
			}
			if !self.registry.is_assignable(expected_ty, val_ty) {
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
		self.check_match_expected(match_id, scrutinee, arms, None)
	}

	pub(super) fn check_match_expected(
		&mut self,
		match_id: ExprId,
		scrutinee: ExprId,
		arms: &[MatchArm],
		expected: Option<TypeId>,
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
			let body_ty = match expected {
				Some(ty) => self.check_expr_expected(arm.body, ty),
				None => self.check_expr(arm.body),
			};
			self.pop_scope();

			if let Some(expected) = expected
				&& !self.registry.is_assignable(expected, body_ty)
			{
				self.errors.push(SemaError::TypeMismatch {
					expected: self.ty_name(expected),
					found: self.ty_name(body_ty),
					span: self.ast[arm.body].span,
				});
			}

			unified_body_ty = Some(match unified_body_ty {
				None => body_ty,
				Some(prev) => self.registry.unify(prev, body_ty),
			});
		}

		let exhaustive = self.verify_exhaustiveness(match_span, scrutinee_ty, arms);
		self.exhaustive_matches[match_id] = exhaustive;

		let out_ty = match (expected, unified_body_ty) {
			(Some(_), Some(TypeId::NEVER)) if exhaustive => TypeId::NEVER,
			(Some(exp), _) => exp,
			(None, Some(ty)) if ty == TypeId::NEVER && !exhaustive => TypeId::UNKNOWN,
			(None, Some(ty)) => ty,
			(None, None) => TypeId::UNKNOWN,
		};

		self.expr_types[match_id] = out_ty;
		out_ty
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
				let Some(&DefId::Struct(struct_id)) = self.scope.types.get(name) else {
					self.errors.push(SemaError::UndefinedStructInPattern {
						name: struct_str.to_string(),
						span: pattern.span,
					});
					return;
				};
				if let TypeKind::Struct(expected_id) = self.registry.types.kind(expected_ty)
					&& expected_id != struct_id.0
				{
					self.errors.push(SemaError::StructPatternTypeMismatch {
						name: struct_str.to_string(),
						span: pattern.span,
					});
				}

				let expected_fields = self.registry.struct_def(struct_id).info.fields.clone();
				for fp in fields {
					let field_str = self.sym_name(fp.name);
					let Some(&field_ty) = expected_fields.get(&fp.name) else {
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

				if matches!(enum_str, "Option" | "Result") {
					self.check_builtin_enum_pattern(pattern.span, expected_ty, enum_str, var_str, payload);
					return;
				}

				let Some(&DefId::Enum(enum_id)) = self.scope.types.get(enum_name) else {
					self.errors.push(SemaError::UndefinedEnumInPattern {
						name: enum_str.to_string(),
						span: pattern.span,
					});
					return;
				};
				self.enum_patterns[pattern_id] = Some(enum_id);

				if let TypeKind::Enum(expected_id) = self.registry.types.kind(expected_ty)
					&& expected_id != enum_id.0
				{
					self.errors.push(SemaError::EnumPatternTypeMismatch {
						name: enum_str.to_string(),
						span: pattern.span,
					});
				} else if matches!(
					self.registry.types.kind(expected_ty),
					TypeKind::Option(_) | TypeKind::Result { .. }
				) {
					self.errors.push(SemaError::EnumPatternTypeMismatch {
						name: enum_str.to_string(),
						span: pattern.span,
					});
				}

				let variants = self.registry.enum_def(enum_id).info.variants.clone();
				let Some(var_info) = variants.get(variant) else {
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
						self.check_tuple_pattern(pattern.span, enum_str, var_str, item_tys, sub_pats);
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

	fn check_builtin_enum_pattern(
		&mut self,
		span: Span,
		expected_ty: TypeId,
		enum_str: &str,
		var_str: &str,
		payload: &EnumPatternPayload,
	) {
		let (ok_ty, err_ty) = match (enum_str, self.registry.types.kind(expected_ty)) {
			("Option", TypeKind::Option(inner)) => (inner, TypeId::UNKNOWN),
			("Result", TypeKind::Result { ok, err }) => (ok, err),
			(_, TypeKind::Unknown) => (TypeId::UNKNOWN, TypeId::UNKNOWN),
			_ => {
				self.errors.push(SemaError::EnumPatternTypeMismatch {
					name: enum_str.to_string(),
					span,
				});
				(TypeId::UNKNOWN, TypeId::UNKNOWN)
			}
		};

		match (enum_str, var_str, payload) {
			("Option", "Some", EnumPatternPayload::Tuple(sub_pats)) => {
				self.check_tuple_pattern(span, "Option", "Some", &[ok_ty], sub_pats);
			}
			("Option", "None", EnumPatternPayload::Unit) => {}
			("Result", "Ok", EnumPatternPayload::Tuple(sub_pats)) => {
				self.check_tuple_pattern(span, "Result", "Ok", &[ok_ty], sub_pats);
			}
			("Result", "Err", EnumPatternPayload::Tuple(sub_pats)) => {
				self.check_tuple_pattern(span, "Result", "Err", &[err_ty], sub_pats);
			}
			("Option", "Some" | "None", _) | ("Result", "Ok" | "Err", _) => {
				self.errors.push(SemaError::EnumPatternKindMismatch {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					span,
				});
			}
			_ => {
				self.errors.push(SemaError::UndefinedEnumVariant {
					enum_name: enum_str.to_string(),
					variant: var_str.to_string(),
					span,
				});
			}
		}
	}

	fn check_tuple_pattern(
		&mut self,
		span: Span,
		enum_str: &str,
		var_str: &str,
		item_tys: &[TypeId],
		sub_pats: &[PatternId],
	) {
		if sub_pats.len() != item_tys.len() {
			self.errors.push(SemaError::EnumTupleArityMismatch {
				enum_name: enum_str.to_string(),
				variant: var_str.to_string(),
				expected: item_tys.len(),
				found: sub_pats.len(),
				span,
			});
		}
		for (&sub_pat, &item_ty) in sub_pats.iter().zip(item_tys) {
			self.check_pattern(sub_pat, item_ty);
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
					PatternKind::Enum { enum_name, .. } => match self.sym_name(*enum_name) {
						"Option" => Some(self.registry.types.intern_option(TypeId::UNKNOWN)),
						"Result" => Some(
							self
								.registry
								.types
								.intern_result(TypeId::UNKNOWN, TypeId::UNKNOWN),
						),
						_ => match self.scope.types.get(enum_name) {
							Some(&DefId::Enum(enum_id)) => {
								Some(self.registry.types.intern_enum(enum_id.0, *enum_name))
							}
							_ => None,
						},
					},
					_ => None,
				})
				.unwrap_or(TypeId::UNKNOWN)
		} else {
			scrutinee_ty
		};

		match self.registry.types.kind(effective_ty) {
			TypeKind::Option(_) => {
				self.verify_enum_variants(match_span, "Option", &["Some", "None"], arms)
			}
			TypeKind::Result { .. } => {
				self.verify_enum_variants(match_span, "Result", &["Ok", "Err"], arms)
			}

			TypeKind::Enum(enum_raw) => {
				let enum_id = EnumId(enum_raw);
				let def = self.registry.enum_def(enum_id);
				let enum_str = self.sym_name(def.meta.name);
				let expected: Vec<&str> = def
					.info
					.variants
					.keys()
					.map(|&v| self.sym_name(v))
					.collect();
				self.verify_enum_variants(match_span, enum_str, &expected, arms)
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
			| TypeKind::Never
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
			TypeKind::Unknown => false,
		}
	}

	fn verify_enum_variants(
		&mut self,
		match_span: Span,
		enum_str: &str,
		expected_variants: &[&str],
		arms: &[MatchArm],
	) -> bool {
		let mut covered: FxHashSet<&str> = FxHashSet::default();
		for arm in arms {
			if let PatternKind::Enum {
				enum_name: pat_enum,
				variant,
				payload,
			} = &self.ast[arm.pattern].kind
				&& self.sym_name(*pat_enum) == enum_str
				&& self.is_payload_irrefutable(payload)
			{
				covered.insert(self.sym_name(*variant));
			}
		}

		let mut missing: Vec<String> = expected_variants
			.iter()
			.copied()
			.filter(|v| !covered.contains(v))
			.map(|v| format!("{enum_str}::{v}"))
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
