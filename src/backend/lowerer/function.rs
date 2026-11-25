use std::collections::HashMap;

use crate::ast::{AssignOp, BinaryOp, Block, Expr, ExprKind, FnDecl, Param, Stmt, StmtKind, UnaryOp};
use crate::backend::lowerer::block_builder::BlockBuilder;
use crate::backend::lowerer::LowerError;
use crate::backend::ir::{tag, BasicBlock, BlockId, Inst, IrBinOp, IrFunction, IrModule, SlotId, Terminator, ValueId, IrUnaryOp, Phi};

#[derive(Debug, Clone, Copy)]
pub(super) enum Binding {
	Immutable(ValueId),
	Mutable(SlotId),
}

pub(super) struct FnLowerer<'m> {
	#[allow(dead_code)]
	module: &'m mut IrModule,
	name: String,
	params: Vec<ValueId>,
	next_val: u32,
	next_slot: u32,
	next_block: u32,
	blocks: Vec<BasicBlock>,
	current: Option<BlockBuilder>,
	scopes: Vec<HashMap<String, Binding>>,
	loops: Vec<(BlockId, BlockId)>, // (header_bb, exit_bb)
}

impl<'m> FnLowerer<'m> {
	pub(super) fn new(module: &'m mut IrModule, name: String) -> Self {
		Self {
			module,
			name,
			params: Vec::new(),
			next_val: 0,
			next_slot: 0,
			next_block: 0,
			blocks: Vec::new(),
			current: None,
			scopes: vec![HashMap::new()],
			loops: Vec::new(),
		}
	}

	pub(super) fn finish(mut self) -> IrFunction {
		self.blocks.sort_by_key(|bb| bb.id.0);
		IrFunction {
			name: self.name,
			params: self.params,
			slot_count: self.next_slot,
			blocks: self.blocks,
		}
	}

	// --- ID & Block Lifecycle ---

	#[inline]
	fn fresh_val(&mut self) -> ValueId {
		let id = ValueId(self.next_val);
		self.next_val += 1;
		id
	}

	#[inline]
	fn fresh_slot(&mut self) -> SlotId {
		let id = SlotId(self.next_slot);
		self.next_slot += 1;
		id
	}

	fn new_block(&mut self, label: impl Into<String>) -> BlockBuilder {
		let id = BlockId(self.next_block);
		self.next_block += 1;
		BlockBuilder::new(id, label)
	}

	fn switch_to(&mut self, bb: BlockBuilder) {
		debug_assert!(self.current.is_none(), "seal active block before switching");
		self.current = Some(bb);
	}

	#[inline]
	fn current_id(&self) -> BlockId {
		self.current.as_ref().expect("no active block").id()
	}

	#[inline]
	fn is_terminated(&self) -> bool {
		self.current.is_none()
	}

	fn emit(&mut self, inst: Inst) {
		if let Some(bb) = &mut self.current {
			bb.push_inst(inst);
		}
	}

	fn emit_const(&mut self, bits: i64) -> ValueId {
		let dst = self.fresh_val();
		self.emit(Inst::ConstTagged { dst, bits });
		dst
	}

	fn seal_block(&mut self, term: Terminator) {
		if let Some(bb) = self.current.take() {
			self.blocks.push(bb.seal(term));
		}
	}

	// --- Lexical Scopes ---

	fn push_scope(&mut self) {
		self.scopes.push(HashMap::new());
	}

	fn pop_scope(&mut self) {
		self.scopes.pop();
	}

	fn bind(&mut self, name: String, binding: Binding) {
		self.scopes.last_mut().unwrap().insert(name, binding);
	}

	fn lookup(&self, name: &str) -> Option<Binding> {
		self.scopes
			.iter()
			.rev()
			.find_map(|scope| scope.get(name).copied())
	}

	// --- AST Lowering Entry Points (Next Step) ---

