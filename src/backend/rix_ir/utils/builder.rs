use crate::backend::rix_ir::{
	BlockId, RixBasicBlock, RixInstr, RixPhi, RixTerm
};

pub struct RixBlockBuilder {
	id: BlockId,
	label: String,
	phis: Vec<RixPhi>,
	insts: Vec<RixInstr>,
}

impl RixBlockBuilder {
	pub fn new(
		id: BlockId,
		label: impl Into<String>
	) -> Self {
		Self {
			id,
			label: label.into(),
			phis: Vec::new(),
			insts: Vec::new(),
		}
	}

	#[inline]
	pub fn id(&self) -> BlockId {
		self.id
	}

	#[inline]
	pub fn push_phi(&mut self, phi: RixPhi) {
		self.phis.push(phi);
	}

	#[inline]
	pub fn push_inst(&mut self, inst: RixInstr) {
		self.insts.push(inst);
	}

	pub fn seal(self, term: RixTerm) -> RixBasicBlock {
		RixBasicBlock {
			id: self.id,
			label: self.label,
			phis: self.phis,
			insts: self.insts,
			term,
		}
	}
}