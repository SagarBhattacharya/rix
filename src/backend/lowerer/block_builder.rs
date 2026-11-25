use crate::backend::ir::{BasicBlock, BlockId, Inst, Phi, Terminator};

/// Buffers SSA `Phi` nodes and instructions for an active basic block
/// until consumed by [`BlockBuilder::seal`] with a [`Terminator`].
pub(super) struct BlockBuilder {
	id: BlockId,
	label: String,
	phis: Vec<Phi>,
	insts: Vec<Inst>,
}

impl BlockBuilder {
	pub(super) fn new(id: BlockId, label: impl Into<String>) -> Self {
		Self {
			id,
			label: label.into(),
			phis: Vec::new(),
			insts: Vec::new(),
		}
	}

	#[inline]
	pub(super) fn id(&self) -> BlockId {
		self.id
	}

	#[inline]
	pub(super) fn push_phi(&mut self, phi: Phi) {
		self.phis.push(phi);
	}

	#[inline]
	pub(super) fn push_inst(&mut self, inst: Inst) {
		self.insts.push(inst);
	}

	/// Consumes the builder and finalizes it into an immutable [`BasicBlock`].
	pub(super) fn seal(self, term: Terminator) -> BasicBlock {
		BasicBlock {
			id: self.id,
			label: self.label,
			phis: self.phis,
			insts: self.insts,
			term,
		}
	}
}