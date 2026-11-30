use rix_abi::{InternalFn, Tagged};
use rustc_hash::FxHashMap;

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{BlockId, IrBinOp, RixInstr, RixPhi, RixTerm, ValueId};
use crate::parser::frontend::ast::{
	EnumInitPayload, EnumPatternPayload, ExprId, MatchArm, PatternId, PatternKind, Symbol,
};
use crate::sema::defs::{EnumId, VariantShape};
use crate::sema::types::{OPTION_ENUM_ID, RESULT_ENUM_ID, TypeKind};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_enum_init(
		&mut self,
		expr_id: ExprId,
		enum_name: Symbol,
		variant: Symbol,
		payload: &EnumInitPayload,
	) -> ValueId {
		let (enum_id, variant_idx, slot_values) = if let Some((enum_id, variant_idx)) =
			builtin_enum_variant(
				self.interner.resolve(&enum_name),
				self.interner.resolve(&variant),
			) {
			let slots = match payload {
				EnumInitPayload::Unit => Vec::new(),
				EnumInitPayload::Tuple(exprs) => exprs.iter().map(|&e| self.lower_expr(e)).collect(),
				EnumInitPayload::Struct(_) => unreachable!("built-in enums have no struct variants"),
			};
			(enum_id, variant_idx, slots)
		} else {
			let TypeKind::Enum(enum_raw) = self.registry.types.kind(self.inner_expr_type(expr_id)) else {
				unreachable!("semantic analysis verified enum initializer type");
			};

			let enum_id = EnumId(enum_raw);
			let var_info = &self.registry.enum_def(enum_id).info.variants[&variant];
			let variant_idx = var_info.variant_idx;

			let slots: Vec<ValueId> = match (&var_info.shape, payload) {
				(VariantShape::Unit, EnumInitPayload::Unit) => Vec::new(),
				(VariantShape::Tuple(_), EnumInitPayload::Tuple(exprs)) => {
					exprs.iter().map(|&e| self.lower_expr(e)).collect()
				}
				(VariantShape::Struct { fields }, EnumInitPayload::Struct(inits)) => {
					let field_order: Vec<Symbol> = fields.keys().copied().collect();
					let mut evaluated = FxHashMap::with_capacity_and_hasher(inits.len(), Default::default());

					for init in inits {
						evaluated.insert(init.name, self.lower_expr(init.value));
					}
					field_order.iter().map(|fname| evaluated[fname]).collect()
				}
				_ => unreachable!("enum payload validated by sema"),
			};
			(enum_id.0, variant_idx, slots)
		};

		self.lower_enum_values(enum_id, variant_idx, slot_values)
	}

	pub(super) fn lower_enum_values(
		&mut self,
		enum_id: u16,
		variant_idx: u32,
		slot_values: Vec<ValueId>,
	) -> ValueId {
		let slot_count = u16::try_from(slot_values.len()).expect("too many enum payload slots");
		let dst = self.ids.next_value();
		self.emit(RixInstr::EnumNew {
			dst,
			enum_id,
			variant_idx,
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

		dst
	}

	pub(super) fn lower_match(
		&mut self,
		match_id: ExprId,
		scrutinee: ExprId,
		arms: &[MatchArm],
	) -> ValueId {
		let target = self.lower_expr(scrutinee);
		let mut join_bb = self.new_block("match.join");
		let mut incoming = Vec::with_capacity(arms.len());

		for arm in arms {
			let arm_bb = self.new_block("match.arm");
			let next_bb = self.new_block("match.next");
			let (arm_id, next_id) = (arm_bb.id(), next_bb.id());

			self.scopes.push_scope();
			self.lower_pattern(target, arm.pattern, next_id);
			self.seal_block(RixTerm::Jump(arm_id));

			self.switch_to(arm_bb);
			let arm_val = self.lower_expr(arm.body);
			self.scopes.pop_scope();

			if !self.is_terminated() {
				incoming.push((self.current_id(), arm_val));
				self.seal_block(RixTerm::Jump(join_bb.id()));
			}

			self.switch_to(next_bb);
		}

		// Fallthrough block if no arm matched at runtime.
		if !self.resolved.is_match_exhaustive(match_id) {
			let trap_dst = self.ids.next_value();
			self.emit(RixInstr::RuntimeCall {
				dst: trap_dst,
				func: InternalFn::Trap.into(),
				args: Vec::new(),
			});
		}
		let fallback = self.emit_const(Tagged::UNIT);
		self.seal_block(RixTerm::Return(fallback));

		if incoming.is_empty() {
			return ValueId::DUMMY;
		}

		let dst = self.ids.next_value();
		join_bb.push_phi(RixPhi { dst, incoming });
		self.switch_to(join_bb);
		dst
	}

	/// Emits pattern checks against `val`. On mismatch, jumps to `on_fail`;
	/// on match, falls through into a fresh continuation block with pattern bindings active.
	fn lower_pattern(&mut self, val: ValueId, pattern_id: PatternId, on_fail: BlockId) {
		let pattern = &self.ast[pattern_id];
		match &pattern.kind {
			PatternKind::Wildcard => {}

			PatternKind::Ident(name) => {
				self.scopes.bind_immutable(*name, val);
			}

			PatternKind::Int(n) => {
				let lit = self.emit_const(Tagged::tag_int(*n));
				self.emit_eq_branch(val, lit, on_fail);
			}

			PatternKind::Bool(b) => {
				let lit = self.emit_const(Tagged::tag_bool(*b));
				self.emit_eq_branch(val, lit, on_fail);
			}

			PatternKind::Struct { fields, .. } => {
				for fp in fields {
					let field_str_idx = self.intern_symbol(fp.name);
					let field_val = self.ids.next_value();
					self.emit(RixInstr::FieldGet {
						dst: field_val,
						obj: val,
						field_str_idx,
					});

					match fp.pattern {
						Some(sub_pat) => self.lower_pattern(field_val, sub_pat, on_fail),
						None => self.scopes.bind_immutable(fp.name, field_val),
					}
				}
			}

			PatternKind::Enum {
				enum_name,
				variant,
				payload,
			} => {
				if let Some((enum_id, variant_idx)) = builtin_enum_variant(
					self.interner.resolve(enum_name),
					self.interner.resolve(variant),
				) {
					self.emit_enum_tag_branch(val, enum_id, variant_idx, on_fail);
					match payload {
						EnumPatternPayload::Unit => {}
						EnumPatternPayload::Tuple(sub_pats) => {
							self.lower_tuple_subpatterns(val, sub_pats, on_fail);
						}
						EnumPatternPayload::Struct(_) => {
							unreachable!("built-in enums have no struct variants");
						}
					}
					return;
				}

				let enum_id = self.resolved.enum_patterns[pattern_id]
					.expect("semantic analysis recorded EnumId on enum pattern");
				let var_info = &self.registry.enum_def(enum_id).info.variants[variant];
				let variant_idx = var_info.variant_idx;

				self.emit_enum_tag_branch(val, enum_id.0, variant_idx, on_fail);

				match (&var_info.shape, payload) {
					(VariantShape::Unit, EnumPatternPayload::Unit) => {}

					(VariantShape::Tuple(_), EnumPatternPayload::Tuple(sub_pats)) => {
						self.lower_tuple_subpatterns(val, sub_pats, on_fail);
					}

					(VariantShape::Struct { fields }, EnumPatternPayload::Struct(fps)) => {
						let slots: Vec<usize> = fps
							.iter()
							.map(|fp| {
								fields
									.get_index_of(&fp.name)
									.expect("field validated by sema")
							})
							.collect();

						for (fp, slot_idx) in fps.iter().zip(slots) {
							let field_val = self.ids.next_value();
							self.emit(RixInstr::EnumSlotGet {
								dst: field_val,
								val,
								slot_idx: slot_idx as u16,
							});
							match fp.pattern {
								Some(sub_pat) => self.lower_pattern(field_val, sub_pat, on_fail),
								None => self.scopes.bind_immutable(fp.name, field_val),
							}
						}
					}

					_ => unreachable!("enum pattern validated by sema"),
				}
			}

			PatternKind::Float(_) | PatternKind::Str(_) | PatternKind::Error => {
				unreachable!("unsupported pattern rejected during semantic analysis")
			}
		}
	}

	fn emit_enum_tag_branch(
		&mut self,
		val: ValueId,
		enum_id: u16,
		variant_idx: u32,
		on_fail: BlockId,
	) {
		let actual_tag = self.ids.next_value();
		self.emit(RixInstr::EnumTag {
			dst: actual_tag,
			val,
			enum_id,
		});
		let expected_tag = self.emit_const(Tagged::tag_int(i64::from(variant_idx)));
		self.emit_eq_branch(actual_tag, expected_tag, on_fail);
	}

	fn lower_tuple_subpatterns(&mut self, val: ValueId, sub_pats: &[PatternId], on_fail: BlockId) {
		for (idx, &sub_pat) in sub_pats.iter().enumerate() {
			let item_val = self.ids.next_value();
			self.emit(RixInstr::EnumSlotGet {
				dst: item_val,
				val,
				slot_idx: idx as u16,
			});
			self.lower_pattern(item_val, sub_pat, on_fail);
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

fn builtin_enum_variant(enum_str: &str, var_str: &str) -> Option<(u16, u32)> {
	match (enum_str, var_str) {
		("Option", "Some") => Some((OPTION_ENUM_ID, 0)),
		("Option", "None") => Some((OPTION_ENUM_ID, 1)),
		("Result", "Ok") => Some((RESULT_ENUM_ID, 0)),
		("Result", "Err") => Some((RESULT_ENUM_ID, 1)),
		_ => None,
	}
}
