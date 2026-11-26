use crate::backend::rix_ir::lower::LowerError;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{RixPhi, RixTerm, ValueId};
use crate::frontend::ast::{Block, ExprId};
use rix_abi::Tagged;

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_if(
		&mut self,
		cond: ExprId,
		then_branch: &Block,
		else_branch: Option<ExprId>,
	) -> Result<ValueId, LowerError> {
		let cond_val = self.lower_expr(cond)?;
		let then_bb = self.new_block("if.then");
		let else_bb = self.new_block("if.else");
		let mut join_bb = self.new_block("if.join");

		self.seal_block(RixTerm::Branch {
			cond: cond_val,
			then_bb: then_bb.id(),
			else_bb: else_bb.id(),
		});

		let mut incoming = vec![];

		self.switch_to(then_bb);
		if let Some(then_val) = self.lower_block(then_branch)? {
			incoming.push((self.current_id(), then_val));
			self.seal_block(RixTerm::Jump(join_bb.id()));
		}

		self.switch_to(else_bb);
		let else_val = match else_branch {
			Some(expr_id) => self.lower_expr(expr_id)?,
			None => self.emit_const(Tagged::UNIT),
		};

		if !self.is_terminated() {
			incoming.push((self.current_id(), else_val));
			self.seal_block(RixTerm::Jump(join_bb.id()));
		}

		if incoming.is_empty() {
			return Ok(ValueId::DUMMY);
		}

		let dst = self.ids.next_value();
		join_bb.push_phi(RixPhi { dst, incoming });

		self.switch_to(join_bb);
		Ok(dst)
	}

	pub(super) fn lower_short_circuit(
		&mut self,
		lhs: ExprId,
		rhs: ExprId,
		is_and: bool,
	) -> Result<ValueId, LowerError> {
		let lhs_val = self.lower_expr(lhs)?;
		let lhs_end_bb = self.current_id();

		let rhs_bb = self.new_block("sc.rhs");
		let join_bb = self.new_block("sc.join");
		let (rhs_id, join_id) = (rhs_bb.id(), join_bb.id());

		let (then_bb, else_bb) = if is_and {
			(rhs_id, join_id)
		} else {
			(join_id, rhs_id)
		};
		self.seal_block(RixTerm::Branch { cond: lhs_val, then_bb, else_bb });

		self.switch_to(rhs_bb);
		let rhs_val = self.lower_expr(rhs)?;
		let mut incoming = vec![(lhs_end_bb, lhs_val)];

		if !self.is_terminated() {
			incoming.push((self.current_id(), rhs_val));
			self.seal_block(RixTerm::Jump(join_id));
		}

		self.switch_to(join_bb);
		let dst = self.ids.next_value();
		self.push_phi(RixPhi { dst, incoming });
		Ok(dst)
	}

	pub(super) fn lower_while(
		&mut self,
		cond: ExprId,
		body: &Block
	) -> Result<(), LowerError> {
		let cond_bb = self.new_block("while.cond");
		let body_bb = self.new_block("while.body");
		let exit_bb = self.new_block("while.exit");
		let (cond_id, body_id, exit_id) = (
			cond_bb.id(),
			body_bb.id(),
			exit_bb.id()
		);

		self.seal_block(RixTerm::Jump(cond_id));

		self.switch_to(cond_bb);
		let cond_val = self.lower_expr(cond)?;
		self.seal_block(RixTerm::Branch {
			cond: cond_val,
			then_bb: body_id,
			else_bb: exit_id,
		});

		self.loops.push(cond_id, exit_id);

		self.switch_to(body_bb);
		self.lower_block(body)?;
		if !self.is_terminated() {
			self.seal_block(RixTerm::Jump(cond_id));
		}

		self.loops.pop();
		self.switch_to(exit_bb);
		Ok(())
	}
}