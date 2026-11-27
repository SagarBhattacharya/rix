use std::ops::Index;
use lasso::{Rodeo, Spur};

use crate::frontend::ast::{
	Expr, ExprKind, Item, ItemKind,
	Pattern, PatternKind, Stmt, StmtKind,
};

/// 4-byte `Copy` handle for an interned identifier, type name, or field/method name.
pub type Symbol = Spur;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
	pub start: u32,
	pub end: u32,
}

impl Span {
	#[inline]
	pub const fn new(start: u32, end: u32) -> Self {
		Self { start, end }
	}

	#[inline]
	pub const fn merge(self, other: Self) -> Self {
		Self {
			start: self.start,
			end: other.end,
		}
	}
}

macro_rules! define_node_id {
	($name:ident) => {
		#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
		pub struct $name(pub u32);

		impl $name {
			#[inline]
			pub const fn index(self) -> usize {
				self.0 as usize
			}
		}
	};
}

define_node_id!(ItemId);
define_node_id!(StmtId);
define_node_id!(ExprId);
define_node_id!(PatternId);

#[derive(Debug, Default, Clone)]
pub struct AstRepo {
	interner: Rodeo,
	items: Vec<Item>,
	stmts: Vec<Stmt>,
	exprs: Vec<Expr>,
	patterns: Vec<Pattern>,
}

impl AstRepo {
	pub fn new() -> Self {
		Self::default()
	}

	#[inline]
	pub fn intern(&mut self, text: impl AsRef<str>) -> Symbol {
		self.interner.get_or_intern(text)
	}

	#[inline]
	pub fn lookup(&self, text: impl AsRef<str>) -> Option<Symbol> {
		self.interner.get(text)
	}

	#[inline]
	pub fn resolve(&self, sym: Symbol) -> &str {
		self.interner.resolve(&sym)
	}

	#[inline]
	pub fn alloc_item(&mut self, kind: ItemKind, span: Span) -> ItemId {
		let id = ItemId(self.items.len() as u32);
		self.items.push(Item { kind, span });
		id
	}

	#[inline]
	pub fn alloc_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
		let id = StmtId(self.stmts.len() as u32);
		self.stmts.push(Stmt { kind, span });
		id
	}

	#[inline]
	pub fn alloc_expr(&mut self, kind: ExprKind, span: Span) -> ExprId {
		let id = ExprId(self.exprs.len() as u32);
		self.exprs.push(Expr { kind, span });
		id
	}

	#[inline]
	pub fn alloc_pattern(&mut self, kind: PatternKind, span: Span) -> PatternId {
		let id = PatternId(self.patterns.len() as u32);
		self.patterns.push(Pattern { kind, span });
		id
	}

	#[inline]
	pub fn item_count(&self) -> usize {
		self.items.len()
	}

	#[inline]
	pub fn stmt_count(&self) -> usize {
		self.stmts.len()
	}

	#[inline]
	pub fn expr_count(&self) -> usize {
		self.exprs.len()
	}

	#[inline]
	pub fn pattern_count(&self) -> usize {
		self.patterns.len()
	}
}

impl Index<ItemId> for AstRepo {
	type Output = Item;

	#[inline]
	fn index(&self, id: ItemId) -> &Self::Output {
		&self.items[id.index()]
	}
}

impl Index<StmtId> for AstRepo {
	type Output = Stmt;

	#[inline]
	fn index(&self, id: StmtId) -> &Self::Output {
		&self.stmts[id.index()]
	}
}

impl Index<ExprId> for AstRepo {
	type Output = Expr;

	#[inline]
	fn index(&self, id: ExprId) -> &Self::Output {
		&self.exprs[id.index()]
	}
}

impl Index<PatternId> for AstRepo {
	type Output = Pattern;

	#[inline]
	fn index(&self, id: PatternId) -> &Self::Output {
		&self.patterns[id.index()]
	}
}