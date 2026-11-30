pub mod ast;
pub(crate) mod engine;
pub(crate) mod expression;
pub(crate) mod grammar;
pub(crate) mod lexer;

use lasso::Rodeo;
use std::sync::Arc;

use crate::diagnostics::{DiagBag, FileId, SourceBuffer};
use ast::{AstRepo, Program, Span};
use engine::Parser;

/// Output of single-file parsing: file ID, file-local AST arena, and top-level item list.
#[derive(Debug, Clone)]
pub struct ParsedUnit {
	pub file_id: FileId,
	pub ast: AstRepo,
	pub program: Program,
}

impl ParsedUnit {
	#[inline]
	pub const fn loc(&self, span: Span) -> (FileId, Span) {
		(self.file_id, span)
	}
}

/// Lexes and parses `buffer` into a self-contained [`ParsedUnit`].
pub fn parse_file(file_id: FileId, buffer: &SourceBuffer, diag: &mut DiagBag) -> ParsedUnit {
	let prev_file = diag.current_file();
	diag.set_current_file(file_id);

	let mut ast = AstRepo::new();
	let mut interner = Rodeo::new();
	let mut parser = Parser::from_source(buffer.as_str(), &mut ast, &mut interner, diag);
	let program = parser.parse_program();
	ast.attach_interner(Arc::new(interner));

	diag.set_current_file(prev_file);
	ParsedUnit {
		file_id,
		ast,
		program,
	}
}

/// Lexes and parses `buffer` using a shared program-wide [`Rodeo`].
/// Caller must call `unit.ast.attach_interner(Arc<Rodeo>)` once loading completes.
pub fn parse_file_shared(
	file_id: FileId,
	buffer: &SourceBuffer,
	interner: &mut Rodeo,
	diag: &mut DiagBag,
) -> ParsedUnit {
	let prev_file = diag.current_file();
	diag.set_current_file(file_id);

	let mut ast = AstRepo::new();
	let mut parser = Parser::from_source(buffer.as_str(), &mut ast, interner, diag);
	let program = parser.parse_program();

	diag.set_current_file(prev_file);
	ParsedUnit {
		file_id,
		ast,
		program,
	}
}
