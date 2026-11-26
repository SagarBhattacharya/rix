use crate::backend::rix_ir::lower::LowerError;
use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::utils::Binding;
use crate::backend::rix_ir::{IrBinOp, IrUnaryOp, RixInstr, ValueId};
use crate::frontend::ast::{AssignOp, BinaryOp, ExprId, ExprKind, UnaryOp};
use rix_abi::{RuntimeFn, Tagged};

impl RixProcedureBuilder<'_> {
	pub fn lower_expr(
		&mut self,
		expr_id: ExprId
	) -> Result<ValueId, LowerError> {
		let expr = &self.ast[expr_id];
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
				let operand = self.lower_expr(*inner)?;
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
			}

			ExprKind::Binary { lhs, op, rhs } => match op {
				BinaryOp::And => self.lower_short_circuit(*lhs, *rhs, true),
				BinaryOp::Or => self.lower_short_circuit(*lhs, *rhs, false),
				BinaryOp::Add => {
					let lhs = self.lower_expr(*lhs)?;
					let rhs = self.lower_expr(*rhs)?;
					let dst = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst,
						func: RuntimeFn::Add,
						args: vec![lhs, rhs],
					});
					Ok(dst)
				}
				_ => {
					let lhs = self.lower_expr(*lhs)?;
					let rhs = self.lower_expr(*rhs)?;
					let dst = self.ids.next_value();

					self.emit(RixInstr::Binary {
						dst,
						lhs,
						rhs,
						op: map_binop(*op),
					});
					Ok(dst)
				}
			},

			ExprKind::Call { callee, args } => {
				let callee_node = &self.ast[*callee];
				let ExprKind::Ident(fn_name) = &callee_node.kind else {
					return Err(LowerError {
						message: "indirect calls are unsupported in Slice 1".into(),
						span: callee_node.span,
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
						.map(|&arg| self.lower_expr(arg))
						.collect::<Result<Vec<_>, _>>()?;

					let dst = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst,
						func: rtfn,
						args: lowered_args,
					});
					return Ok(dst);
				}

				let Some(&expected_arity) = self.collections.fn_arities.get(fn_name) else {
					return Err(LowerError {
						message: format!("undefined function `{fn_name}`"),
						span: callee_node.span,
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
					.map(|&arg| self.lower_expr(arg))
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
			} => self.lower_if(*cond, then_branch, *else_branch),

			ExprKind::StructInit { name, fields } => {
				let Some(info) = self.collections.struct_defs.get(name) else {
					return Err(LowerError {
						message: format!("undefined struct `{name}`"),
						span: expr.span,
					});
				};
				let (type_id, declared_fields) = (info.type_id, info.fields.clone());

				let mut seen = std::collections::HashSet::with_capacity(fields.len());
				let mut lowered_fields = Vec::with_capacity(fields.len());

				for field in fields {
					if !declared_fields.contains(&field.name) {
						return Err(LowerError {
							message: format!("struct `{name}` has no field `{}`", field.name),
							span: field.span,
						});
					}
					if !seen.insert(field.name.clone()) {
						return Err(LowerError {
							message: format!("field `{}` specified more than once", field.name),
							span: field.span,
						});
					}
					let val = self.lower_expr(field.value)?;
					lowered_fields.push((field.name.clone(), val));
				}

				if seen.len() != declared_fields.len() {
					let missing: Vec<&str> = declared_fields
						.iter()
						.filter(|f| !seen.contains(*f))
						.map(String::as_str)
						.collect();
					return Err(LowerError {
						message: format!("missing field(s) in `{name}` initializer: {}", missing.join(", ")),
						span: expr.span,
					});
				}

				let obj = self.ids.next_value();
				self.emit(RixInstr::StructNew {
					dst: obj,
					type_id,
					field_count: declared_fields.len() as u32,
				});

				for (field_name, val) in lowered_fields {
					let field_str_idx = self.intern_string(field_name);
					let unused = self.ids.next_value();
					self.emit(RixInstr::FieldSet {
						dst: unused,
						obj,
						field_str_idx,
						val,
					});
				}

				Ok(obj)
			}

			ExprKind::FieldAccess { object, field } => {
				let obj = self.lower_expr(*object)?;
				let field_str_idx = self.intern_string(field.clone());
				let dst = self.ids.next_value();
				self.emit(RixInstr::FieldGet {
					dst,
					obj,
					field_str_idx,
				});
				Ok(dst)
			}

			ExprKind::EnumInit {
				enum_name,
				variant,
				payload,
			} => self.lower_enum_init(enum_name, variant, payload, expr.span),

			ExprKind::Match { scrutinee, arms } =>
				self.lower_match(*scrutinee, arms, expr.span),

			_ => Err(LowerError {
				message: "unsupported expression in Slice 1".into(),
				span: expr.span,
			}),
		}
	}

	pub(super) fn lower_assign(
		&mut self,
		target_id: ExprId,
		op: AssignOp,
		value_id: ExprId,
	) -> Result<(), LowerError> {
		let target = &self.ast[target_id];
		match &target.kind {
			ExprKind::Ident(name) => {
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

				let rhs = self.lower_expr(value_id)?;
				let stored = if op == AssignOp::Assign {
					rhs
				} else {
					let prev = self.ids.next_value();
					self.emit(RixInstr::SlotLoad { dst: prev, slot });
					self.emit_compound_rhs(op, prev, rhs)
				};

				self.emit(RixInstr::SlotStore { slot, val: stored });
				Ok(())
			}

			ExprKind::FieldAccess { object, field } => {
				let obj = self.lower_expr(*object)?;
				let field_str_idx = self.intern_string(field.clone());
				let rhs = self.lower_expr(value_id)?;

				let stored = if op == AssignOp::Assign {
					rhs
				} else {
					let prev = self.ids.next_value();
					self.emit(RixInstr::FieldGet {
						dst: prev,
						obj,
						field_str_idx,
					});
					self.emit_compound_rhs(op, prev, rhs)
				};

				let dst = self.ids.next_value();
				self.emit(RixInstr::FieldSet {
					dst,
					obj,
					field_str_idx,
					val: stored,
				});
				Ok(())
			}

			_ => Err(LowerError {
				message: "unsupported assignment target in Slice 3".into(),
				span: target.span,
			}),
		}
	}

	fn emit_compound_rhs(
		&mut self,
		op: AssignOp,
		lhs: ValueId,
		rhs: ValueId
	) -> ValueId {
		let dst = self.ids.next_value();
		if op == AssignOp::AddAssign {
			self.emit(RixInstr::RuntimeCall {
				dst,
				func: RuntimeFn::Add,
				args: vec![lhs, rhs],
			});
		} else {
			self.emit(RixInstr::Binary {
				dst,
				lhs,
				rhs,
				op: compound_binop(op),
			});
		}
		dst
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