use lasso::Rodeo;
use rix_abi::Tagged;

use crate::backend::rix_ir::utils::builder::RixBlockBuilder;
use crate::backend::rix_ir::utils::counter::ProcedureIdCounter;
use crate::backend::rix_ir::utils::loops::LoopStack;
use crate::backend::rix_ir::utils::scope::ScopeManager;
use crate::backend::rix_ir::{
	BlockId, RixBasicBlock, RixInstr, RixModule, RixPhi, RixProcedure, RixTerm, ValueId,
};
use crate::parser::frontend::ast::{AstRepo, Symbol};
use crate::sema::check::types::CheckedModule;
use crate::sema::defs::DefRegistry;

pub struct RixProcedureBuilder<'a> {
	pub(super) interner: &'a Rodeo,
	pub(super) ast: &'a AstRepo,
	pub(super) registry: &'a DefRegistry,
	pub(super) resolved: &'a CheckedModule,
	pub(super) module: &'a mut RixModule,
	pub(super) name: String,
	pub(super) params: Vec<ValueId>,
	pub(super) ids: ProcedureIdCounter,
	pub(super) blocks: Vec<RixBasicBlock>,
	pub(super) current: Option<RixBlockBuilder>,
	pub(super) scopes: ScopeManager,
	pub(super) loops: LoopStack,
}

impl<'a> RixProcedureBuilder<'a> {
	pub fn new(
		interner: &'a Rodeo,
		ast: &'a AstRepo,
		registry: &'a DefRegistry,
		resolved: &'a CheckedModule,
		module: &'a mut RixModule,
		name: String,
	) -> Self {
		Self {
			interner,
			ast,
			registry,
			resolved,
			module,
			name,
			params: Vec::new(),
			ids: ProcedureIdCounter::new(),
			blocks: Vec::new(),
			current: None,
			scopes: ScopeManager::new(),
			loops: LoopStack::new(),
		}
	}

	pub fn add_param(&mut self, name: Symbol) -> ValueId {
		let id = self.ids.next_value();
		self.params.push(id);
		self.scopes.bind_immutable(name, id);
		id
	}

	pub fn finish(mut self) -> RixProcedure {
		self.blocks.sort_by_key(|bb| bb.id.0);
		RixProcedure {
			name: self.name,
			params: self.params,
			slot_count: self.ids.slot_count(),
			blocks: self.blocks,
		}
	}
}

impl RixProcedureBuilder<'_> {
	#[inline]
	pub(super) fn intern_symbol(&mut self, sym: Symbol) -> usize {
		let text = self.interner.resolve(&sym);
		if let Some(idx) = self.module.string_literals.get_index_of(text) {
			idx
		} else {
			let (idx, _) = self.module.string_literals.insert_full(text.to_string());
			idx
		}
	}

	#[inline]
	pub(super) fn intern_string(&mut self, value: String) -> usize {
		let (idx, _) = self.module.string_literals.insert_full(value);
		idx
	}

	#[inline]
	pub(super) fn new_block(&mut self, label: impl Into<String>) -> RixBlockBuilder {
		RixBlockBuilder::new(self.ids.next_block(), label)
	}

	#[inline]
	pub(super) fn is_terminated(&self) -> bool {
		self.current.is_none()
	}

	#[inline]
	pub(super) fn switch_to(&mut self, bb: RixBlockBuilder) {
		debug_assert!(self.current.is_none(), "seal active block before switching");
		self.current = Some(bb);
	}

	#[inline]
	pub(super) fn current_id(&self) -> BlockId {
		self.current.as_ref().expect("no active block").id()
	}

	#[inline]
	pub(super) fn emit(&mut self, instr: RixInstr) {
		if let Some(bb) = &mut self.current {
			bb.push_inst(instr);
		}
	}

	#[inline]
	pub(super) fn emit_const(&mut self, lit: Tagged) -> ValueId {
		let dst = self.ids.next_value();
		self.emit(RixInstr::Const { dst, lit });
		dst
	}

	#[inline]
	pub(super) fn seal_block(&mut self, term: RixTerm) {
		if let Some(bb) = self.current.take() {
			self.blocks.push(bb.seal(term));
		}
	}

	#[inline]
	pub(super) fn push_phi(&mut self, phi: RixPhi) {
		if let Some(bb) = &mut self.current {
			bb.push_phi(phi);
		}
	}
}
