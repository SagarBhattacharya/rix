use qbe::{Block, Cmp, Function, Instr, Linkage, Type, Value};
use rix_abi::{InternalFn, Mangler, RuntimeSymbol, Tagged};

use crate::FxIndexSet;
use crate::backend::rix_ir::{
	BlockId, IrBinOp, IrUnaryOp, RixBasicBlock, RixInstr, RixPhi, RixProcedure, RixTerm, SlotId,
	ValueId,
};

pub(super) struct QbeFnEmitter<'a> {
	temp_idx: u32,
	strings: &'a FxIndexSet<String>,
}

impl<'a> QbeFnEmitter<'a> {
	pub(super) fn emit_procedure(proc: &RixProcedure, strings: &'a FxIndexSet<String>) -> Function {
		let params = proc
			.params
			.iter()
			.map(|&v| (Type::Long, val_reg(v)))
			.collect();

		let mut qfn = Function::new(
			Linkage::public(),
			Mangler::free_fn(&proc.name).to_string(),
			params,
			Some(Type::Long),
		);

		let mut emitter = Self {
			temp_idx: 0,
			strings,
		};

		for (i, bb) in proc.blocks.iter().enumerate() {
			let qbb = qfn.add_block(block_label(bb.id));
			if i == 0 {
				for slot in 0..proc.slot_count {
					qbb.assign_instr(slot_reg(SlotId(slot)), Type::Long, Instr::Alloc8(8));
				}
			}
			emitter.emit_block(qbb, bb);
		}

		qfn
	}

	fn emit_block(&mut self, qbb: &mut Block, bb: &RixBasicBlock) {
		for phi in &bb.phis {
			self.emit_phi(qbb, phi);
		}
		for inst in &bb.insts {
			self.emit_inst(qbb, inst);
		}
		self.emit_term(qbb, &bb.term);
	}

	fn emit_phi(&mut self, qbb: &mut Block, phi: &RixPhi) {
		let unique = unique_phi_incoming(&phi.incoming);

		match unique.as_slice() {
			[] => {}
			[(_, val)] => {
				qbb.assign_instr(val_reg(phi.dst), Type::Long, Instr::Copy(val_reg(*val)));
			}
			arms => {
				let qbe_arms = arms
					.iter()
					.map(|(bb, val)| (block_label(*bb), val_reg(*val)))
					.collect();
				qbb.assign_instr(val_reg(phi.dst), Type::Long, Instr::Phi(qbe_arms));
			}
		}
	}

