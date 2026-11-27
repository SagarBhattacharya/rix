pub mod check;
pub mod collect;

use crate::diag::{DiagBag, Diagnostic};
use crate::frontend::ParsedUnit;
use crate::frontend::ast::Span;
use check::types::CheckedModule;

pub fn analyze(parsed_unit: &ParsedUnit, diag: &mut DiagBag) -> CheckedModule {
	let (env, mut errors) = collect::collect_program(
		&parsed_unit.ast, 
		&parsed_unit.program
	);
	
	let (checked, check_errors) = check::check_program(
		&parsed_unit.ast, 
		&parsed_unit.program, 
		env
	);
	
	errors.extend(check_errors);

	for err in errors {
		let mut d = Diagnostic::error(err.message, err.primary);
		if let Some((note_span, note_msg)) = err.note {
			d = d.with_label(note_span, note_msg);
		}
		diag.push(d);
	}

	checked
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemaError {
	pub message: String,
	pub primary: Span,
	pub note: Option<(Span, String)>,
}

impl SemaError {
	pub fn new(message: impl Into<String>, primary: Span) -> Self {
		Self {
			message: message.into(),
			primary,
			note: None,
		}
	}

	pub fn with_note(
		message: impl Into<String>,
		primary: Span,
		note_span: Span,
		note_msg: impl Into<String>,
	) -> Self {
		Self {
			message: message.into(),
			primary,
			note: Some((note_span, note_msg.into())),
		}
	}
}