	pub(super) fn lower_fn(
		module: &'m mut IrModule,
		decl: &FnDecl
	) -> Result<IrFunction, LowerError> {
		let name = if decl.name == "main" {
			"rix_main".to_string()
		} else {
			decl.name.clone()
		};

		let mut cx = Self::new(module, name);
		let entry = cx.new_block("entry");
		cx.switch_to(entry);

		for param in &decl.params {
			let Param::Named { name, .. } = param else {
				return Err(LowerError {
					message: "`self` parameters are unsupported in Slice 1".into(),
					span: decl.span,
				});
			};
			let val = cx.fresh_val();
			cx.params.push(val);
			cx.bind(name.clone(), Binding::Immutable(val));
		}

		if let Some(tail) = cx.lower_block(&decl.body)? {
			cx.seal_block(Terminator::Return(tail));
		}
		Ok(cx.finish())
	}

	fn lower_block(&mut self, block: &Block) -> Result<Option<ValueId>, LowerError> {
		self.push_scope();

		for stmt in &block.stmts {
			self.lower_stmt(stmt)?;
			if self.is_terminated() {
				self.pop_scope();
				return Ok(None);
			}
		}

		let result = match &block.tail_expr {
			Some(expr) => {
				let val = self.lower_expr(expr)?;
				(!self.is_terminated()).then_some(val)
			}
			None => Some(self.emit_const(tag::UNIT)),
		};

		self.pop_scope();
		Ok(result)
	}

	fn lower_stmt(&mut self, stmt: &Stmt) -> Result<(), LowerError> {
		match &stmt.kind {
			StmtKind::VarDecl {
				is_final,
				name,
				init,
				..
			} => {
				let init_val = self.lower_expr(init)?;
				let binding = if *is_final {
					Binding::Immutable(init_val)
				} else {
					let slot = self.fresh_slot();
					self.emit(Inst::SlotStore {
						slot,
						val: init_val,
					});
					Binding::Mutable(slot)
				};
				self.bind(name.clone(), binding);
				Ok(())
			}

			StmtKind::Assign { target, op, value } => self.lower_assign(target, *op, value),

			StmtKind::Return(expr) => {
				let val = match expr {
					Some(e) => self.lower_expr(e)?,
					None => self.emit_const(tag::UNIT),
				};
				self.seal_block(Terminator::Return(val));
				Ok(())
			}

			StmtKind::Break => {
				let (_, exit_bb) = self.loops.last().copied().ok_or_else(|| LowerError {
					message: "`break` used outside of a loop".into(),
					span: stmt.span,
				})?;
				self.seal_block(Terminator::Jump(exit_bb));
				Ok(())
			}

			StmtKind::Continue => {
				let (header_bb, _) = self.loops.last().copied().ok_or_else(|| LowerError {
					message: "`continue` used outside of a loop".into(),
					span: stmt.span,
				})?;
				self.seal_block(Terminator::Jump(header_bb));
				Ok(())
			}

			StmtKind::While { cond, body } => self.lower_while(cond, body),

			StmtKind::Expr(expr) => {
				self.lower_expr(expr)?;
				Ok(())
			}

			StmtKind::For { .. } | StmtKind::Error => Err(LowerError {
				message: "unsupported statement in Slice 1".into(),
				span: stmt.span,
			}),
		}
	}

