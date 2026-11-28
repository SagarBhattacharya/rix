use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixInstr, RixTerm, ValueId};
use crate::frontend::ast::{Block, StmtId, StmtKind};
use rix_abi::Tagged;

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_stmt(&mut self, stmt_id: StmtId) {
		let stmt = &self.ast[stmt_id];
		match &stmt.kind {
			StmtKind::VarDecl {
				is_final,
				name,
				init,
				..
			} => {
				let init_val = self.lower_expr(*init);
				if *is_final {
					self.scopes.bind_immutable(*name, init_val);
				} else {
					let slot = self.ids.next_slot();
					self.emit(RixInstr::SlotStore {
						slot,
						val: init_val,
					});
					self.scopes.bind_mutable(*name, slot);
				}
			}

			StmtKind::Assign { target, op, value } => {
				self.lower_assign(*target, *op, *value);
			}

			StmtKind::Expr(expr) => {
				self.lower_expr(*expr);
			}

			StmtKind::Return(expr) => {
				let val = match expr {
					Some(e) => self.lower_expr(*e),
					None => {
						let unit = self.emit_const(Tagged::UNIT);
						match self.resolved.implicit_return_ctors[stmt_id] {
							Some(ctor) => self.lower_implicit_enum_values(ctor, vec![unit]),
							None => unit,
						}
					}
				};
				self.seal_block(RixTerm::Return(val));
			}

			StmtKind::Break => {
				let target = self.loops.current().expect("break validated by sema");
				self.seal_block(RixTerm::Jump(target.break_bb));
			}

			StmtKind::Continue => {
				let target = self.loops.current().expect("continue validated by sema");
				self.seal_block(RixTerm::Jump(target.continue_bb));
			}

			StmtKind::While { cond, body } => self.lower_while(*cond, body),

			StmtKind::For {
				binding,
				iter,
				body,
			} => self.lower_for(*binding, *iter, body),

			StmtKind::Error => {
				unreachable!("rejected during semantic analysis")
			}
		}
	}

	pub(super) fn lower_block(&mut self, block: &Block) -> Option<ValueId> {
		self.scopes.push_scope();

		for &stmt_id in &block.stmts {
			self.lower_stmt(stmt_id);
			if self.is_terminated() {
				self.scopes.pop_scope();
				return None;
			}
		}

		let result = match block.tail_expr {
			Some(expr_id) => {
				let val = self.lower_expr(expr_id);
				(!self.is_terminated()).then_some(val)
			}
			None => (!self.is_terminated()).then(|| self.emit_const(Tagged::UNIT)),
		};

		self.scopes.pop_scope();
		result
	}
}
