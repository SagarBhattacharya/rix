use std::collections::HashSet;

use rix_abi::Tagged;

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::lower::{LowerError, VariantShape};
use crate::backend::rix_ir::{BlockId, IrBinOp, RixInstr, RixPhi, RixTerm, ValueId};
use crate::frontend::ast::{EnumInitPayload, EnumPatternPayload, ExprId, MatchArm, PatternId, PatternKind, Span};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_enum_init(
		&mut self,
		enum_name: &str,
		variant: &str,
		payload: &EnumInitPayload,
		span: Span,
	) -> Result<ValueId, LowerError> {
		let Some(enum_info) = self.collections.enum_defs.get(enum_name) else {
			return Err(LowerError {
				message: format!("undefined enum `{enum_name}`"),
				span,
			});
		};

		let enum_id = enum_info.enum_id;
		let Some(var_info) = enum_info.variants.get(variant).cloned() else {
			return Err(LowerError {
				message: format!("enum `{enum_name}` has no variant `{variant}`"),
				span,
			});
		};

		let mut slot_values: Vec<ValueId> = Vec::new();
		match (&var_info.shape, payload) {
			(VariantShape::Unit, EnumInitPayload::Unit) => {}
			(VariantShape::Tuple(expected), EnumInitPayload::Tuple(exprs)) => {
				if exprs.len() != *expected {
					return Err(LowerError {
						message: format!(
							"variant `{enum_name}::{variant}` expects {expected} item(s), found {}",
							exprs.len()
						),
						span,
					});
				}
				for &e in exprs {
					slot_values.push(self.lower_expr(e)?);
				}
			}
			(VariantShape::Struct(field_names), EnumInitPayload::Struct(inits)) => {
				let mut provided = HashSet::with_capacity(inits.len());
				let mut evaluated = std::collections::HashMap::with_capacity(inits.len());
				for init in inits {
					if !field_names.contains(&init.name) {
						return Err(LowerError {
							message: format!(
								"variant `{enum_name}::{variant}` has no field `{}`",
								init.name
							),
							span: init.span,
						});
					}
					if !provided.insert(init.name.clone()) {
						return Err(LowerError {
							message: format!("duplicate field `{}` in initializer", init.name),
							span: init.span,
						});
					}
					evaluated.insert(init.name.clone(), self.lower_expr(init.value)?);
				}
				if provided.len() != field_names.len() {
					return Err(LowerError {
						message: format!("missing fields in `{enum_name}::{variant}` initializer"),
						span,
					});
				}
				for fname in field_names {
					slot_values.push(evaluated[fname]);
				}
			}
			_ => {
				return Err(LowerError {
					message: format!("mismatched payload kind for `{enum_name}::{variant}`"),
					span,
				});
			}
		}

		let slot_count = u16::try_from(slot_values.len())
			.expect("too many enum payload slots");

		let dst = self.ids.next_value();
		self.emit(RixInstr::EnumNew {
			dst,
			enum_id,
			variant_idx: var_info.variant_idx,
			slot_count,
		});

		for (idx, item) in slot_values.into_iter().enumerate() {
			let unused = self.ids.next_value();
			self.emit(RixInstr::EnumSlotSet {
				dst: unused,
				val: dst,
				slot_idx: idx as u16,
				item,
			});
		}

		Ok(dst)
	}

	pub(super) fn lower_match(
		&mut self,
		scrutinee: ExprId,
		arms: &[MatchArm],
		span: Span,
	) -> Result<ValueId, LowerError> {
		if arms.is_empty() {
			return Err(LowerError {
				message: "`match` must have at least one arm".into(),
				span,
			});
		}

		let target = self.lower_expr(scrutinee)?;
		let mut join_bb = self.new_block("match.join");
		let mut incoming = Vec::with_capacity(arms.len());

		for arm in arms {
			let arm_bb = self.new_block("match.arm");
			let next_bb = self.new_block("match.next");
			let (arm_id, next_id) = (arm_bb.id(), next_bb.id());

			self.scopes.push_scope();
			self.lower_pattern(target, arm.pattern, next_id)?;
			self.seal_block(RixTerm::Jump(arm_id));

			self.switch_to(arm_bb);
			let arm_val = self.lower_expr(arm.body)?;
			self.scopes.pop_scope();

			if !self.is_terminated() {
				incoming.push((self.current_id(), arm_val));
				self.seal_block(RixTerm::Jump(join_bb.id()));
			}

			self.switch_to(next_bb);
		}

		// Fallthrough if no arm matched at runtime.
		let fallback = self.emit_const(Tagged::UNIT);
		self.seal_block(RixTerm::Return(fallback));

		if incoming.is_empty() {
			return Ok(ValueId::DUMMY);
		}

		let dst = self.ids.next_value();
		join_bb.push_phi(RixPhi { dst, incoming });
		self.switch_to(join_bb);
		Ok(dst)
	}

	/// Emits pattern checks against `val`. On mismatch, jumps to `on_fail`;
	/// on match, falls through into a fresh continuation block with pattern bindings active.
	fn lower_pattern(
		&mut self,
		val: ValueId,
		pattern_id: PatternId,
		on_fail: BlockId,
	) -> Result<(), LowerError> {
		let pattern = &self.ast[pattern_id];
		match &pattern.kind {
			PatternKind::Wildcard => Ok(()),

			PatternKind::Ident(name) => {
				if self.scopes.is_declared_in_current(name) {
					return Err(LowerError {
						message: format!("duplicate binding `{name}` in pattern"),
						span: pattern.span,
					});
				}
				self.scopes.bind_immutable(name.clone(), val);
				Ok(())
			}

			PatternKind::Int(n) => {
				let lit = self.emit_const(Tagged::tag_int(*n));
				self.emit_eq_branch(val, lit, on_fail);
				Ok(())
			}

			PatternKind::Bool(b) => {
				let lit = self.emit_const(Tagged::tag_bool(*b));
				self.emit_eq_branch(val, lit, on_fail);
				Ok(())
			}

			PatternKind::Struct { name, fields } => {
				let Some(info) = self.collections.struct_defs.get(name) else {
					return Err(LowerError {
						message: format!("undefined struct `{name}` in pattern"),
						span: pattern.span,
					});
				};
				let valid_fields = info.fields.clone();

				for fp in fields {
					if !valid_fields.contains(&fp.name) {
						return Err(LowerError {
							message: format!("struct `{name}` has no field `{}`", fp.name),
							span: fp.span,
						});
					}
					let field_str_idx = self.intern_string(fp.name.clone());
					let field_val = self.ids.next_value();
					self.emit(RixInstr::FieldGet {
						dst: field_val,
						obj: val,
						field_str_idx,
					});

					match fp.pattern {
						Some(sub_pat) => self.lower_pattern(field_val, sub_pat, on_fail)?,
						None => {
							if self.scopes.is_declared_in_current(&fp.name) {
								return Err(LowerError {
									message: format!("duplicate binding `{}` in pattern", fp.name),
									span: fp.span,
								});
							}
							self.scopes.bind_immutable(fp.name.clone(), field_val);
						}
					}
				}
				Ok(())
			}

			PatternKind::Enum {
				enum_name,
				variant,
				payload,
			} => {
				let Some(enum_info) = self.collections.enum_defs.get(enum_name) else {
					return Err(LowerError {
						message: format!("undefined enum `{enum_name}` in pattern"),
						span: pattern.span,
					});
				};

				let enum_id = enum_info.enum_id;
				let Some(var_info) = enum_info.variants.get(variant).cloned() else {
					return Err(LowerError {
						message: format!("enum `{enum_name}` has no variant `{variant}`"),
						span: pattern.span,
					});
				};

				let actual_tag = self.ids.next_value();
				self.emit(RixInstr::EnumTag {
					dst: actual_tag,
					val,
					enum_id,
				});
				let expected_tag = self.emit_const(Tagged::tag_int(i64::from(var_info.variant_idx)));
				self.emit_eq_branch(actual_tag, expected_tag, on_fail);

				match (&var_info.shape, payload) {
					(VariantShape::Unit, EnumPatternPayload::Unit) => Ok(()),

					(VariantShape::Tuple(expected), EnumPatternPayload::Tuple(sub_pats)) => {
						if sub_pats.len() != *expected {
							return Err(LowerError {
								message: format!(
									"variant `{enum_name}::{variant}` expects {expected} item(s), found {}",
									sub_pats.len()
								),
								span: pattern.span,
							});
						}
						for (idx, &sub_pat) in sub_pats.iter().enumerate() {
							let item_val = self.ids.next_value();
							self.emit(RixInstr::EnumSlotGet {
								dst: item_val,
								val,
								slot_idx: idx as u16,
							});
							self.lower_pattern(item_val, sub_pat, on_fail)?;
						}
						Ok(())
					}

					(VariantShape::Struct(field_names), EnumPatternPayload::Struct(fps)) => {
						for fp in fps {
							let Some(slot_idx) = field_names.iter().position(|f| f == &fp.name) else {
								return Err(LowerError {
									message: format!(
										"variant `{enum_name}::{variant}` has no field `{}`",
										fp.name
									),
									span: fp.span,
								});
							};
							let field_val = self.ids.next_value();
							self.emit(RixInstr::EnumSlotGet {
								dst: field_val,
								val,
								slot_idx: slot_idx as u16,
							});
							match fp.pattern {
								Some(sub_pat) => self.lower_pattern(field_val, sub_pat, on_fail)?,
								None => {
									if self.scopes.is_declared_in_current(&fp.name) {
										return Err(LowerError {
											message: format!("duplicate binding `{}` in pattern", fp.name),
											span: fp.span,
										});
									}
									self.scopes.bind_immutable(fp.name.clone(), field_val);
								}
							}
						}
						Ok(())
					}

					_ => Err(LowerError {
						message: format!("mismatched pattern kind for `{enum_name}::{variant}`"),
						span: pattern.span,
					}),
				}
			}

			PatternKind::Float(_) | PatternKind::Str(_) | PatternKind::Error => Err(LowerError {
				message: "unsupported pattern in Slice 4".into(),
				span: pattern.span,
			}),
		}
	}

	fn emit_eq_branch(&mut self, lhs: ValueId, rhs: ValueId, on_fail: BlockId) {
		let eq = self.ids.next_value();
		self.emit(RixInstr::Binary {
			dst: eq,
			op: IrBinOp::Eq,
			lhs,
			rhs,
		});
		let pass_bb = self.new_block("pat.ok");
		let pass_id = pass_bb.id();
		self.seal_block(RixTerm::Branch {
			cond: eq,
			then_bb: pass_id,
			else_bb: on_fail,
		});
		self.switch_to(pass_bb);
	}
}