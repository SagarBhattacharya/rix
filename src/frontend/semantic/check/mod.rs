mod stmt;
mod expr;
mod patt;

use std::collections::HashMap;
use crate::frontend::ast::{AstRepo, FnDecl, ItemKind, Param, Program, Span, Symbol, TypeAnn};
use crate::frontend::semantic::tables::{FnSigInfo, ResolvedModule, SemaError, VarAccess};
use crate::frontend::semantic::types::TypeId;

#[derive(Debug, Clone, Copy)]
pub(super) enum LocalBinding {
	Immutable { ty: TypeId, span: Span },
	Mutable { ty: TypeId, span: Span },
	Poisoned,
}

pub(super) struct CheckCtx<'a> {
	pub ast: &'a AstRepo,
	pub resolved: &'a mut ResolvedModule,
	pub errors: &'a mut Vec<SemaError>,
	scopes: Vec<HashMap<Symbol, LocalBinding>>,
	pub self_ty: Option<TypeId>,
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
			self_ty: None,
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

	pub fn current_binding(&self, name: Symbol) -> Option<LocalBinding> {
		self.scopes.last().and_then(|frame| frame.get(&name)).copied()
	}

	pub fn bind(&mut self, name: Symbol, binding: LocalBinding) {
		if let Some(frame) = self.scopes.last_mut() {
			frame.insert(name, binding);
		}
	}

	pub fn resolve(&self, name: Symbol) -> Option<LocalBinding> {
		if let Some(found) = self
			.scopes
			.iter()
			.rev()
			.find_map(|frame| frame.get(&name).copied())
		{
			return Some(found);
		}
		if self.sym_name(name) == "self"
			&& let Some(ty) = self.self_ty
		{
			return Some(LocalBinding::Immutable {
				ty,
				span: Span::default(),
			});
		}
		None
	}

	#[inline]
	pub fn sym_name(&self, sym: Symbol) -> &'a str {
		self.ast.resolve(sym)
	}

	#[inline]
	pub fn ty_name(&self, id: TypeId) -> String {
		self.resolved.types.display(id, self.ast)
	}

	pub fn resolve_type_ann(&mut self, ann: &TypeAnn) -> TypeId {
		match self.sym_name(ann.name) {
			"Int" => {
				self.reject_type_args(ann);
				TypeId::INT
			}
			"Float" => {
				self.reject_type_args(ann);
				TypeId::FLOAT
			}
			"Bool" => {
				self.reject_type_args(ann);
				TypeId::BOOL
			}
			"Str" => {
				self.reject_type_args(ann);
				TypeId::STR
			}
			"Unit" => {
				self.reject_type_args(ann);
				TypeId::UNIT
			}
			"List" => {
				if ann.args.len() != 1 {
					self.errors.push(SemaError::new(
						format!("`List` expects 1 type argument, found {}", ann.args.len()),
						ann.span,
					));
					return self.resolved.types.intern_list(TypeId::UNKNOWN);
				}
				let inner = self.resolve_type_ann(&ann.args[0]);
				self.resolved.types.intern_list(inner)
			}
			other => {
				if let Some(info) = self.resolved.struct_defs.get(&ann.name) {
					let id = info.type_id;
					self.reject_type_args(ann);
					self.resolved.types.intern_struct(id, ann.name)
				} else if let Some(info) = self.resolved.enum_defs.get(&ann.name) {
					let id = info.enum_id;
					self.reject_type_args(ann);
					self.resolved.types.intern_enum(id, ann.name)
				} else if let Some(info) = self.resolved.interface_defs.get(&ann.name) {
					let id = info.interface_id;
					self.reject_type_args(ann);
					self.resolved.types.intern_interface(id, ann.name)
				} else {
					self.errors.push(SemaError::new(
						format!("unknown type `{other}`"),
						ann.span,
					));
					TypeId::UNKNOWN
				}
			}
		}
	}

	fn reject_type_args(&mut self, ann: &TypeAnn) {
		if !ann.args.is_empty() {
			self.errors.push(SemaError::new(
				format!("type `{}` does not take type arguments", self.sym_name(ann.name)),
				ann.span,
			));
		}
	}

	#[inline]
	pub fn record_ident_access(&mut self, expr_id: crate::frontend::ast::ExprId, access: VarAccess) {
		self.resolved.ident_access[expr_id.index()] = Some(access);
	}

	fn check_callable_body(&mut self, decl: &FnDecl, sig: &FnSigInfo, self_ty: Option<TypeId>) {
		let prev_self = self.self_ty.replace(self_ty.unwrap_or(TypeId::UNKNOWN));
		if self_ty.is_none() {
			self.self_ty = None;
		}

		self.push_scope();
		let mut explicit_idx = 0usize;
		for param in &decl.params {
			let Param::Named { name, span, .. } = param else {
				continue;
			};

			if let Some(prev) = self.current_binding(*name) {
				let prev_span = match prev {
					LocalBinding::Immutable { span, .. } | LocalBinding::Mutable { span, .. } => span,
					LocalBinding::Poisoned => *span,
				};
				self.errors.push(SemaError::with_note(
					format!("duplicate parameter `{}`", self.sym_name(*name)),
					*span,
					prev_span,
					"first declared here",
				));
				self.bind(*name, LocalBinding::Poisoned);
				explicit_idx += 1;
				continue;
			}

			let ty = sig.params.get(explicit_idx).copied().unwrap_or(TypeId::UNKNOWN);
			explicit_idx += 1;
			self.bind(*name, LocalBinding::Immutable { ty, span: *span });
		}

		self.check_block(&decl.body);
		self.pop_scope();
		self.self_ty = prev_self;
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
		match &ast[item_id].kind {
			ItemKind::Fn(decl) => {
				let Some(sig) = ctx.resolved.fn_sigs.get(&decl.name).cloned() else {
					continue;
				};
				if sig.span != decl.span {
					continue;
				}
				ctx.check_callable_body(decl, &sig, None);
			}
			ItemKind::Impl(impl_decl) => {
				let Some(impl_info) = ctx
					.resolved
					.impl_blocks
					.iter()
					.find(|info| info.span == impl_decl.span)
					.cloned()
				else {
					continue;
				};

				for method in &impl_decl.methods {
					let Some(sig) = impl_info.methods.get(&method.name) else {
						continue;
					};
					if sig.span != method.span {
						continue;
					}
					let has_self = matches!(method.params.first(), Some(Param::SelfParam { .. }));
					let self_ty = has_self.then_some(impl_info.target_ty);
					ctx.check_callable_body(method, sig, self_ty);
				}
			}
			_ => {}
		}
	}
}