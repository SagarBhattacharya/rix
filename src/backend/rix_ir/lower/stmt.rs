use rix_abi::Tagged;
use crate::backend::rix_ir::lower::LowerError;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixInstr, RixTerm, ValueId};
use crate::frontend::ast::{Block, StmtId, StmtKind};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_stmt(
		&mut self,
		stmt_id: StmtId
	) -> Result<(), LowerError> {
		let stmt = &self.ast[stmt_id];
		match &stmt.kind {
			StmtKind::VarDecl { is_final, name, init, .. } => {
				if self.scopes.is_declared_in_current(name) {
					return Err(LowerError {
						message: format!("{} is already declared in this scope", name),
						span: stmt.span,
					});
				}

				let init_val = self.lower_expr(*init)?;
				if *is_final {
					self.scopes.bind_immutable(name.clone(), init_val);
				} else {
					let slot = self.ids.next_slot();
					self.emit(RixInstr::SlotStore {
						slot,
						val: init_val,
					});
					self.scopes.bind_mutable(name.clone(), slot);
				};
				Ok(())
			}

			StmtKind::Assign { target, op, value } =>
				self.lower_assign(*target, *op, *value),

			StmtKind::Expr(expr) => {
				self.lower_expr(*expr)?;
				Ok(())
			}

			StmtKind::Return(expr) => {
				let val = match expr {
					Some(e) => self.lower_expr(*e)?,
					None => self.emit_const(Tagged::UNIT),
				};
				self.seal_block(RixTerm::Return(val));
				Ok(())
			}

			StmtKind::Break => {
				let Some(target) = self.loops.current() else {
					return Err(LowerError {
						message: "`break` used outside of a loop".into(),
						span: stmt.span,
					});
				};
				self.seal_block(RixTerm::Jump(target.break_bb));
				Ok(())
			}

			StmtKind::Continue => {
				let Some(target) = self.loops.current() else {
					return Err(LowerError {
						message: "`continue` used outside of a loop".into(),
						span: stmt.span,
					});
				};
				self.seal_block(RixTerm::Jump(target.continue_bb));
				Ok(())
			}

			StmtKind::While { cond, body } => self.lower_while(*cond, body),

			StmtKind::For { .. } | StmtKind::Error => Err(LowerError {
				message: "unsupported statement in Slice 1".into(),
				span: stmt.span,
			}),
		}
	}

	pub(super) fn lower_block(
		&mut self,
		block: &Block
	) -> Result<Option<ValueId>, LowerError> {
		self.scopes.push_scope();

		for &stmt_id in &block.stmts {
			self.lower_stmt(stmt_id)?;
			if self.is_terminated() {
				self.scopes.pop_scope();
				return Ok(None);
			}
		}

		let result = match block.tail_expr {
			Some(expr_id) => {
				let val = self.lower_expr(expr_id)?;
				(!self.is_terminated()).then_some(val)
			}
			None => (!self.is_terminated())
				.then(|| self.emit_const(Tagged::UNIT)),
		};

		self.scopes.pop_scope();
		Ok(result)
	}
}