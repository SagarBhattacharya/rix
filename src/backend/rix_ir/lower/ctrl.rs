use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::{IrBinOp, RixInstr, RixPhi, RixTerm, ValueId};
use crate::frontend::ast::{Block, ExprId, Symbol};
use crate::frontend::semantic::check::types::TryKind;
use crate::frontend::semantic::collect::types::{OPTION_ENUM_ID, RESULT_ENUM_ID};
use rix_abi::{InternalFn, IntrinsicMethod, Tagged};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_if(
		&mut self,
		cond: ExprId,
		then_branch: &Block,
		else_branch: Option<ExprId>,
	) -> ValueId {
		let cond_val = self.lower_expr(cond);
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
		if let Some(then_val) = self.lower_block(then_branch) {
			incoming.push((self.current_id(), then_val));
			self.seal_block(RixTerm::Jump(join_bb.id()));
		}

		self.switch_to(else_bb);
		let else_val = match else_branch {
			Some(expr_id) => self.lower_expr(expr_id),
			None => self.emit_const(Tagged::UNIT),
		};

		if !self.is_terminated() {
			incoming.push((self.current_id(), else_val));
			self.seal_block(RixTerm::Jump(join_bb.id()));
		}

		if incoming.is_empty() {
			return ValueId::DUMMY;
		}

		let dst = self.ids.next_value();
		join_bb.push_phi(RixPhi { dst, incoming });

		self.switch_to(join_bb);
		dst
	}

	pub(super) fn lower_short_circuit(&mut self, lhs: ExprId, rhs: ExprId, is_and: bool) -> ValueId {
		let lhs_val = self.lower_expr(lhs);
		let lhs_end_bb = self.current_id();

		let rhs_bb = self.new_block("sc.rhs");
		let join_bb = self.new_block("sc.join");
		let (rhs_id, join_id) = (rhs_bb.id(), join_bb.id());

		let (then_bb, else_bb) = if is_and {
			(rhs_id, join_id)
		} else {
			(join_id, rhs_id)
		};
		self.seal_block(RixTerm::Branch {
			cond: lhs_val,
			then_bb,
			else_bb,
		});

		self.switch_to(rhs_bb);
		let rhs_val = self.lower_expr(rhs);
		let mut incoming = vec![(lhs_end_bb, lhs_val)];

		if !self.is_terminated() {
			incoming.push((self.current_id(), rhs_val));
			self.seal_block(RixTerm::Jump(join_id));
		}

		self.switch_to(join_bb);
		let dst = self.ids.next_value();
		self.push_phi(RixPhi { dst, incoming });
		dst
	}

	pub(super) fn lower_while(&mut self, cond: ExprId, body: &Block) {
		let cond_bb = self.new_block("while.cond");
		let body_bb = self.new_block("while.body");
		let exit_bb = self.new_block("while.exit");
		let (cond_id, body_id, exit_id) = (cond_bb.id(), body_bb.id(), exit_bb.id());

		self.seal_block(RixTerm::Jump(cond_id));

		self.switch_to(cond_bb);
		let cond_val = self.lower_expr(cond);
		self.seal_block(RixTerm::Branch {
			cond: cond_val,
			then_bb: body_id,
			else_bb: exit_id,
		});

		self.loops.push(cond_id, exit_id);

		self.switch_to(body_bb);
		self.lower_block(body);
		if !self.is_terminated() {
			self.seal_block(RixTerm::Jump(cond_id));
		}

		self.loops.pop();
		self.switch_to(exit_bb);
	}

	pub(super) fn lower_try(&mut self, expr_id: ExprId, inner: ExprId) -> ValueId {
		let val = self.lower_expr(inner);
		if self.is_terminated() {
			return ValueId::DUMMY;
		}

		let enum_id = match self
			.resolved
			.try_kind_of(expr_id)
			.expect("try kind validated by sema")
		{
			TryKind::Option => OPTION_ENUM_ID,
			TryKind::Result => RESULT_ENUM_ID,
		};

		let tag = self.ids.next_value();
		self.emit(RixInstr::EnumTag {
			dst: tag,
			val,
			enum_id,
		});

		let zero = self.emit_const(Tagged::tag_int(0));
		let is_ok = self.ids.next_value();
		self.emit(RixInstr::Binary {
			dst: is_ok,
			op: IrBinOp::Eq,
			lhs: tag,
			rhs: zero,
		});

		let ok_bb = self.new_block("try.ok");
		let err_bb = self.new_block("try.err");
		self.seal_block(RixTerm::Branch {
			cond: is_ok,
			then_bb: ok_bb.id(),
			else_bb: err_bb.id(),
		});

		// Failure path: forward the already-allocated `None`/`Err` enum directly.
		self.switch_to(err_bb);
		self.seal_block(RixTerm::Return(val));

		// Success path: unwrap slot 0 and continue lowering in `try.ok`.
		self.switch_to(ok_bb);
		let dst = self.ids.next_value();
		self.emit(RixInstr::EnumSlotGet {
			dst,
			val,
			slot_idx: 0,
		});
		dst
	}

	pub(super) fn lower_for(&mut self, binding: Symbol, iter: ExprId, body: &Block) {
		let list_val = self.lower_expr(iter);
		let idx_slot = self.ids.next_slot();
		let zero = self.emit_const(Tagged::tag_int(0));
		self.emit(RixInstr::SlotStore {
			slot: idx_slot,
			val: zero,
		});

		let cond_bb = self.new_block("for.cond");
		let body_bb = self.new_block("for.body");
		let step_bb = self.new_block("for.step");
		let exit_bb = self.new_block("for.exit");
		let (cond_id, body_id, step_id, exit_id) =
			(cond_bb.id(), body_bb.id(), step_bb.id(), exit_bb.id());

		self.seal_block(RixTerm::Jump(cond_id));

		// for.cond: idx < list.len()
		self.switch_to(cond_bb);
		let cur_idx = self.ids.next_value();
		self.emit(RixInstr::SlotLoad {
			dst: cur_idx,
			slot: idx_slot,
		});
		let len_val = self.ids.next_value();
		self.emit(RixInstr::RuntimeCall {
			dst: len_val,
			func: IntrinsicMethod::ListLen.into(),
			args: vec![list_val],
		});
		let has_next = self.ids.next_value();
		self.emit(RixInstr::Binary {
			dst: has_next,
			op: IrBinOp::Lt,
			lhs: cur_idx,
			rhs: len_val,
		});
		self.seal_block(RixTerm::Branch {
			cond: has_next,
			then_bb: body_id,
			else_bb: exit_id,
		});

		// for.body: final <binding> = list[idx]; <body...>
		self.loops.push(step_id, exit_id);
		self.switch_to(body_bb);

		let body_idx = self.ids.next_value();
		self.emit(RixInstr::SlotLoad {
			dst: body_idx,
			slot: idx_slot,
		});
		let item_val = self.ids.next_value();
		self.emit(RixInstr::RuntimeCall {
			dst: item_val,
			func: InternalFn::ListGet.into(),
			args: vec![list_val, body_idx],
		});

		self.scopes.push_scope();
		self.scopes.bind_immutable(binding, item_val);
		self.lower_block(body);
		self.scopes.pop_scope();

		if !self.is_terminated() {
			self.seal_block(RixTerm::Jump(step_id));
		}
		self.loops.pop();

		// for.step: idx = idx + 1; jmp for.cond
		self.switch_to(step_bb);
		let step_idx = self.ids.next_value();
		self.emit(RixInstr::SlotLoad {
			dst: step_idx,
			slot: idx_slot,
		});
		let one = self.emit_const(Tagged::tag_int(1));
		let next_idx = self.ids.next_value();
		self.emit(RixInstr::Binary {
			dst: next_idx,
			op: IrBinOp::Add,
			lhs: step_idx,
			rhs: one,
		});
		self.emit(RixInstr::SlotStore {
			slot: idx_slot,
			val: next_idx,
		});
		self.seal_block(RixTerm::Jump(cond_id));

		self.switch_to(exit_bb);
	}
}
