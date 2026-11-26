use crate::backend::rix_ir::lower::LowerError;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::utils::Binding;
use crate::backend::rix_ir::{IrBinOp, IrUnaryOp, RixInstr, ValueId};
use crate::frontend::ast::{AssignOp, BinaryOp, Expr, ExprKind, UnaryOp};
use rix_abi::{RuntimeFn, Tagged};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_expr(
		&mut self,
		expr: &Expr
	) -> Result<ValueId, LowerError> {
		match &expr.kind {
			ExprKind::Int(i) => Ok(self.emit_const(Tagged::tag_int(*i))),
			ExprKind::Bool(b) => Ok(self.emit_const(Tagged::tag_bool(*b))),
			ExprKind::Str(s) => {
				let str_idx = self.intern_string(s.clone());
				let dst = self.ids.next_value();
				self.emit(RixInstr::StrConst { dst, str_idx });
				Ok(dst)
			}

			ExprKind::Ident(name) => match self.scopes.resolve(name) {
				Some(Binding::Immutable(val)) => Ok(val),
				Some(Binding::Mutable(slot)) => {
					let dst = self.ids.next_value();
					self.emit(RixInstr::SlotLoad { dst, slot });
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
				let dst = self.ids.next_value();
				self.emit(RixInstr::Unary {
					dst,
					op: ir_op,
					operand,
				});
				Ok(dst)
			},

			ExprKind::Binary { lhs, op, rhs } => match op {
				BinaryOp::And => self.lower_short_circuit(lhs, rhs, true),
				BinaryOp::Or => self.lower_short_circuit(lhs, rhs, false),
				BinaryOp::Add => {
					let lhs = self.lower_expr(lhs)?;
					let rhs = self.lower_expr(rhs)?;
					let dst = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst,
						func: RuntimeFn::Add,
						args: vec![lhs, rhs],
					});
					Ok(dst)
				}
				_ => {
					let lhs = self.lower_expr(lhs)?;
					let rhs = self.lower_expr(rhs)?;
					let dst = self.ids.next_value();

					self.emit(RixInstr::Binary {
						dst, lhs, rhs,
						op: map_binop(*op)
					});
					Ok(dst)
				}
			},

			ExprKind::Call { callee, args } => {
				let ExprKind::Ident(fn_name) = &callee.kind else {
					return Err(LowerError {
						message: "indirect calls are unsupported in Slice 1".into(),
						span: callee.span,
					});
				};

				if let Some(rtfn) = RuntimeFn::from_builtin_name(fn_name) {
					if args.len() != rtfn.arity() {
						return Err(LowerError {
							message: format!(
								"built-in `{fn_name}` expects {} argument(s), found {}",
								rtfn.arity(),
								args.len()
							),
							span: expr.span,
						});
					}

					let lowered_args = args
						.iter()
						.map(|arg| self.lower_expr(arg))
						.collect::<Result<Vec<_>, _>>()?;

					let dst = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst,
						func: rtfn,
						args: lowered_args,
					});
					return Ok(dst);
				}

				let Some(&expected_arity) = self.fn_arities.get(fn_name) else {
					return Err(LowerError {
						message: format!("undefined function `{fn_name}`"),
						span: callee.span,
					});
				};

				if args.len() != expected_arity {
					return Err(LowerError {
						message: format!(
							"function `{fn_name}` expects {expected_arity} argument(s), found {}",
							args.len()
						),
						span: expr.span,
					});
				}

				let lowered_args = args
					.iter()
					.map(|arg| self.lower_expr(arg))
					.collect::<Result<Vec<_>, _>>()?;

				let dst = self.ids.next_value();
				self.emit(RixInstr::Call {
					dst,
					callee: fn_name.clone(),
					args: lowered_args,
				});
				Ok(dst)
			}

			ExprKind::Block(block) => {
				Ok(self
					.lower_block(block)?
					.unwrap_or_else(|| self.emit_const(Tagged::UNIT))
				)
			}

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => self.lower_if(cond, then_branch, else_branch.as_deref()),

			_ => Err(LowerError {
				message: "unsupported expression in Slice 1".into(),
				span: expr.span,
			}),
		}
	}

	pub(super) fn lower_assign(
		&mut self,
		target: &Expr,
		op: AssignOp,
		value: &Expr
	) -> Result<(), LowerError> {
		let ExprKind::Ident(name) = &target.kind else {
			return Err(LowerError {
				message: "only variable assignments are supported in Slice 1".into(),
				span: target.span,
			});
		};

		let slot = match self.scopes.resolve(name) {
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
			AssignOp::AddAssign => {
				let prev = self.ids.next_value();
				self.emit(RixInstr::SlotLoad { dst: prev, slot });

				let dst = self.ids.next_value();
				self.emit(RixInstr::RuntimeCall {
					dst,
					func: RuntimeFn::Add,
					args: vec![prev, rhs],
				});

				dst
			},
			_ => {
				let prev = self.ids.next_value();
				self.emit(RixInstr::SlotLoad { dst: prev, slot });

				let dst = self.ids.next_value();
				self.emit(RixInstr::Binary {
					dst, lhs: prev, rhs,
					op: compound_binop(op),
				});

				dst
			}
		};

		self.emit(RixInstr::SlotStore { slot, val: stored });
		Ok(())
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