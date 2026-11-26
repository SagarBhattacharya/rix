use crate::backend::rix_ir::{BlockId, SlotId, ValueId};

pub struct ProcedureIdCounter {
	next_value_id: u32,
	next_slot_id: u32,
	next_block_id: u32,
}

impl ProcedureIdCounter {
	pub fn new() -> ProcedureIdCounter {
		ProcedureIdCounter {
			next_block_id: 0,
			next_slot_id: 0,
			next_value_id: 0,
		}
	}
	
	pub fn next_value(&mut self) -> ValueId {
		let id = ValueId(self.next_value_id);
		self.next_value_id += 1;
		id
	}

	pub fn next_slot(&mut self) -> SlotId {
		let id = SlotId(self.next_slot_id);
		self.next_slot_id += 1;
		id
	}

	pub fn next_block(&mut self) -> BlockId {
		let id = BlockId(self.next_block_id);
		self.next_block_id += 1;
		id
	}
	
	pub fn slot_count(&self) -> u32 {
		self.next_slot_id
	}
	
	pub fn reset(&mut self) {
		self.next_slot_id = 0;
		self.next_block_id = 0;
		self.next_value_id = 0;
	}
}

impl Default for ProcedureIdCounter {
	fn default() -> Self {
		ProcedureIdCounter::new()
	}
}