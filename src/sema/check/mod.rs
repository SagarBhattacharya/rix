mod call;
mod expr;
mod patt;
mod stmt;
pub mod types;

use lasso::Rodeo;
use rustc_hash::FxHashMap;
use typed_index_collections::{TiVec, ti_vec};

use crate::diagnostics::{DiagBag, SemaError, SourceMap};
use crate::parser::frontend::ast::{
	AstRepo, ExprId, FnDecl, ItemKind, Param, PatternId, Program, Span, StmtId, Symbol, TypeAnn,
};
use crate::sema::collect::CollectedGraph;
use crate::sema::defs::{DefId, DefRegistry, EnumId, FnSigInfo, InterfaceId, ModuleScope};
use crate::sema::loader::module::{ModuleGraph, ModuleId};
use crate::sema::types::{TypeId, TypeKind, resolve_type_ann};
use types::{Callee, CheckedGraph, CheckedModule, ImplicitEnumCtor, TryKind, VarAccess};

#[derive(Debug, Clone, Copy)]
pub(super) enum LocalBinding {
	Immutable { ty: TypeId, span: Span },
	Mutable { ty: TypeId, span: Span },
	Poisoned,
}

pub(super) struct Checker<'a> {
	pub mod_id: ModuleId,
	pub interner: &'a Rodeo,
	pub sources: &'a SourceMap,
	pub ast: &'a AstRepo,
	pub scope: &'a ModuleScope,
	pub all_scopes: &'a TiVec<ModuleId, ModuleScope>,
	pub registry: &'a mut DefRegistry,
	pub expr_types: TiVec<ExprId, TypeId>,
	pub ident_access: TiVec<ExprId, Option<VarAccess>>,
	pub decl_access: TiVec<StmtId, Option<VarAccess>>,
	pub call_targets: TiVec<ExprId, Option<Callee>>,
	pub exhaustive_matches: TiVec<ExprId, bool>,
	pub enum_patterns: TiVec<PatternId, Option<EnumId>>,
	pub try_kinds: TiVec<ExprId, Option<TryKind>>,
	pub implicit_enum_ctors: TiVec<ExprId, Option<ImplicitEnumCtor>>,
	pub implicit_return_ctors: TiVec<ExprId, Option<ImplicitEnumCtor>>,
	pub errors: Vec<SemaError>,
	scopes: Vec<FxHashMap<Symbol, LocalBinding>>,
	pub self_ty: Option<TypeId>,
	pub current_ret_ty: TypeId,
	pub loop_depth: usize,
}

impl<'a> Checker<'a> {
	fn new(
		mod_id: ModuleId,
		interner: &'a Rodeo,
		sources: &'a SourceMap,
		ast: &'a AstRepo,
		scope: &'a ModuleScope,
		all_scopes: &'a TiVec<ModuleId, ModuleScope>,
		registry: &'a mut DefRegistry,
	) -> Self {
		let exprs = ast.expr_count();
		let stmts = ast.stmt_count();
		let patterns = ast.pattern_count();

		Self {
			mod_id,
			interner,
			sources,
			ast,
			scope,
			all_scopes,
			registry,
			expr_types: ti_vec![TypeId::UNKNOWN; exprs],
			ident_access: ti_vec![None; exprs],
			decl_access: ti_vec![None; stmts],
			call_targets: ti_vec![None; exprs],
			enum_patterns: ti_vec![None; patterns],
			exhaustive_matches: ti_vec![false; exprs],
			try_kinds: ti_vec![None; exprs],
			implicit_enum_ctors: ti_vec![None; exprs],
			implicit_return_ctors: ti_vec![None; exprs],
			errors: Vec::new(),
			scopes: vec![FxHashMap::default()],
			self_ty: None,
			current_ret_ty: TypeId::UNKNOWN,
			loop_depth: 0,
		}
	}

	fn run(mut self, program: &Program) -> (CheckedModule, Vec<SemaError>) {
		for &item_id in &program.items {
			match &self.ast[item_id].kind {
				ItemKind::Fn(decl) => {
					let Some(&fn_id) = self.scope.values.get(&decl.name) else {
						continue;
					};
					let def = self.registry.fn_def(fn_id);
					if def.meta.module != self.mod_id || def.meta.span != decl.span {
						continue;
					}
					let sig = def.info.clone();
					self.check_callable_body(decl, &sig, None);
				}
				ItemKind::Impl(impl_decl) => {
					let Some(impl_info) = self
						.registry
						.impl_blocks
						.iter()
						.find(|info| info.module == self.mod_id && info.span == impl_decl.span)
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
						self.check_callable_body(method, sig, self_ty);
					}
				}
				_ => {}
			}
		}

