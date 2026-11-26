use std::collections::HashMap;

use crate::backend::rix_ir::{SlotId, ValueId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
	/// `final` local or function parameter backed directly by an SSA register.
	Immutable(ValueId),
	/// `var` local backed by an 8-byte stack slot.
	Mutable(SlotId),
}

#[derive(Debug, Default)]
pub struct ScopeManager {
	frames: Vec<HashMap<String, Binding>>,
}

impl ScopeManager {
	pub fn new() -> Self {
		Self {
			frames: vec![HashMap::new()],
		}
	}

	/// Push a new lexical scope (e.g., on function entry or `{ ... }` block).
	pub fn push_scope(&mut self) {
		self.frames.push(HashMap::new());
	}

	/// Pop the innermost lexical scope.
	pub fn pop_scope(&mut self) {
		debug_assert!(self.frames.len() > 1, "cannot pop root scope frame");
		self.frames.pop();
	}

	/// Bind an immutable (`final`) identifier in the current scope.
	pub fn bind_immutable(&mut self, name: impl Into<String>, val: ValueId) {
		let frame = self.frames.last_mut().expect("no active scope frame");
		frame.insert(name.into(), Binding::Immutable(val));
	}

	/// Bind a mutable (`var`) identifier in the current scope.
	pub fn bind_mutable(&mut self, name: impl Into<String>, slot: SlotId) {
		let frame = self.frames.last_mut().expect("no active scope frame");
		frame.insert(name.into(), Binding::Mutable(slot));
	}

	/// Check whether `name` is already declared in the innermost scope (for redeclaration errors).
	pub fn is_declared_in_current(&self, name: &str) -> bool {
		self.frames
			.last()
			.is_some_and(|frame| frame.contains_key(name))
	}

	/// Resolve `name` from innermost scope to outermost scope.
	pub fn resolve(&self, name: &str) -> Option<Binding> {
		self.frames
			.iter()
			.rev()
			.find_map(|frame| frame.get(name).copied())
	}
}