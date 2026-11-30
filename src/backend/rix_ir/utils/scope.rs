use crate::backend::rix_ir::{SlotId, ValueId};
use crate::parser::frontend::ast::Symbol;
use rustc_hash::FxHashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
	/// `final` local or function parameter backed directly by an SSA register.
	Immutable(ValueId),
	/// `var` local backed by an 8-byte stack slot.
	Mutable(SlotId),
}

#[derive(Debug, Default)]
pub struct ScopeManager {
	frames: Vec<FxHashMap<Symbol, Binding>>,
}

impl ScopeManager {
	pub fn new() -> Self {
		Self {
			frames: vec![FxHashMap::default()],
		}
	}

	/// Push a new lexical scope (e.g., on function entry or `{ ... }` block).
	pub fn push_scope(&mut self) {
		self.frames.push(FxHashMap::default());
	}

	/// Pop the innermost lexical scope.
	pub fn pop_scope(&mut self) {
		debug_assert!(self.frames.len() > 1, "cannot pop root scope frame");
		self.frames.pop();
	}

	/// Bind an immutable (`final`) identifier in the current scope.
	pub fn bind_immutable(&mut self, name: Symbol, val: ValueId) {
		let frame = self.frames.last_mut().expect("no active scope frame");
		frame.insert(name, Binding::Immutable(val));
	}

	/// Bind a mutable (`var`) identifier in the current scope.
	pub fn bind_mutable(&mut self, name: Symbol, slot: SlotId) {
		let frame = self.frames.last_mut().expect("no active scope frame");
		frame.insert(name, Binding::Mutable(slot));
	}

	/// Check whether `name` is already declared in the innermost scope.
	pub fn is_declared_in_current(&self, name: Symbol) -> bool {
		self
			.frames
			.last()
			.is_some_and(|frame| frame.contains_key(&name))
	}

	/// Resolve `name` from innermost scope to outermost scope.
	pub fn resolve(&self, name: Symbol) -> Option<Binding> {
		self
			.frames
			.iter()
			.rev()
			.find_map(|frame| frame.get(&name).copied())
	}
}
