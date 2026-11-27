mod decls;
mod impls;
pub mod types;
pub mod syms;

use rustc_hash::FxHashMap;

use crate::frontend::ast::{AstRepo, ItemKind, Param, Program, Span, Symbol, TypeAnn};
use syms::SymbolEnv;
use crate::frontend::semantic::collect::types::{resolve_type_ann, NominalKind, TypeId};
use crate::frontend::semantic::SemaError;

#[derive(Clone, Copy)]
pub(super) enum DeclaredType {
	Struct(u32, Span),
	Enum(u16, Span),
	Interface(u32, Span),
}

pub(super) struct Collector<'a> {
	pub ast: &'a AstRepo,
	pub env: SymbolEnv,
	pub type_names: FxHashMap<Symbol, DeclaredType>,
	pub errors: Vec<SemaError>,
}

impl<'a> Collector<'a> {
	fn new(ast: &'a AstRepo) -> Self {
		Self {
			ast,
			env: SymbolEnv::new(),
			type_names: FxHashMap::default(),
			errors: Vec::new(),
		}
	}

	fn run(mut self, program: &Program) -> (SymbolEnv, Vec<SemaError>) {
		// Pass 1: Pre-register nominal type names (structs, enums, interfaces) so fields and
		// signatures can reference forward-declared or mutually recursive types.
		self.preregister_nominal_types(program);

		// Pass 2: Register struct fields, enum variants, interface method signatures, and free fns.
		for &item_id in &program.items {
			match &self.ast[item_id].kind {
				ItemKind::Struct(decl) => {
					if let Some(&DeclaredType::Struct(type_id, span)) = self.type_names.get(&decl.name)
						&& span == decl.span
					{
						self.register_struct(decl, type_id);
					}
				}
				ItemKind::Enum(decl) => {
					if let Some(&DeclaredType::Enum(enum_id, span)) = self.type_names.get(&decl.name)
						&& span == decl.span
					{
						self.register_enum(decl, enum_id);
					}
				}
				ItemKind::Interface(decl) => {
					if let Some(&DeclaredType::Interface(interface_id, span)) =
						self.type_names.get(&decl.name)
						&& span == decl.span
					{
						self.register_interface(decl, interface_id);
					}
				}
				ItemKind::Fn(decl) => {
					self.register_fn(decl);
				}
				ItemKind::Impl(_) | ItemKind::Error => {}
			}
		}

		// Pass 3: Validate inherent and `impl Interface for TargetType` blocks.
		let mut seen_impls: FxHashMap<(Symbol, Symbol), Span> = FxHashMap::default();
		for &item_id in &program.items {
			if let ItemKind::Impl(decl) = &self.ast[item_id].kind {
				self.register_impl(decl, &mut seen_impls);
			}
		}

		self.verify_entry_point();
		(self.env, self.errors)
	}

	fn verify_entry_point(&mut self) {
		let main_sig = self
			.ast
			.lookup("main")
			.and_then(|sym| self.env.fn_sigs.get(&sym));

		match main_sig {
			Some(sig) if sig.params.is_empty() => {}
			Some(sig) => {
				self.errors.push(SemaError::new(
					format!("`main` must take 0 arguments, found {}", sig.params.len()),
					sig.span,
				));
			}
			None => {
				self.errors.push(SemaError::new(
					"missing entry point `fn main()`",
					Span::default(),
				));
			}
		}
	}

	#[inline]
	pub(super) fn sym_name(&self, sym: Symbol) -> &'a str {
		self.ast.resolve(sym)
	}

	#[inline]
	pub(super) fn ty_name(&self, id: TypeId) -> String {
		self.env.types.display(id, self.ast)
	}

	pub(super) fn resolve_ann(&mut self, ann: &TypeAnn) -> TypeId {
		let type_names = &self.type_names;
		resolve_type_ann(
			self.ast,
			ann,
			&|sym| {
				type_names.get(&sym).map(|&decl| match decl {
					DeclaredType::Struct(id, _) => NominalKind::Struct(id),
					DeclaredType::Enum(id, _) => NominalKind::Enum(id),
					DeclaredType::Interface(id, _) => NominalKind::Interface(id),
				})
			},
			&mut self.env.types,
			&mut self.errors,
		)
	}

	pub(super) fn collect_method_params(&mut self, raw_params: &[Param]) -> (bool, Vec<TypeId>) {
		let mut has_self = false;
		let mut params = Vec::with_capacity(raw_params.len());

		for (idx, param) in raw_params.iter().enumerate() {
			match param {
				Param::SelfParam { span } => {
					if idx == 0 {
						has_self = true;
					} else {
						self.errors.push(SemaError::new(
							"`self` must be the first parameter of a method",
							*span,
						));
					}
				}
				Param::Named { type_ann, .. } => {
					let ty = type_ann
						.as_ref()
						.map_or(TypeId::UNKNOWN, |ann| self.resolve_ann(ann));
					params.push(ty);
				}
			}
		}

		(has_self, params)
	}
}

pub(in crate::frontend::semantic) fn collect_program(
	ast: &AstRepo,
	program: &Program,
) -> (SymbolEnv, Vec<SemaError>) {
	Collector::new(ast).run(program)
}