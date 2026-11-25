use qbe::{Block, Cmp, Function, Instr, Linkage, Module, Type, Value};

use crate::backend::ir::{
	tag, BasicBlock, BlockId, Inst, IrBinOp, IrFunction,
	IrModule, IrUnaryOp, Phi, SlotId,
	Terminator, ValueId,
};

/// Emits a complete QBE `.ssa` textual module from a lowered [`IrModule`].
pub fn emit_qbe(module: &IrModule) -> String {
	let mut qbe_mod = Module::new();
	for func in &module.functions {
		qbe_mod.add_function(lower_function(func));
	}
	qbe_mod.to_string()
}

fn lower_function(func: &IrFunction) -> Function {
	let params = func
		.params
		.iter()
		.map(|&v| (Type::Long, val_reg(v)))
		.collect();

	let mut qfn = Function::new(Linkage::public(), &func.name, params, Some(Type::Long));
	let mut temp_idx = 0u32;

	for (i, bb) in func.blocks.iter().enumerate() {
		let qbb = qfn.add_block(block_label(bb.id));
		if i == 0 {
			for slot in 0..func.slot_count {
				qbb.assign_instr(slot_reg(SlotId(slot)), Type::Long, Instr::Alloc8(8));
			}
		}
		lower_block(qbb, bb, &mut temp_idx);
	}

	qfn
}

fn lower_block(qbb: &mut Block, bb: &BasicBlock, temp_idx: &mut u32) {
	for phi in &bb.phis {
		emit_phi(qbb, phi);
	}
	for inst in &bb.insts {
		emit_inst(qbb, inst, temp_idx);
	}
	emit_terminator(qbb, &bb.term, temp_idx);
}

fn emit_phi(qbb: &mut Block, phi: &Phi) {
	match phi.incoming.as_slice() {
		[] => {}
		[(_, val)] => {
			qbb.assign_instr(val_reg(phi.dst), Type::Long, Instr::Copy(val_reg(*val)));
		}
		[(b1, v1), (b2, v2)] => {
			qbb.assign_instr(
				val_reg(phi.dst),
				Type::Long,
				Instr::Phi(vec![
					(block_label(*b1), val_reg(*v1)), 
					(block_label(*b2), val_reg(*v2))
				]),
			);
		}
		_ => unreachable!("Slice 1 control-flow merges have at most 2 incoming edges"),
	}
}

fn emit_inst(qbb: &mut Block, inst: &Inst, temp_idx: &mut u32) {
	match inst {
		Inst::ConstTagged { dst, bits } => {
			qbb.assign_instr(
				val_reg(*dst),
				Type::Long,
				Instr::Copy(Value::Const(*bits as u64)),
			);
		}
		Inst::SlotLoad { dst, slot } => {
			qbb.assign_instr(
				val_reg(*dst),
				Type::Long,
				Instr::Load(Type::Long, slot_reg(*slot)),
			);
		}
		Inst::SlotStore { slot, val } => {
			qbb.add_instr(Instr::Store(Type::Long, slot_reg(*slot), val_reg(*val)));
		}
		Inst::Unary { dst, op, operand } => emit_unary(qbb, *dst, *op, *operand),
		Inst::Binary { dst, op, lhs, rhs } => emit_binary(qbb, *dst, *op, *lhs, *rhs, temp_idx),
		Inst::Call { dst, callee, args } => {
			let call_args = args.iter().map(|&v| (Type::Long, val_reg(v))).collect();
			qbb.assign_instr(
				val_reg(*dst),
				Type::Long,
				Instr::Call(callee.clone(), call_args, None),
			);
		}
	}
}

fn emit_unary(qbb: &mut Block, dst: ValueId, op: IrUnaryOp, operand: ValueId) {
	let instr = match op {
		// 2 - (2n + 1) = -2n + 1 = tag::int(-n)
		IrUnaryOp::Neg => Instr::Sub(Value::Const(2), val_reg(operand)),
		// Flip bit 2 (`0b100`): FALSE (0b010) <-> TRUE (0b110)
		IrUnaryOp::Not => Instr::Xor(val_reg(operand), Value::Const(0b100)),
	};
	qbb.assign_instr(val_reg(dst), Type::Long, instr);
}

fn emit_binary(
	qbb: &mut Block,
	dst: ValueId,
	op: IrBinOp,
	lhs: ValueId,
	rhs: ValueId,
	temp_idx: &mut u32,
) {
	let (l, r, out) = (val_reg(lhs), val_reg(rhs), val_reg(dst));

	match op {
		IrBinOp::Add => {
			let sum = scratch(temp_idx);
			qbb.assign_instr(sum.clone(), Type::Long, Instr::Add(l, r));
			qbb.assign_instr(out, Type::Long, Instr::Sub(sum, Value::Const(1)));
		}
		IrBinOp::Sub => {
			let diff = scratch(temp_idx);
			qbb.assign_instr(diff.clone(), Type::Long, Instr::Sub(l, r));
			qbb.assign_instr(out, Type::Long, Instr::Add(diff, Value::Const(1)));
		}
		IrBinOp::Mul | IrBinOp::Div | IrBinOp::Mod => {
			let ul = scratch(temp_idx);
			let ur = scratch(temp_idx);
			let raw = scratch(temp_idx);
			let shifted = scratch(temp_idx);

			qbb.assign_instr(ul.clone(), Type::Long, Instr::Sar(l, Value::Const(1)));
			qbb.assign_instr(ur.clone(), Type::Long, Instr::Sar(r, Value::Const(1)));

			let math = match op {
				IrBinOp::Mul => Instr::Mul(ul, ur),
				IrBinOp::Div => Instr::Div(ul, ur),
				IrBinOp::Mod => Instr::Rem(ul, ur),
				_ => unreachable!(),
			};
			qbb.assign_instr(raw.clone(), Type::Long, math);
			qbb.assign_instr(shifted.clone(), Type::Long, Instr::Shl(raw, Value::Const(1)));
			qbb.assign_instr(out, Type::Long, Instr::Or(shifted, Value::Const(1)));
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
			let bit = scratch(temp_idx);
			let shifted = scratch(temp_idx);
			qbb.assign_instr(bit.clone(), Type::Long, Instr::Cmp(Type::Long, cmp, l, r));
			qbb.assign_instr(shifted.clone(), Type::Long, Instr::Shl(bit, Value::Const(2)));
			qbb.assign_instr(
				out,
				Type::Long,
				Instr::Or(shifted, Value::Const(tag::FALSE as u64)),
			);
		}
	}
}

fn emit_terminator(qbb: &mut Block, term: &Terminator, temp_idx: &mut u32) {
	match term {
		Terminator::Jump(target) => qbb.add_instr(Instr::Jmp(block_label(*target))),
		Terminator::Branch {
			cond,
			then_bb,
			else_bb,
		} => {
			// tag::TRUE (0b110) >> 2 == 1; tag::FALSE (0b010) >> 2 == 0
			let flag = scratch(temp_idx);
			qbb.assign_instr(
				flag.clone(),
				Type::Long,
				Instr::Sar(val_reg(*cond), Value::Const(2)),
			);
			qbb.add_instr(Instr::Jnz(
				flag,
				block_label(*then_bb),
				block_label(*else_bb),
			));
		}
		Terminator::Return(val) => qbb.add_instr(Instr::Ret(Some(val_reg(*val)))),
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

#[inline]
fn scratch(temp_idx: &mut u32) -> Value {
	let id = *temp_idx;
	*temp_idx += 1;
	Value::Temporary(format!("t{id}"))
}