	fn emit_inst(&mut self, qbb: &mut Block, inst: &RixInstr) {
		match inst {
			RixInstr::Const { dst, lit } => {
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Copy(Value::Const(lit.0 as u64)),
				);
			}
			RixInstr::StrConst { dst, str_idx } => {
				let byte_len = self.strings[*str_idx].len() as u64;
				let args = vec![
					(
						Type::Long,
						Value::Global(Mangler::string_lit(*str_idx).to_string()),
					),
					(Type::Long, Value::Const(byte_len)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::StrNew.symbol().to_string(), args, None),
				);
			}
			RixInstr::SlotLoad { dst, slot } => {
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Load(Type::Long, slot_reg(*slot)),
				);
			}
			RixInstr::SlotStore { slot, val } => {
				qbb.add_instr(Instr::Store(Type::Long, slot_reg(*slot), val_reg(*val)));
			}
			RixInstr::Unary { dst, op, operand } => self.emit_unary(qbb, *dst, *op, *operand),
			RixInstr::Binary { dst, op, lhs, rhs } => self.emit_binary(qbb, *dst, *op, *lhs, *rhs),
			RixInstr::Call { dst, callee, args } => {
				let call_args = args.iter().map(|&v| (Type::Long, val_reg(v))).collect();
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(Mangler::free_fn(callee).to_string(), call_args, None),
				);
			}
			RixInstr::CallIndirect { dst, fn_ptr, args } => {
				let call_args = args.iter().map(|&v| (Type::Long, val_reg(v))).collect();
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(val_reg(*fn_ptr).to_string(), call_args, None),
				);
			}
			RixInstr::DuckLookup {
				dst,
				receiver,
				method_str_idx,
			} => {
				let byte_len = self.strings[*method_str_idx].len() as u64;
				let args = vec![
					(Type::Long, val_reg(*receiver)),
					(
						Type::Long,
						Value::Global(Mangler::string_lit(*method_str_idx).to_string()),
					),
					(Type::Long, Value::Const(byte_len)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::DuckLookup.symbol().to_string(), args, None),
				);
			}
			RixInstr::RuntimeCall { dst, func, args } => {
				self.emit_runtime_call(qbb, *dst, *func, args);
			}
			RixInstr::StructNew {
				dst,
				type_id,
				field_count,
			} => {
				let args = vec![
					(Type::Long, Value::Const(u64::from(*type_id))),
					(Type::Long, Value::Const(u64::from(*field_count))),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::StructNew.symbol().to_string(), args, None),
				);
			}
			RixInstr::FieldGet {
				dst,
				obj,
				field_str_idx,
			} => {
				let byte_len = self.strings[*field_str_idx].len() as u64;
				let args = vec![
					(Type::Long, val_reg(*obj)),
					(
						Type::Long,
						Value::Global(Mangler::string_lit(*field_str_idx).to_string()),
					),
					(Type::Long, Value::Const(byte_len)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::FieldGet.symbol().to_string(), args, None),
				);
			}
			RixInstr::FieldSet {
				dst,
				obj,
				field_str_idx,
				val,
			} => {
				let byte_len = self.strings[*field_str_idx].len() as u64;
				let args = vec![
					(Type::Long, val_reg(*obj)),
					(
						Type::Long,
						Value::Global(Mangler::string_lit(*field_str_idx).to_string()),
					),
					(Type::Long, Value::Const(byte_len)),
					(Type::Long, val_reg(*val)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::FieldSet.symbol().to_string(), args, None),
				);
			}
			RixInstr::EnumNew {
				dst,
				enum_id,
				variant_idx,
				slot_count,
			} => {
				let args = vec![
					(Type::Long, Value::Const(u64::from(*enum_id))),
					(Type::Long, Value::Const(u64::from(*variant_idx))),
					(Type::Long, Value::Const(u64::from(*slot_count))),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::EnumNew.symbol().to_string(), args, None),
				);
			}
			RixInstr::EnumSlotSet {
				dst,
				val,
				slot_idx,
				item,
			} => {
				let args = vec![
					(Type::Long, val_reg(*val)),
					(Type::Long, Value::Const(u64::from(*slot_idx))),
					(Type::Long, val_reg(*item)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::EnumSlotSet.symbol().to_string(), args, None),
				);
			}
			RixInstr::EnumSlotGet { dst, val, slot_idx } => {
				let args = vec![
					(Type::Long, val_reg(*val)),
					(Type::Long, Value::Const(u64::from(*slot_idx))),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::EnumSlotGet.symbol().to_string(), args, None),
				);
			}
			RixInstr::EnumTag { dst, val, enum_id } => {
				let args = vec![
					(Type::Long, val_reg(*val)),
					(Type::Long, Value::Const(u64::from(*enum_id))),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::EnumTag.symbol().to_string(), args, None),
				);
			}
		}
	}

	fn emit_runtime_call(
		&mut self,
		qbb: &mut Block,
		dst: ValueId,
		func: RuntimeSymbol,
		args: &[ValueId],
	) {
		debug_assert_eq!(args.len(), func.arity());
		let call_args = args.iter().map(|&v| (Type::Long, val_reg(v))).collect();
		qbb.assign_instr(
			val_reg(dst),
			Type::Long,
			Instr::Call(func.symbol().to_string(), call_args, None),
		);
	}

	fn emit_unary(&mut self, qbb: &mut Block, dst: ValueId, op: IrUnaryOp, operand: ValueId) {
		let instr = match op {
			IrUnaryOp::Neg => {
				let two_tags = (Tagged::INT_TAG as u64) << 1;
				Instr::Sub(Value::Const(two_tags), val_reg(operand))
			}
			IrUnaryOp::Not => {
				let toggle_mask = (Tagged::TRUE.0 ^ Tagged::FALSE.0) as u64;
				Instr::Xor(val_reg(operand), Value::Const(toggle_mask))
			}
		};
		qbb.assign_instr(val_reg(dst), Type::Long, instr);
	}

	fn emit_binary(
		&mut self,
		qbb: &mut Block,
		dst: ValueId,
		op: IrBinOp,
		lhs: ValueId,
		rhs: ValueId,
	) {
		let (l, r, out) = (val_reg(lhs), val_reg(rhs), val_reg(dst));
		let int_tag = Tagged::INT_TAG as u64;
		let shift = Tagged::INT_SHIFT as u64;

		match op {
			IrBinOp::Add => {
				let sum = self.scratch();
				qbb.assign_instr(sum.clone(), Type::Long, Instr::Add(l, r));
				qbb.assign_instr(out, Type::Long, Instr::Sub(sum, Value::Const(int_tag)));
			}
			IrBinOp::Sub => {
				let diff = self.scratch();
				qbb.assign_instr(diff.clone(), Type::Long, Instr::Sub(l, r));
				qbb.assign_instr(out, Type::Long, Instr::Add(diff, Value::Const(int_tag)));
			}
			IrBinOp::Mul | IrBinOp::Div | IrBinOp::Mod => {
				let ul = self.scratch();
				let ur = self.scratch();
				let raw = self.scratch();
				let shifted = self.scratch();

				qbb.assign_instr(ul.clone(), Type::Long, Instr::Sar(l, Value::Const(shift)));
				qbb.assign_instr(ur.clone(), Type::Long, Instr::Sar(r, Value::Const(shift)));

				let math = match op {
					IrBinOp::Mul => Instr::Mul(ul, ur),
					IrBinOp::Div => Instr::Div(ul, ur),
					IrBinOp::Mod => Instr::Rem(ul, ur),
					_ => unreachable!(),
				};
				qbb.assign_instr(raw.clone(), Type::Long, math);
				qbb.assign_instr(
					shifted.clone(),
					Type::Long,
					Instr::Shl(raw, Value::Const(shift)),
				);
				qbb.assign_instr(out, Type::Long, Instr::Or(shifted, Value::Const(int_tag)));
			}
			IrBinOp::Eq | IrBinOp::Neq | IrBinOp::Lt | IrBinOp::Lte | IrBinOp::Gt | IrBinOp::Gte => {
				let cmp = match op {
					IrBinOp::Eq => Cmp::Eq,
					IrBinOp::Neq => Cmp::Ne,
					IrBinOp::Lt => Cmp::Slt,
					IrBinOp::Lte => Cmp::Sle,
					IrBinOp::Gt => Cmp::Sgt,
					IrBinOp::Gte => Cmp::Sge,
					_ => unreachable!(),
				};
				let bit = self.scratch();
				let shifted = self.scratch();
				let bool_shift = (Tagged::TRUE.0 ^ Tagged::FALSE.0).trailing_zeros() as u64;

				qbb.assign_instr(bit.clone(), Type::Long, Instr::Cmp(Type::Long, cmp, l, r));
				qbb.assign_instr(
					shifted.clone(),
					Type::Long,
					Instr::Shl(bit, Value::Const(bool_shift)),
				);
				qbb.assign_instr(
					out,
					Type::Long,
					Instr::Or(shifted, Value::Const(Tagged::FALSE.0 as u64)),
				);
			}
		}
	}

	fn emit_term(&mut self, qbb: &mut Block, term: &RixTerm) {
		match term {
			RixTerm::Jump(target) => qbb.add_instr(Instr::Jmp(block_label(*target))),
			RixTerm::Branch {
				cond,
				then_bb,
				else_bb,
			} => {
				let is_true = self.scratch();
				qbb.assign_instr(
					is_true.clone(),
					Type::Long,
					Instr::Cmp(
						Type::Long,
						Cmp::Eq,
						val_reg(*cond),
						Value::Const(Tagged::TRUE.0 as u64),
					),
				);
				qbb.add_instr(Instr::Jnz(
					is_true,
					block_label(*then_bb),
					block_label(*else_bb),
				));
			}
			RixTerm::Return(val) => qbb.add_instr(Instr::Ret(Some(val_reg(*val)))),
		}
	}

	#[inline]
	fn scratch(&mut self) -> Value {
		let id = self.temp_idx;
		self.temp_idx += 1;
		Value::Temporary(format!("t{id}"))
	}
}

