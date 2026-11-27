pub mod tables;
pub mod types;
mod collect;
mod check;

use crate::diag::{DiagBag, Diagnostic};
use crate::frontend::ast::{AstRepo, Program};
use tables::ResolvedModule;

pub fn analyze(ast: &AstRepo, program: &Program, diag: &mut DiagBag) -> ResolvedModule {
	let mut resolved = ResolvedModule::new(ast);
	let mut errors = Vec::new();

	collect::collect_top_level(ast, program, &mut resolved, &mut errors);
	check::check_program(ast, program, &mut resolved, &mut errors);

	for err in errors {
		let mut d = Diagnostic::error(err.message, err.primary);
		if let Some((note_span, note_msg)) = err.note {
			d = d.with_label(note_span, note_msg);
		}
		diag.push(d);
	}

	resolved
}