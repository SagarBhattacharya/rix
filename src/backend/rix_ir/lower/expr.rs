use rix_abi::{InternalFn, IntrinsicMethod, Tagged};

use crate::backend::rix_ir::lower::proc::RixProcedureBuilder;
use crate::backend::rix_ir::utils::Binding;
use crate::backend::rix_ir::{IrBinOp, IrUnaryOp, RixInstr, RixTerm, ValueId};
use crate::parser::frontend::ast::{AssignOp, BinaryOp, EnumInitPayload, ExprId, ExprKind, Symbol, UnaryOp};
use crate::sema::check::types::{Callee, ImplicitEnumCtor};
use crate::sema::defs::{EnumId, StructId};
use crate::sema::types::{OPTION_ENUM_ID, RESULT_ENUM_ID, TypeId, TypeKind};

impl RixProcedureBuilder<'_> {
	pub(super) fn lower_expr(&mut self, expr_id: ExprId) -> ValueId {
		if let Some(ctor) = self.resolved.implicit_enum_ctors[expr_id] {
			return self.lower_implicit_enum_ctor(expr_id, ctor);
		}
		self.lower_expr_inner(expr_id)
	}

	fn lower_implicit_enum_ctor(&mut self, expr_id: ExprId, ctor: ImplicitEnumCtor) -> ValueId {
		let payload = match ctor {
			ImplicitEnumCtor::OptionSome | ImplicitEnumCtor::ResultOk => {
				vec![self.lower_expr_inner(expr_id)]
			}
			ImplicitEnumCtor::OptionNone => Vec::new(),
			ImplicitEnumCtor::ResultErr => {
				let ExprKind::Call { args, .. } = &self.ast[expr_id].kind else {
					unreachable!("implicit Err constructor must be a call")
				};
				args.iter().map(|&arg| self.lower_expr(arg)).collect()
			}
		};
		self.lower_implicit_enum_values(ctor, payload)
	}

	pub(super) fn lower_implicit_enum_values(
		&mut self,
		ctor: ImplicitEnumCtor,
		payload: Vec<ValueId>,
	) -> ValueId {
		let (enum_id, variant_idx) = match ctor {
			ImplicitEnumCtor::OptionSome => (OPTION_ENUM_ID, 0),
			ImplicitEnumCtor::OptionNone => (OPTION_ENUM_ID, 1),
			ImplicitEnumCtor::ResultOk => (RESULT_ENUM_ID, 0),
			ImplicitEnumCtor::ResultErr => (RESULT_ENUM_ID, 1),
		};
		self.lower_enum_values(enum_id, variant_idx, payload)
	}

	fn lower_expr_inner(&mut self, expr_id: ExprId) -> ValueId {
		let expr = &self.ast[expr_id];
		match &expr.kind {
			ExprKind::Int(i) => self.emit_const(Tagged::tag_int(*i)),
			ExprKind::Bool(b) => self.emit_const(Tagged::tag_bool(*b)),
			ExprKind::Str(s) => {
				let str_idx = self.intern_string(s.clone());
				let dst = self.ids.next_value();
				self.emit(RixInstr::StrConst { dst, str_idx });
				dst
			}

			ExprKind::Ident(name) => match self.scopes.resolve(*name).expect("ident validated by sema") {
				Binding::Immutable(val) => val,
				Binding::Mutable(slot) => {
					let dst = self.ids.next_value();
					self.emit(RixInstr::SlotLoad { dst, slot });
					dst
				}
			},

			ExprKind::Unary { op, expr: inner } => {
				let operand = self.lower_expr(*inner);
				let ir_op = match op {
					UnaryOp::Neg => IrUnaryOp::Neg,
					UnaryOp::Not => IrUnaryOp::Not,
					UnaryOp::Move => return operand,
				};
				let dst = self.ids.next_value();
				self.emit(RixInstr::Unary {
					dst,
					op: ir_op,
					operand,
				});
				dst
			}

			ExprKind::Binary { lhs, op, rhs } => match op {
				BinaryOp::And => self.lower_short_circuit(*lhs, *rhs, true),
				BinaryOp::Or => self.lower_short_circuit(*lhs, *rhs, false),
				BinaryOp::Add => {
					let is_int_add = self.resolved.type_of(*lhs) == TypeId::INT
						&& self.resolved.type_of(*rhs) == TypeId::INT;
					let lhs_val = self.lower_expr(*lhs);
					let rhs_val = self.lower_expr(*rhs);
					let dst = self.ids.next_value();

					if is_int_add {
						self.emit(RixInstr::Binary {
							dst,
							lhs: lhs_val,
							rhs: rhs_val,
							op: IrBinOp::Add,
						});
					} else {
						self.emit(RixInstr::RuntimeCall {
							dst,
							func: InternalFn::Add.into(),
							args: vec![lhs_val, rhs_val],
						});
					}
					dst
				}
				_ => {
					let lhs_val = self.lower_expr(*lhs);
					let rhs_val = self.lower_expr(*rhs);
					let dst = self.ids.next_value();
					self.emit(RixInstr::Binary {
						dst,
						lhs: lhs_val,
						rhs: rhs_val,
						op: map_binop(*op),
					});
					dst
				}
			},

			ExprKind::Call { args, .. } => {
				let lowered_args = self.lower_call_args(args);
				let dst = self.ids.next_value();

				match *self
					.resolved
					.callee_of(expr_id)
					.expect("call validated by sema")
				{
					Callee::Builtin(func) => {
						self.emit(RixInstr::RuntimeCall {
							dst,
							func: func.into(),
							args: lowered_args,
						});
					}
					Callee::UserFn(fn_id) => {
						let mangled = self.registry.fn_def(fn_id).info.mangled_name.clone();
						self.emit_direct_call(dst, mangled, lowered_args);
					}
					Callee::Method(_)
					| Callee::AssocFn { .. }
					| Callee::EnumVariantTuple { .. }
					| Callee::StaticMethod { .. }
					| Callee::InterfaceMethod { .. }
					| Callee::DuckMethod { .. } => {
						unreachable!("method callee cannot appear in direct Call")
					}
				}
				dst
			}

			ExprKind::PathCall {
				qualifier,
				member,
				args,
				..
			} => {
				match *self
					.resolved
					.callee_of(expr_id)
					.expect("path call validated by sema")
				{
					Callee::UserFn(fn_id) => {
						let mangled = self.registry.fn_def(fn_id).info.mangled_name.clone();
						let lowered_args = self.lower_call_args(args);
						let dst = self.ids.next_value();
						self.emit_direct_call(dst, mangled, lowered_args);
						dst
					}
					Callee::EnumVariantTuple { enum_id, variant } => {
						self.lower_enum_tuple_by_id(enum_id, variant, args)
					}
					Callee::AssocFn { target_ty, method } => {
						let mangled = self
							.registry
							.assoc_fns
							.get(&(target_ty, method))
							.expect("semantic analysis verified associated function")
							.sig
							.mangled_name
							.clone();
						let lowered_args = self.lower_call_args(args);
						let dst = self.ids.next_value();
						self.emit_direct_call(dst, mangled, lowered_args);
						dst
					}
					_ => {
						let payload = EnumInitPayload::Tuple(args.clone());
						self.lower_enum_init(expr_id, *qualifier, *member, &payload)
					}
				}
			}

			ExprKind::MethodCall { receiver, args, .. } => {
				let recv_val = self.lower_expr(*receiver);
				let mut call_args = Vec::with_capacity(args.len() + 1);
				call_args.push(recv_val);
				call_args.extend(self.lower_call_args(args));

				let dst = self.ids.next_value();
				match *self
					.resolved
					.callee_of(expr_id)
					.expect("method validated by sema")
				{
					Callee::Method(method) => {
						self.emit(RixInstr::RuntimeCall {
							dst,
							func: method.into(),
							args: call_args,
						});
					}
					Callee::UserFn(fn_id) => {
						let mangled = self.registry.fn_def(fn_id).info.mangled_name.clone();
						self.emit_direct_call(dst, mangled, call_args);
					}
					Callee::StaticMethod {
						target_ty,
						interface_id,
						method,
					} => {
						let mangled = match interface_id {
							Some(iface_id) => self
								.registry
								.impl_blocks
								.iter()
								.find(|imp| imp.target_ty == target_ty && imp.interface_id == Some(iface_id))
								.and_then(|imp| imp.methods.get(&method))
								.expect("semantic analysis verified interface impl method")
								.mangled_name
								.clone(),
							None => self
								.registry
								.inherent_methods
								.get(&(target_ty, method))
								.expect("semantic analysis verified inherent method")
								.sig
								.mangled_name
								.clone(),
						};
						self.emit_direct_call(dst, mangled, call_args);
					}
					Callee::InterfaceMethod {
						interface_id,
						slot_idx,
						..
					} => {
						let iface_arg = self.emit_const(Tagged(i64::from(interface_id.0)));
						let slot_arg = self.emit_const(Tagged(i64::from(slot_idx)));
						let fn_ptr = self.ids.next_value();
						self.emit(RixInstr::RuntimeCall {
							dst: fn_ptr,
							func: InternalFn::ItableLookup.into(),
							args: vec![recv_val, iface_arg, slot_arg],
						});
						self.emit(RixInstr::CallIndirect {
							dst,
							fn_ptr,
							args: call_args,
						});
					}
					Callee::DuckMethod { method } => {
						let method_str_idx = self.intern_symbol(method);
						let fn_ptr = self.ids.next_value();
						self.emit(RixInstr::DuckLookup {
							dst: fn_ptr,
							receiver: recv_val,
							method_str_idx,
						});
						self.emit(RixInstr::CallIndirect {
							dst,
							fn_ptr,
							args: call_args,
						});
					}
					Callee::Builtin(_) | Callee::AssocFn { .. } | Callee::EnumVariantTuple { .. } => {
						unreachable!("non-method callee cannot appear in MethodCall")
					}
				}
				dst
			}

			ExprKind::List(items) => {
				let lowered_items: Vec<ValueId> = items.iter().map(|&id| self.lower_expr(id)).collect();
				let cap_arg = self.emit_const(Tagged(lowered_items.len() as i64));
				let list_dst = self.ids.next_value();
				self.emit(RixInstr::RuntimeCall {
					dst: list_dst,
					func: InternalFn::ListNew.into(),
					args: vec![cap_arg],
				});

				for item_val in lowered_items {
					let unused = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst: unused,
						func: IntrinsicMethod::ListPush.into(),
						args: vec![list_dst, item_val],
					});
				}

				list_dst
			}

			ExprKind::Index { object, index } => {
				let obj = self.lower_expr(*object);
				let idx = self.lower_expr(*index);
				let dst = self.ids.next_value();
				self.emit(RixInstr::RuntimeCall {
					dst,
					func: InternalFn::ListGet.into(),
					args: vec![obj, idx],
				});
				dst
			}

			ExprKind::Block(block) => self
				.lower_block(block)
				.unwrap_or_else(|| self.emit_const(Tagged::UNIT)),

			ExprKind::If {
				cond,
				then_branch,
				else_branch,
			} => self.lower_if(*cond, then_branch, *else_branch),

			ExprKind::StructInit { fields, .. } => {
				let TypeKind::Struct(type_id) = self.registry.types.kind(self.inner_expr_type(expr_id))
				else {
					unreachable!("semantic analysis verified struct initializer type");
				};
				let field_count = self
					.registry
					.struct_def(StructId(type_id))
					.info
					.fields
					.len() as u32;

				let lowered_fields: Vec<(Symbol, ValueId)> = fields
					.iter()
					.map(|f| (f.name, self.lower_expr(f.value)))
					.collect();

				let obj = self.ids.next_value();
				self.emit(RixInstr::StructNew {
					dst: obj,
					type_id,
					field_count,
				});

				for (field_name, val) in lowered_fields {
					let field_str_idx = self.intern_symbol(field_name);
					let unused = self.ids.next_value();
					self.emit(RixInstr::FieldSet {
						dst: unused,
						obj,
						field_str_idx,
						val,
					});
				}

				obj
			}

			ExprKind::FieldAccess { object, field } => {
				let obj = self.lower_expr(*object);
				let field_str_idx = self.intern_symbol(*field);
				let dst = self.ids.next_value();
				self.emit(RixInstr::FieldGet {
					dst,
					obj,
					field_str_idx,
				});
				dst
			}

			ExprKind::EnumInit {
				enum_name,
				variant,
				payload,
				..
			} => self.lower_enum_init(expr_id, *enum_name, *variant, payload),

			ExprKind::Match { scrutinee, arms } => self.lower_match(expr_id, *scrutinee, arms),

			ExprKind::Try(inner) => self.lower_try(expr_id, *inner),

			ExprKind::Return(sub_expr) => {
				let val = match sub_expr {
					Some(e) => self.lower_expr(*e),
					None => {
						let unit = self.emit_const(Tagged::UNIT);
						match self.resolved.implicit_return_ctors[expr_id] {
							Some(ctor) => self.lower_implicit_enum_values(ctor, vec![unit]),
							None => unit,
						}
					}
				};
				self.seal_block(RixTerm::Return(val));
				ValueId::DUMMY
			}

			ExprKind::Break => {
				let target = self.loops.current().expect("break validated by sema");
				self.seal_block(RixTerm::Jump(target.break_bb));
				ValueId::DUMMY
			}

			ExprKind::Continue => {
				let target = self.loops.current().expect("continue validated by sema");
				self.seal_block(RixTerm::Jump(target.continue_bb));
				ValueId::DUMMY
			}

			_ => unreachable!("unsupported expression rejected during semantic analysis"),
		}
	}

	pub(super) fn inner_expr_type(&self, expr_id: ExprId) -> TypeId {
		let ty = self.resolved.type_of(expr_id);
		match (
			self.resolved.implicit_enum_ctors[expr_id],
			self.registry.types.kind(ty),
		) {
			(Some(ImplicitEnumCtor::OptionSome), TypeKind::Option(inner)) => inner,
			(Some(ImplicitEnumCtor::ResultOk), TypeKind::Result { ok, .. }) => ok,
			_ => ty,
		}
	}

	fn lower_enum_tuple_by_id(
		&mut self,
		enum_id: EnumId,
		variant: Symbol,
		args: &[ExprId],
	) -> ValueId {
		let variant_idx = match enum_id.0 {
			OPTION_ENUM_ID => match self.interner.resolve(&variant) {
				"Some" => 0,
				"None" => 1,
				other => unreachable!("invalid Option variant `{other}`"),
			},
			RESULT_ENUM_ID => match self.interner.resolve(&variant) {
				"Ok" => 0,
				"Err" => 1,
				other => unreachable!("invalid Result variant `{other}`"),
			},
			_ => {
				self
					.registry
					.enum_def(enum_id)
					.info
					.variants
					.get(&variant)
					.expect("semantic analysis verified enum variant")
					.variant_idx
			}
		};

		let slots = self.lower_call_args(args);
		self.lower_enum_values(enum_id.0, variant_idx, slots)
	}

	pub(super) fn lower_assign(&mut self, target_id: ExprId, op: AssignOp, value_id: ExprId) {
		let is_int_compound = op == AssignOp::AddAssign
			&& self.resolved.type_of(target_id) == TypeId::INT
			&& self.resolved.type_of(value_id) == TypeId::INT;

		let target = &self.ast[target_id];
		match &target.kind {
			ExprKind::Ident(name) => {
				let Binding::Mutable(slot) = self
					.scopes
					.resolve(*name)
					.expect("lvalue validated by sema")
				else {
					unreachable!("immutability validated by sema");
				};

				let rhs = self.lower_expr(value_id);
				let stored = if op == AssignOp::Assign {
					rhs
				} else {
					let prev = self.ids.next_value();
					self.emit(RixInstr::SlotLoad { dst: prev, slot });
					self.emit_compound_rhs(op, prev, rhs, is_int_compound)
				};

				self.emit(RixInstr::SlotStore { slot, val: stored });
			}

			ExprKind::FieldAccess { object, field } => {
				let obj = self.lower_expr(*object);
				let field_str_idx = self.intern_symbol(*field);
				let rhs = self.lower_expr(value_id);

				let stored = if op == AssignOp::Assign {
					rhs
				} else {
					let prev = self.ids.next_value();
					self.emit(RixInstr::FieldGet {
						dst: prev,
						obj,
						field_str_idx,
					});
					self.emit_compound_rhs(op, prev, rhs, is_int_compound)
				};

				let dst = self.ids.next_value();
				self.emit(RixInstr::FieldSet {
					dst,
					obj,
					field_str_idx,
					val: stored,
				});
			}

			ExprKind::Index { object, index } => {
				let obj = self.lower_expr(*object);
				let idx = self.lower_expr(*index);
				let rhs = self.lower_expr(value_id);

				let stored = if op == AssignOp::Assign {
					rhs
				} else {
					let prev = self.ids.next_value();
					self.emit(RixInstr::RuntimeCall {
						dst: prev,
						func: InternalFn::ListGet.into(),
						args: vec![obj, idx],
					});
					self.emit_compound_rhs(op, prev, rhs, is_int_compound)
				};

				let dst = self.ids.next_value();
				self.emit(RixInstr::RuntimeCall {
					dst,
					func: InternalFn::ListSet.into(),
					args: vec![obj, idx, stored],
				});
			}

			_ => unreachable!("unsupported assignment target rejected during semantic analysis"),
		}
	}

	fn lower_call_args(&mut self, args: &[ExprId]) -> Vec<ValueId> {
		args.iter().map(|&arg| self.lower_expr(arg)).collect()
	}

	fn emit_direct_call(&mut self, dst: ValueId, callee: String, args: Vec<ValueId>) {
		self.emit(RixInstr::Call { dst, callee, args });
	}

	fn emit_compound_rhs(
		&mut self,
		op: AssignOp,
		lhs: ValueId,
		rhs: ValueId,
		is_int_add: bool,
	) -> ValueId {
		let dst = self.ids.next_value();
		if op == AssignOp::AddAssign && !is_int_add {
			self.emit(RixInstr::RuntimeCall {
				dst,
				func: InternalFn::Add.into(),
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
