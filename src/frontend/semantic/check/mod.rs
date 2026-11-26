mod stmt;
mod expr;
mod patt;

use std::collections::HashMap;
use crate::frontend::ast::{AstRepo, ItemKind, Param, Program, Span, TypeAnn};
use crate::frontend::semantic::tables::{ResolvedModule, RixType, SemaError, VarAccess};

#[derive(Debug, Clone)]
pub(super) enum LocalBinding {
	Immutable { ty: RixType, span: Span },
	Mutable { ty: RixType, span: Span },
	Poisoned,
}

pub(super) struct CheckCtx<'a> {
	pub ast: &'a AstRepo,
	pub resolved: &'a mut ResolvedModule,
	pub errors: &'a mut Vec<SemaError>,
	scopes: Vec<HashMap<String, LocalBinding>>,
	pub loop_depth: usize,
}

impl<'a> CheckCtx<'a> {
	pub fn new(
		ast: &'a AstRepo,
		resolved: &'a mut ResolvedModule,
		errors: &'a mut Vec<SemaError>,
	) -> Self {
		Self {
			ast,
			resolved,
			errors,
			scopes: vec![HashMap::new()],
			loop_depth: 0,
		}
	}

	pub fn push_scope(&mut self) {
		self.scopes.push(HashMap::new());
	}

	pub fn pop_scope(&mut self) {
		debug_assert!(self.scopes.len() > 1, "cannot pop root scope");
		self.scopes.pop();
	}

	pub fn current_binding(&self, name: &str) -> Option<&LocalBinding> {
		self.scopes.last().and_then(|frame| frame.get(name))
	}

	pub fn bind(&mut self, name: String, binding: LocalBinding) {
		if let Some(frame) = self.scopes.last_mut() {
			frame.insert(name, binding);
		}
	}

	pub fn resolve(&self, name: &str) -> Option<&LocalBinding> {
		self.scopes
			.iter()
			.rev()
			.find_map(|frame| frame.get(name))
	}

	pub fn resolve_type_ann(&mut self, ann: &TypeAnn) -> RixType {
		match ann.name.as_str() {
			"Int" => {
				self.reject_type_args(ann);
				RixType::Int
			}
			"Float" => {
				self.reject_type_args(ann);
				RixType::Float
			}
			"Bool" => {
				self.reject_type_args(ann);
				RixType::Bool
			}
			"Str" => {
				self.reject_type_args(ann);
				RixType::Str
			}
			"Unit" => {
				self.reject_type_args(ann);
				RixType::Unit
			}
			"List" => {
				if ann.args.len() != 1 {
					self.errors.push(SemaError::new(
						format!("`List` expects 1 type argument, found {}", ann.args.len()),
						ann.span,
					));
					return RixType::List(Box::new(RixType::Unknown));
				}
				let inner = self.resolve_type_ann(&ann.args[0]);
				RixType::List(Box::new(inner))
			}
			other => {
				if let Some(info) = self.resolved.struct_defs.get(other) {
					let id = info.type_id;
					self.reject_type_args(ann);
					RixType::Struct(id)
				} else if let Some(info) = self.resolved.enum_defs.get(other) {
					let id = info.enum_id;
					self.reject_type_args(ann);
					RixType::Enum(id)
				} else {
					self.errors.push(SemaError::new(
						format!("unknown type `{other}`"),
						ann.span,
					));
					RixType::Unknown
				}
			}
		}
	}

	fn reject_type_args(&mut self, ann: &TypeAnn) {
		if !ann.args.is_empty() {
			self.errors.push(SemaError::new(
				format!("type `{}` does not take type arguments", ann.name),
				ann.span,
			));
		}
	}

	#[inline]
	pub fn record_ident_access(&mut self, expr_id: crate::frontend::ast::ExprId, access: VarAccess) {
		self.resolved.ident_access[expr_id.index()] = Some(access);
	}
}

pub(in crate::frontend::semantic) fn check_program(
	ast: &AstRepo,
	program: &Program,
	resolved: &mut ResolvedModule,
	errors: &mut Vec<SemaError>,
) {
	let mut ctx = CheckCtx::new(ast, resolved, errors);

	for &item_id in &program.items {
		let ItemKind::Fn(decl) = &ast[item_id].kind else {
			continue;
		};

		// Skip duplicate/builtin-colliding functions already rejected in `collect`.
		let Some(sig) = ctx.resolved.fn_sigs.get(&decl.name).cloned() else {
			continue;
		};
		if sig.span != decl.span {
			continue;
		}

		ctx.push_scope();
		for (idx, param) in decl.params.iter().enumerate() {
			let Param::Named { name, span, .. } = param else {
				continue;
			};

			if let Some(prev) = ctx.current_binding(name) {
				let prev_span = match prev {
					LocalBinding::Immutable { span, .. } | LocalBinding::Mutable { span, .. } => *span,
					LocalBinding::Poisoned => *span,
				};
				ctx.errors.push(SemaError::with_note(
					format!("duplicate parameter `{name}`"),
					*span,
					prev_span,
					"first declared here",
				));
				ctx.bind(name.clone(), LocalBinding::Poisoned);
				continue;
			}

			let ty = sig.params.get(idx).cloned().unwrap_or(RixType::Unknown);
			ctx.bind(
				name.clone(),
				LocalBinding::Immutable { ty, span: *span },
			);
		}

		ctx.check_block(&decl.body);
		ctx.pop_scope();
	}
}