	fn lower_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr) -> Result<(), LowerError> {
		let ExprKind::Ident(name) = &target.kind else {
			return Err(LowerError {
				message: "only variable assignments are supported in Slice 1".into(),
				span: target.span,
			});
		};

		let slot = match self.lookup(name) {
			Some(Binding::Mutable(slot)) => slot,
			Some(Binding::Immutable(_)) => {
				return Err(LowerError {
					message: format!("cannot assign to `final` variable `{name}`"),
					span: target.span,
				});
			}
			None => {
				return Err(LowerError {
					message: format!("undefined variable `{name}`"),
					span: target.span,
				});
			}
		};

		let rhs = self.lower_expr(value)?;
		let stored = match op {
			AssignOp::Assign => rhs,
			_ => {
				let prev = self.fresh_val();
				self.emit(Inst::SlotLoad { dst: prev, slot });
				let dst = self.fresh_val();
				self.emit(Inst::Binary {
					dst,
					op: compound_binop(op),
					lhs: prev,
					rhs,
				});
				dst
			}
		};

		self.emit(Inst::SlotStore { slot, val: stored });
		Ok(())
	}

	fn lower_expr(&mut self, expr: &Expr) -> Result<ValueId, LowerError> {
		match &expr.kind {
			ExprKind::Int(n) => Ok(self.emit_const(tag::int(*n))),
			ExprKind::Bool(b) => Ok(self.emit_const(tag::bool(*b))),

			ExprKind::Ident(name) => match self.lookup(name) {
				Some(Binding::Immutable(val)) => Ok(val),
				Some(Binding::Mutable(slot)) => {
					let dst = self.fresh_val();
					self.emit(Inst::SlotLoad { dst, slot });
					Ok(dst)
				}
				None => Err(LowerError {
					message: format!("undefined variable `{name}`"),
					span: expr.span,
				}),
			},

			ExprKind::Unary { op, expr: inner } => {
				let operand = self.lower_expr(inner)?;
				let ir_op = match op {
					UnaryOp::Neg => IrUnaryOp::Neg,
					UnaryOp::Not => IrUnaryOp::Not,
					UnaryOp::Move => return Ok(operand),
				};
				let dst = self.fresh_val();
				self.emit(Inst::Unary {
					dst,
					op: ir_op,
					operand,
				});
				Ok(dst)
			}

			ExprKind::Binary {
				lhs,
				op: BinaryOp::And,
				rhs,
			} => self.lower_short_circuit(lhs, rhs, true),

			ExprKind::Binary {
				lhs,
				op: BinaryOp::Or,
				rhs,
			} => self.lower_short_circuit(lhs, rhs, false),

			ExprKind::Binary { lhs, op, rhs } => {
				let l = self.lower_expr(lhs)?;
				let r = self.lower_expr(rhs)?;
				let dst = self.fresh_val();
				self.emit(Inst::Binary {
					dst,
					op: map_binop(*op),
					lhs: l,
					rhs: r,
				});
				Ok(dst)
			}

			ExprKind::Call { callee, args } => {
				let ExprKind::Ident(fn_name) = &callee.kind else {
					return Err(LowerError {
						message: "indirect calls are unsupported in Slice 1".into(),
						span: callee.span,
					});
				};
				let lowered_args = args
					.iter()
					.map(|arg| self.lower_expr(arg))
					.collect::<Result<Vec<_>, _>>()?;
				let dst = self.fresh_val();
				self.emit(Inst::Call {
					dst,
					callee: fn_name.clone(),
					args: lowered_args,
				});
				Ok(dst)
			}

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => self.lower_if(cond, then_branch, else_branch.as_deref()),

			ExprKind::Block(block) => {
				Ok(self.lower_block(block)?.unwrap_or_else(|| self.emit_const(tag::UNIT)))
			}

			_ => Err(LowerError {
				message: "unsupported expression in Slice 1".into(),
				span: expr.span,
			}),
		}
	}

	// --- Control-Flow Stubs (Next Step) ---

	fn lower_while(&mut self, cond: &Expr, body: &Block) -> Result<(), LowerError> {
		let cond_bb = self.new_block("while.cond");
		let body_bb = self.new_block("while.body");
		let exit_bb = self.new_block("while.exit");
		let (cond_id, body_id, exit_id) = (cond_bb.id(), body_bb.id(), exit_bb.id());

		self.seal_block(Terminator::Jump(cond_id));

		self.switch_to(cond_bb);
		let cond_val = self.lower_expr(cond)?;
		self.seal_block(Terminator::Branch {
			cond: cond_val,
			then_bb: body_id,
			else_bb: exit_id,
		});

		self.loops.push((cond_id, exit_id));
		self.switch_to(body_bb);
		self.lower_block(body)?;
		if !self.is_terminated() {
			self.seal_block(Terminator::Jump(cond_id));
		}
		self.loops.pop();

		self.switch_to(exit_bb);
		Ok(())
	}

	fn lower_if(
		&mut self,
		cond: &Expr,
		then_branch: &Block,
		else_branch: Option<&Expr>,
	) -> Result<ValueId, LowerError> {
		let cond_val = self.lower_expr(cond)?;
		let then_bb = self.new_block("if.then");
		let else_bb = self.new_block("if.else");
		let mut join_bb = self.new_block("if.join");
		let (then_id, else_id, join_id) = (then_bb.id(), else_bb.id(), join_bb.id());

		self.seal_block(Terminator::Branch {
			cond: cond_val,
			then_bb: then_id,
			else_bb: else_id,
		});

		let mut incoming = Vec::with_capacity(2);

		self.switch_to(then_bb);
		if let Some(then_val) = self.lower_block(then_branch)? {
			incoming.push((self.current_id(), then_val));
			self.seal_block(Terminator::Jump(join_id));
		}

		self.switch_to(else_bb);
		let else_val = match else_branch {
			Some(expr) => self.lower_expr(expr)?,
			None => self.emit_const(tag::UNIT),
		};
		if !self.is_terminated() {
			incoming.push((self.current_id(), else_val));
			self.seal_block(Terminator::Jump(join_id));
		}

		let dst = self.fresh_val();
		if incoming.is_empty() {
			join_bb.push_inst(Inst::ConstTagged {
				dst,
				bits: tag::UNIT,
			});
		} else {
			join_bb.push_phi(Phi { dst, incoming });
		}
		self.switch_to(join_bb);
		Ok(dst)
	}

	fn lower_short_circuit(
		&mut self,
		lhs: &Expr,
		rhs: &Expr,
		is_and: bool,
	) -> Result<ValueId, LowerError> {
		let lhs_val = self.lower_expr(lhs)?;
		let lhs_bb = self.current_id();

		let rhs_bb = self.new_block(if is_and { "and.rhs" } else { "or.rhs" });
		let mut join_bb = self.new_block(if is_and { "and.join" } else { "or.join" });
		let (rhs_id, join_id) = (rhs_bb.id(), join_bb.id());

		let (then_bb, else_bb) = if is_and {
			(rhs_id, join_id)
		} else {
			(join_id, rhs_id)
		};
		self.seal_block(Terminator::Branch {
			cond: lhs_val,
			then_bb,
			else_bb,
		});

		let mut incoming = vec![(lhs_bb, lhs_val)];

		self.switch_to(rhs_bb);
		let rhs_val = self.lower_expr(rhs)?;
		if !self.is_terminated() {
			incoming.push((self.current_id(), rhs_val));
			self.seal_block(Terminator::Jump(join_id));
		}

		let dst = self.fresh_val();
		join_bb.push_phi(Phi { dst, incoming });
		self.switch_to(join_bb);
		Ok(dst)
	}
}

fn map_binop(op: BinaryOp) -> IrBinOp {
	match op {
		BinaryOp::Add => IrBinOp::Add,
		BinaryOp::Sub => IrBinOp::Sub,
		BinaryOp::Mul => IrBinOp::Mul,
		BinaryOp::Div => IrBinOp::Div,
		BinaryOp::Mod => IrBinOp::Mod,
		BinaryOp::Eq => IrBinOp::Eq,
		BinaryOp::Neq => IrBinOp::Neq,
		BinaryOp::Lt => IrBinOp::Lt,
		BinaryOp::Lte => IrBinOp::Lte,
		BinaryOp::Gt => IrBinOp::Gt,
		BinaryOp::Gte => IrBinOp::Gte,
		BinaryOp::And | BinaryOp::Or => unreachable!("handled via short-circuit lowering"),
	}
}

fn compound_binop(op: AssignOp) -> IrBinOp {
	match op {
		AssignOp::AddAssign => IrBinOp::Add,
		AssignOp::SubAssign => IrBinOp::Sub,
		AssignOp::MulAssign => IrBinOp::Mul,
		AssignOp::DivAssign => IrBinOp::Div,
		AssignOp::Assign => unreachable!("direct assign has no binary op"),
	}
}