#[inline]
fn val_reg(v: ValueId) -> Value {
	Value::Temporary(format!("v{}", v.0))
}

#[inline]
fn slot_reg(s: SlotId) -> Value {
	Value::Temporary(format!("s{}", s.0))
}

#[inline]
fn block_label(b: BlockId) -> String {
	format!("b{}", b.0)
}

fn unique_phi_incoming(incoming: &[(BlockId, ValueId)]) -> Vec<(BlockId, ValueId)> {
	let mut unique = Vec::with_capacity(incoming.len());
	let mut seen = FxIndexSet::default();

	for &(bb, val) in incoming {
		if seen.insert(bb) {
			unique.push((bb, val));
		}
	}

	unique
}

#[cfg(test)]
mod tests {
	use super::unique_phi_incoming;
	use crate::backend::rix_ir::{BlockId, ValueId};

	#[test]
	fn deduplicates_phi_predecessors_preserving_first_value_and_order() {
		assert_eq!(
			unique_phi_incoming(&[
				(BlockId(3), ValueId(30)),
				(BlockId(1), ValueId(10)),
				(BlockId(3), ValueId(31)),
				(BlockId(2), ValueId(20)),
			]),
			vec![
				(BlockId(3), ValueId(30)),
				(BlockId(1), ValueId(10)),
				(BlockId(2), ValueId(20)),
			]
		);
	}
}
