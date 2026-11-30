use lasso::{Rodeo, Spur};
use std::ops::Index;
use std::sync::Arc;
use typed_index_collections::TiVec;

use crate::parser::frontend::ast::{Expr, ExprKind, Item, ItemKind, Pattern, PatternKind, Stmt, StmtKind};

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

		impl From<usize> for $name {
			#[inline]
			fn from(idx: usize) -> Self {
				Self(u32::try_from(idx).expect(concat!(stringify!($name), " arena overflow")))
			}
		}

		impl From<$name> for usize {
			#[inline]
			fn from(id: $name) -> usize {
				id.0 as usize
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
	interner: Option<Arc<Rodeo>>,
	items: TiVec<ItemId, Item>,
	stmts: TiVec<StmtId, Stmt>,
	exprs: TiVec<ExprId, Expr>,
	patterns: TiVec<PatternId, Pattern>,
}

impl AstRepo {
	pub fn new() -> Self {
		Self::default()
	}

	/// Attaches the frozen interner once parsing completes.
	pub fn attach_interner(&mut self, interner: Arc<Rodeo>) {
		self.interner = Some(interner);
	}

	#[inline]
	pub fn lookup(&self, text: impl AsRef<str>) -> Option<Symbol> {
		self.interner.as_ref()?.get(text)
	}

	#[inline]
	pub fn resolve(&self, sym: Symbol) -> &str {
		self
			.interner
			.as_ref()
			.expect("interner must be attached before resolving symbols")
			.resolve(&sym)
	}

	#[inline]
	pub fn alloc_item(&mut self, is_pub: bool, kind: ItemKind, span: Span) -> ItemId {
		self.items.push_and_get_key(Item { is_pub, kind, span })
	}

	#[inline]
	pub fn alloc_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
		self.stmts.push_and_get_key(Stmt { kind, span })
	}

	#[inline]
	pub fn alloc_expr(&mut self, kind: ExprKind, span: Span) -> ExprId {
		self.exprs.push_and_get_key(Expr { kind, span })
	}

	#[inline]
	pub fn alloc_pattern(&mut self, kind: PatternKind, span: Span) -> PatternId {
		self.patterns.push_and_get_key(Pattern { kind, span })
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
		&self.items[id]
	}
}

impl Index<StmtId> for AstRepo {
	type Output = Stmt;

	#[inline]
	fn index(&self, id: StmtId) -> &Self::Output {
		&self.stmts[id]
	}
}

impl Index<ExprId> for AstRepo {
	type Output = Expr;

	#[inline]
	fn index(&self, id: ExprId) -> &Self::Output {
		&self.exprs[id]
	}
}

impl Index<PatternId> for AstRepo {
	type Output = Pattern;

	#[inline]
	fn index(&self, id: PatternId) -> &Self::Output {
		&self.patterns[id]
	}
}