		let checked = CheckedModule {
			expr_types: self.expr_types,
			ident_access: self.ident_access,
			decl_access: self.decl_access,
			call_targets: self.call_targets,
			enum_patterns: self.enum_patterns,
			exhaustive_matches: self.exhaustive_matches,
			try_kinds: self.try_kinds,
			implicit_enum_ctors: self.implicit_enum_ctors,
			implicit_return_ctors: self.implicit_return_ctors,
		};
		(checked, self.errors)
	}

	pub(super) fn push_scope(&mut self) {
		self.scopes.push(FxHashMap::default());
	}

	pub(super) fn pop_scope(&mut self) {
		debug_assert!(self.scopes.len() > 1, "cannot pop root scope");
		self.scopes.pop();
	}

	pub(super) fn current_binding(&self, name: Symbol) -> Option<LocalBinding> {
		self
			.scopes
			.last()
			.and_then(|frame| frame.get(&name))
			.copied()
	}

	pub(super) fn bind(&mut self, name: Symbol, binding: LocalBinding) {
		if let Some(frame) = self.scopes.last_mut() {
			frame.insert(name, binding);
		}
	}

	pub(super) fn resolve(&self, name: Symbol) -> Option<LocalBinding> {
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
	pub(super) fn sym_name(&self, sym: Symbol) -> &'a str {
		self.interner.resolve(&sym)
	}

	#[inline]
	pub(super) fn ty_name(&self, id: TypeId) -> String {
		self.registry.types.display(id, self.interner)
	}

	#[inline]
	pub(super) fn record_ident_access(&mut self, expr_id: ExprId, access: VarAccess) {
		self.ident_access[expr_id] = Some(access);
	}

	pub(super) fn resolve_ann(&mut self, ann: &TypeAnn) -> TypeId {
		resolve_type_ann(
			self.interner,
			ann,
			&|sym| self.scope.lookup_nominal(sym),
			&mut self.registry.types,
			&mut self.errors,
		)
	}

	pub(super) fn find_interface_id_by_name(&self, sym: Symbol) -> Option<InterfaceId> {
		match self.scope.types.get(&sym).copied() {
			Some(DefId::Interface(id)) => Some(id),
			_ => None,
		}
	}

	fn check_callable_body(&mut self, decl: &FnDecl, sig: &FnSigInfo, self_ty: Option<TypeId>) {
		let prev_self = self.self_ty.replace(self_ty.unwrap_or(TypeId::UNKNOWN));
		let prev_ret = std::mem::replace(&mut self.current_ret_ty, sig.ret_type);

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
				self.errors.push(SemaError::DuplicateParam {
					name: self.sym_name(*name).to_string(),
					span: *span,
					first_defined: prev_span,
				});
				self.bind(*name, LocalBinding::Poisoned);
				explicit_idx += 1;
				continue;
			}

			let ty = sig
				.params
				.get(explicit_idx)
				.copied()
				.unwrap_or(TypeId::UNKNOWN);
			explicit_idx += 1;
			self.bind(*name, LocalBinding::Immutable { ty, span: *span });
		}

		let body_ty = self.check_block_expected(&decl.body, sig.ret_type);
		let can_fallthrough_unit = body_ty == TypeId::UNIT
			&& matches!(
				self.registry.types.kind(sig.ret_type),
				TypeKind::Option(inner) | TypeKind::Result { ok: inner, .. }
					if self.registry.is_assignable(inner, TypeId::UNIT)
			);

		if !self.registry.is_assignable(sig.ret_type, body_ty) && !can_fallthrough_unit {
			if let Some(tail) = decl.body.tail_expr {
				self.errors.push(SemaError::TypeMismatch {
					expected: self.ty_name(sig.ret_type),
					found: self.ty_name(body_ty),
					span: self.ast[tail].span,
				});
			} else {
				self.errors.push(SemaError::MissingReturn {
					expected: self.ty_name(sig.ret_type),
					span: decl.body.span,
				});
			}
		}

		self.pop_scope();
		self.current_ret_ty = prev_ret;
		self.self_ty = prev_self;
	}
}

pub fn check_graph(
	graph: &ModuleGraph,
	sources: &SourceMap,
	collected: CollectedGraph,
	diag: &mut DiagBag,
) -> CheckedGraph {
	let CollectedGraph {
		mut registry,
		scopes,
	} = collected;
	let mut modules = TiVec::with_capacity(graph.modules.len());

	for (idx, unit) in graph.modules.iter().enumerate() {
		let mod_id = ModuleId::from(idx);
		let checker = Checker::new(
			mod_id,
			&graph.interner,
			sources,
			&unit.parsed.ast,
			&scopes[mod_id],
			&scopes,
			&mut registry,
		);
		let (checked, errors) = checker.run(&unit.parsed.program);
		for err in errors {
			diag.emit_in(mod_id, err);
		}
		modules.push(checked);
	}

	CheckedGraph { registry, modules }
}
