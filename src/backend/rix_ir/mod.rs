pub mod display;
pub mod lower;
pub mod utils;

use crate::FxIndexSet;
use rix_abi::{RuntimeSymbol, Tagged};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ValueId(pub u32);

impl ValueId {
	/// Placeholder returned by diverging expressions (`return`, `break`, `continue`)
	/// when no active basic block exists to consume the value.
	pub const DUMMY: Self = Self(u32::MAX);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructLayout {
	pub name: String,
	pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItableLayout {
	pub target_type: String,
	pub interface_name: String,
	pub heap_kind: u8,
	pub concrete_type_id: u32,
	pub interface_id: u32,
	/// Unprefixed IR procedure names (`Rect__Shape__area` or `Rect__area`).
	pub methods: Vec<String>,
	/// Source method names (`area`, `label`) for runtime duck-typed lookup.
	pub method_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RixModule {
	pub structs: Vec<StructLayout>,
	pub itables: Vec<ItableLayout>,
	pub functions: Vec<RixProcedure>,
	pub string_literals: FxIndexSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RixProcedure {
	pub name: String,
	pub params: Vec<ValueId>,
	pub slot_count: u32,
	pub blocks: Vec<RixBasicBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RixBasicBlock {
	pub id: BlockId,
	pub label: String,
	pub phis: Vec<RixPhi>,
	pub insts: Vec<RixInstr>,
	pub term: RixTerm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RixInstr {
	Const {
		dst: ValueId,
		lit: Tagged,
	},
	StrConst {
		dst: ValueId,
		str_idx: usize,
	},
	SlotLoad {
		dst: ValueId,
		slot: SlotId,
	},
	SlotStore {
		slot: SlotId,
		val: ValueId,
	},
	Unary {
		dst: ValueId,
		op: IrUnaryOp,
		operand: ValueId,
	},
	Binary {
		dst: ValueId,
		op: IrBinOp,
		lhs: ValueId,
		rhs: ValueId,
	},
	Call {
		dst: ValueId,
		callee: String,
		args: Vec<ValueId>,
	},
	RuntimeCall {
		dst: ValueId,
		func: RuntimeSymbol,
		args: Vec<ValueId>,
	},
	CallIndirect {
		dst: ValueId,
		fn_ptr: ValueId,
		args: Vec<ValueId>,
	},
	StructNew {
		dst: ValueId,
		type_id: u32,
		field_count: u32,
	},
	FieldGet {
		dst: ValueId,
		obj: ValueId,
		field_str_idx: usize,
	},
	FieldSet {
		dst: ValueId,
		obj: ValueId,
		field_str_idx: usize,
		val: ValueId,
	},
	EnumNew {
		dst: ValueId,
		enum_id: u16,
		variant_idx: u32,
		slot_count: u16,
	},
	EnumSlotSet {
		dst: ValueId,
		val: ValueId,
		slot_idx: u16,
		item: ValueId,
	},
	EnumSlotGet {
		dst: ValueId,
		val: ValueId,
		slot_idx: u16,
	},
	EnumTag {
		dst: ValueId,
		val: ValueId,
		enum_id: u16,
	},
	DuckLookup {
		dst: ValueId,
		receiver: ValueId,
		method_str_idx: usize,
	},
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RixPhi {
	pub dst: ValueId,
	pub incoming: Vec<(BlockId, ValueId)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RixTerm {
	Jump(BlockId),
	Branch {
		cond: ValueId,
		then_bb: BlockId,
		else_bb: BlockId,
	},
	Return(ValueId),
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
