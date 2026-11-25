use std::fmt;
use crate::backend::ir::*;

impl fmt::Display for ValueId {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "%v{}", self.0)
	}
}

impl fmt::Display for BlockId {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "@b{}", self.0)
	}
}

impl fmt::Display for SlotId {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "$s{}", self.0)
	}
}

impl fmt::Display for IrModule {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		for (i, s) in self.string_literals.iter().enumerate() {
			writeln!(f, "str @str{i} = {s:?}")?;
		}
		for func in &self.functions {
			writeln!(f, "{func}")?;
		}
		Ok(())
	}
}

impl fmt::Display for IrFunction {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		let params: Vec<String> = self.params.iter().map(ToString::to_string).collect();
		writeln!(
			f,
			"fn {}({}) [slots: {}] {{",
			self.name,
			params.join(", "),
			self.slot_count
		)?;
		for bb in &self.blocks {
			writeln!(f, "{bb}")?;
		}
		write!(f, "}}")
	}
}

impl fmt::Display for BasicBlock {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		writeln!(f, "  {} ({}):", self.id, self.label)?;
		for phi in &self.phis {
			let arms: Vec<String> = phi
				.incoming
				.iter()
				.map(|(bb, val)| format!("{bb}: {val}"))
				.collect();
			writeln!(f, "    {} = phi [{}]", phi.dst, arms.join(", "))?;
		}
		for inst in &self.insts {
			writeln!(f, "    {inst}")?;
		}
		match &self.term {
			Terminator::Jump(target) => write!(f, "    jmp {target}"),
			Terminator::Branch {
				cond,
				then_bb,
				else_bb,
			} => write!(f, "    br {cond}, {then_bb}, {else_bb}"),
			Terminator::Return(val) => write!(f, "    ret {val}"),
		}
	}
}

impl fmt::Display for Inst {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Inst::ConstTagged { dst, bits } => write!(f, "{dst} = const {bits}"),
			Inst::SlotLoad { dst, slot } => write!(f, "{dst} = load {slot}"),
			Inst::SlotStore { slot, val } => write!(f, "store {slot}, {val}"),
			Inst::Unary { dst, op, operand } => write!(f, "{dst} = {op:?} {operand}"),
			Inst::Binary { dst, op, lhs, rhs } => write!(f, "{dst} = {op:?} {lhs}, {rhs}"),
			Inst::Call { dst, callee, args } => {
				let arg_list: Vec<String> = args.iter().map(ToString::to_string).collect();
				write!(f, "{dst} = call {callee}({})", arg_list.join(", "))
			}
		}
	}
}