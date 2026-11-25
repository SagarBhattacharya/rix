mod display;

use indexmap::IndexSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ValueId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotId(pub u32);

/// Tagged 64-bit word constants matching `runtime.c`.
pub mod tag {
	pub const UNIT: i64 = 0b100;
	pub const FALSE: i64 = 0b010;
	pub const TRUE: i64 = 0b110;

	#[inline]
	pub const fn int(n: i64) -> i64 {
		(n << 1) | 1
	}

	#[inline]
	pub const fn bool(b: bool) -> i64 {
		if b { TRUE } else { FALSE }
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrModule {
	pub functions: Vec<IrFunction>,
	pub string_literals: IndexSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrFunction {
	pub name: String,
	pub params: Vec<ValueId>,
	pub slot_count: u32,
	pub blocks: Vec<BasicBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicBlock {
	pub id: BlockId,
	pub label: String,
	pub phis: Vec<Phi>,
	pub insts: Vec<Inst>,
	pub term: Terminator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phi {
	pub dst: ValueId,
	pub incoming: Vec<(BlockId, ValueId)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrUnaryOp {
	Neg,
	Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrBinOp {
	Add,
	Sub,
	Mul,
	Div,
	Mod,
	Eq,
	Neq,
	Lt,
	Lte,
	Gt,
	Gte,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inst {
	/// Materializes a pre-tagged 64-bit immediate (`tag::int`, `tag::bool`, `tag::UNIT`).
	ConstTagged { dst: ValueId, bits: i64 },
	/// Loads a 64-bit tagged word from a mutable local stack slot (`alloc8 8`).
	SlotLoad { dst: ValueId, slot: SlotId },
	/// Stores a 64-bit tagged word into a mutable local stack slot.
	SlotStore { slot: SlotId, val: ValueId },
	/// Unary operation on a tagged scalar.
	Unary {
		dst: ValueId,
		op: IrUnaryOp,
		operand: ValueId,
	},
	/// Binary operation on two tagged scalars, producing a tagged `Int` or `Bool`.
	Binary {
		dst: ValueId,
		op: IrBinOp,
		lhs: ValueId,
		rhs: ValueId,
	},
	/// Direct call to another `rix` function or `runtime.c` helper (`$rix_*`).
	Call {
		dst: ValueId,
		callee: String,
		args: Vec<ValueId>,
	},
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Terminator {
	Jump(BlockId),
	/// Branches on a tagged boolean (`tag::TRUE` -> `then_bb`, `tag::FALSE` -> `else_bb`).
	Branch {
		cond: ValueId,
		then_bb: BlockId,
		else_bb: BlockId,
	},
	Return(ValueId),
}