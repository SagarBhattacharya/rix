use std::fmt::{self, Display, Formatter};

use rix_abi::Tagged;

use super::{
	BlockId, IrBinOp, IrUnaryOp, RixBasicBlock, RixInstr, RixModule, RixPhi, RixProcedure, RixTerm,
	SlotId, ValueId,
};

impl Display for ValueId {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "%{}", self.0)
	}
}

impl Display for BlockId {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "@{}", self.0)
	}
}

impl Display for SlotId {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "%{}", self.0)
	}
}

impl Display for IrUnaryOp {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		match self {
			Self::Neg => f.write_str("neg"),
			Self::Not => f.write_str("not"),
		}
	}
}

impl Display for IrBinOp {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		let op = match self {
			Self::Add => "add",
			Self::Sub => "sub",
			Self::Mul => "mul",
			Self::Div => "div",
			Self::Mod => "mod",
			Self::Eq => "eq",
			Self::Neq => "neq",
			Self::Lt => "lt",
			Self::Lte => "lte",
			Self::Gt => "gt",
			Self::Gte => "gte",
		};
		f.write_str(op)
	}
}

impl Display for RixPhi {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "{} = phi ", self.dst)?;
		for (i, (bb, val)) in self.incoming.iter().enumerate() {
			if i > 0 {
				f.write_str(", ")?;
			}
			write!(f, "[{bb}: {val}]")?;
		}
		Ok(())
	}
}

impl Display for RixInstr {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		match self {
			Self::Const { dst, lit } => write!(f, "{dst} = const {}", fmt_tagged(*lit)),
			Self::StrConst { dst, str_idx } => write!(f, "{dst} = str @str.{str_idx}"),
			Self::SlotLoad { dst, slot } => write!(f, "{dst} = load {slot}"),
			Self::SlotStore { slot, val } => write!(f, "store {slot}, {val}"),
			Self::Unary { dst, op, operand } => write!(f, "{dst} = {op} {operand}"),
			Self::Binary { dst, op, lhs, rhs } => write!(f, "{dst} = {op} {lhs}, {rhs}"),
			Self::Call { dst, callee, args } => {
				write!(f, "{dst} = call @{callee}(")?;
				fmt_args(f, args)?;
				f.write_str(")")
			}
			Self::RuntimeCall { dst, func, args } => {
				write!(f, "{dst} = rt_call ${}(", func.symbol())?;
				fmt_args(f, args)?;
				f.write_str(")")
			}
			Self::StructNew {
				dst,
				type_id,
				field_count,
			} => write!(f, "{dst} = struct_new #{type_id} ({field_count} fields)"),
			Self::FieldGet {
				dst,
				obj,
				field_str_idx,
			} => write!(f, "{dst} = field_get {obj}, @str.{field_str_idx}"),
			Self::FieldSet {
				dst,
				obj,
				field_str_idx,
				val,
			} => write!(f, "{dst} = field_set {obj}, @str.{field_str_idx}, {val}"),
			Self::EnumNew {
				dst,
				enum_id,
				variant_idx,
				slot_count,
			} => write!(
				f,
				"{dst} = enum_new #{enum_id}::{variant_idx} ({slot_count} slots)"
			),
			Self::EnumSlotSet {
				dst,
				val,
				slot_idx,
				item,
			} => write!(f, "{dst} = enum_slot_set {val}[{slot_idx}], {item}"),
			Self::EnumSlotGet { dst, val, slot_idx } => {
				write!(f, "{dst} = enum_slot_get {val}[{slot_idx}]")
			}
			Self::EnumTag { dst, val, enum_id } => write!(f, "{dst} = enum_tag {val} as #{enum_id}"),
			Self::CallIndirect { dst, fn_ptr, args } => {
				write!(f, "{dst} = call_indirect {fn_ptr}(")?;
				fmt_args(f, args)?;
				f.write_str(")")
			}
			Self::DuckLookup {
				dst,
				receiver,
				method_str_idx,
			} => write!(f, "{dst} = duck_lookup {receiver}, @str.{method_str_idx}"),
		}
	}
}

impl Display for RixTerm {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		match self {
			Self::Jump(target) => write!(f, "jmp {target}"),
			Self::Branch {
				cond,
				then_bb,
				else_bb,
			} => write!(f, "br {cond}, {then_bb}, {else_bb}"),
			Self::Return(val) => write!(f, "ret {val}"),
		}
	}
}

impl Display for RixBasicBlock {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		writeln!(f, "  {} ({}):", self.id, self.label)?;
		for phi in &self.phis {
			writeln!(f, "    {phi}")?;
		}
		for inst in &self.insts {
			writeln!(f, "    {inst}")?;
		}
		writeln!(f, "    {}", self.term)
	}
}

impl Display for RixProcedure {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		write!(f, "fn @{}(", self.name)?;
		fmt_args(f, &self.params)?;
		writeln!(f, ") [slots: {}] {{", self.slot_count)?;
		for bb in &self.blocks {
			write!(f, "{bb}")?;
		}
		writeln!(f, "}}")
	}
}

impl Display for RixModule {
	fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
		for (idx, st) in self.structs.iter().enumerate() {
			writeln!(
				f,
				"struct #{idx} @{} {{ {} }}",
				st.name,
				st.fields.join(", ")
			)?;
		}

		if !self.structs.is_empty() {
			writeln!(f)?;
		}

		for it in &self.itables {
			writeln!(
				f,
				"itable @{} for @{} (kind={}, type=#{}, iface=#{}) [ {} ]",
				it.interface_name,
				it.target_type,
				it.heap_kind,
				it.concrete_type_id,
				it.interface_id,
				it.methods.join(", ")
			)?;
		}

		if !self.itables.is_empty() {
			writeln!(f)?;
		}

		if !self.string_literals.is_empty() {
			writeln!(f, "; string literals")?;
			for (idx, lit) in self.string_literals.iter().enumerate() {
				writeln!(f, "@str.{idx} = {lit:?}")?;
			}
			writeln!(f)?;
		}

		for (i, func) in self.functions.iter().enumerate() {
			if i > 0 {
				writeln!(f)?;
			}
			write!(f, "{func}")?;
		}
		Ok(())
	}
}

fn fmt_args(f: &mut Formatter<'_>, args: &[ValueId]) -> fmt::Result {
	for (i, arg) in args.iter().enumerate() {
		if i > 0 {
			f.write_str(", ")?;
		}
		write!(f, "{arg}")?;
	}
	Ok(())
}

fn fmt_tagged(val: Tagged) -> String {
	if val.is_int() {
		format!("int({})", val.untag_int())
	} else if let Some(b) = val.untag_bool() {
		b.to_string()
	} else if val.is_unit() {
		"unit".to_string()
	} else {
		format!("raw(0x{:x})", val.0)
	}
}
