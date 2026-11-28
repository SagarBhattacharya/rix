use crate::backend::rix_ir::BlockId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopTargets {
	pub continue_bb: BlockId,
	pub break_bb: BlockId,
}

#[derive(Debug, Default)]
pub struct LoopStack {
	stack: Vec<LoopTargets>,
}

impl LoopStack {
	pub fn new() -> Self {
		Self { stack: Vec::new() }
	}

	#[inline]
	pub fn push(&mut self, continue_bb: BlockId, break_bb: BlockId) {
		self.stack.push(LoopTargets {
			continue_bb,
			break_bb,
		});
	}

	#[inline]
	pub fn pop(&mut self) {
		debug_assert!(!self.stack.is_empty(), "popped empty loop stack");
		self.stack.pop();
	}

	#[inline]
	pub fn current(&self) -> Option<LoopTargets> {
		self.stack.last().copied()
	}
}
