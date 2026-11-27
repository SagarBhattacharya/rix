use indexmap::IndexSet;
use qbe::{Block, Cmp, DataDef, DataItem, Function, Instr, Linkage, Module, Type, Value};
use rix_abi::{InternalFn, RuntimeSymbol, Tagged};

use crate::backend::rix_ir::{
	BlockId, IrBinOp, IrUnaryOp, RixBasicBlock, RixInstr, RixModule, RixPhi, RixProcedure, RixTerm,
	SlotId, StructLayout, ValueId,
};

#[must_use]
pub fn emit_qbe(module: &RixModule) -> String {
	let mut qbe_mod = Module::new();

	emit_struct_tables(&mut qbe_mod, &module.structs);

	for (idx, lit) in module.string_literals.iter().enumerate() {
		qbe_mod.add_data(emit_string_data(idx, lit));
	}

	for proc in &module.functions {
		qbe_mod.add_function(
			QbeFnEmitter::emit_procedure(proc, &module.string_literals)
		);
	}
	qbe_mod.to_string()
}

fn emit_struct_tables(qbe_mod: &mut Module, structs: &[StructLayout]) {
	if structs.is_empty() {
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			"rix_struct_table",
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			"rix_struct_count",
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		return;
	}

	let mut desc_items = Vec::with_capacity(structs.len() * 2);

	for (type_id, layout) in structs.iter().enumerate() {
		let mut field_desc_items = Vec::with_capacity(layout.fields.len() * 2);

		for (field_idx, field_name) in layout.fields.iter().enumerate() {
			let sym = format!("sfield.{type_id}.{field_idx}");
			qbe_mod.add_data(emit_bytes_data(&sym, field_name.as_bytes()));

			field_desc_items.push((Type::Long, DataItem::Symbol(sym, None)));
			field_desc_items.push((Type::Long, DataItem::Const(field_name.len() as u64)));
		}

		let fields_sym = format!("sfields.{type_id}");
		let fields_data = if field_desc_items.is_empty() {
			vec![(Type::Long, DataItem::Const(0))]
		} else {
			field_desc_items
		};
		qbe_mod.add_data(DataDef::new(
			Linkage::private(),
			&fields_sym,
			Some(8),
			fields_data,
		));

		desc_items.push((Type::Long, DataItem::Const(layout.fields.len() as u64)));
		desc_items.push((Type::Long, DataItem::Symbol(fields_sym, None)));
	}

	qbe_mod.add_data(DataDef::new(
		Linkage::private(),
		"rix_struct_descs",
		Some(8),
		desc_items,
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		"rix_struct_table",
		Some(8),
		vec![(Type::Long, DataItem::Symbol("rix_struct_descs".into(), None))],
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		"rix_struct_count",
		Some(8),
		vec![(Type::Long, DataItem::Const(structs.len() as u64))],
	));
}

fn emit_bytes_data(symbol: &str, bytes: &[u8]) -> DataDef {
	let mut items: Vec<(Type, DataItem)> = bytes
		.iter()
		.map(|&b| (Type::Byte, DataItem::Const(u64::from(b))))
		.collect();
	items.push((Type::Byte, DataItem::Const(0)));
	DataDef::new(Linkage::private(), symbol, None, items)
}

fn emit_string_data(idx: usize, lit: &str) -> DataDef {
	emit_bytes_data(&str_symbol(idx), lit.as_bytes())
}

struct QbeFnEmitter<'a> {
	temp_idx: u32,
	strings: &'a IndexSet<String>,
}

impl<'a> QbeFnEmitter<'a> {
	fn emit_procedure(
		proc: &RixProcedure,
		strings: &'a IndexSet<String>,
	) -> Function {
		let params = proc
			.params
			.iter()
			.map(|&v| (Type::Long, val_reg(v)))
			.collect();

		let mut qfn = Function::new(
			Linkage::public(),
			user_symbol(&proc.name),
			params,
			Some(Type::Long),
		);

		let mut emitter = Self { temp_idx: 0, strings };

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
		// QBE forbids duplicate predecessor labels in a single phi instruction.
		let mut unique: Vec<(BlockId, ValueId)> = Vec::with_capacity(phi.incoming.len());
		for &(bb, val) in &phi.incoming {
			if !unique.iter().any(|(existing_bb, _)| *existing_bb == bb) {
				unique.push((bb, val));
			}
		}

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
					(Type::Long, Value::Global(str_symbol(*str_idx))),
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
					Instr::Call(user_symbol(callee), call_args, None),
				);
			}
			RixInstr::RuntimeCall { dst, func, args } => {
				self.emit_runtime_call(qbb, *dst, *func, args);
			}
			RixInstr::StructNew { dst, type_id, field_count } => {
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
			RixInstr::FieldGet { dst, obj, field_str_idx } => {
				let byte_len = self.strings[*field_str_idx].len() as u64;
				let args = vec![
					(Type::Long, val_reg(*obj)),
					(Type::Long, Value::Global(str_symbol(*field_str_idx))),
					(Type::Long, Value::Const(byte_len)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::FieldGet.symbol().to_string(), args, None),
				);
			}
			RixInstr::FieldSet { dst, obj, field_str_idx, val } => {
				let byte_len = self.strings[*field_str_idx].len() as u64;
				let args = vec![
					(Type::Long, val_reg(*obj)),
					(Type::Long, Value::Global(str_symbol(*field_str_idx))),
					(Type::Long, Value::Const(byte_len)),
					(Type::Long, val_reg(*val)),
				];
				qbb.assign_instr(
					val_reg(*dst),
					Type::Long,
					Instr::Call(InternalFn::FieldSet.symbol().to_string(), args, None),
				);
			}
			RixInstr::EnumNew { dst, enum_id, variant_idx, slot_count } => {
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
			RixInstr::EnumSlotSet { dst, val, slot_idx, item } => {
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
				qbb.assign_instr(shifted.clone(), Type::Long, Instr::Shl(raw, Value::Const(shift)));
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
				qbb.assign_instr(shifted.clone(), Type::Long, Instr::Shl(bit, Value::Const(bool_shift)));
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
fn user_symbol(name: &str) -> String {
	format!("rix_{name}")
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
fn str_symbol(idx: usize) -> String {
	format!("str.{idx}")
}