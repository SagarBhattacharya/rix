pub mod ast;
pub(crate) mod engine;
pub(crate) mod expression;
pub(crate) mod grammar;
pub(crate) mod lexer;

use crate::diagnostics::{DiagBag, FileId, SourceBuffer};
use ast::{AstRepo, Program};
use engine::Parser;

/// Output of single-file parsing: file-local AST arena plus top-level item list.
#[derive(Debug, Clone)]
pub struct ParsedUnit {
	pub ast: AstRepo,
	pub program: Program,
}

/// Lexes and parses `buffer` tagged with `file_id`, recording syntax diagnostics in `diag`.
pub fn parse_file(file_id: FileId, buffer: &SourceBuffer, diag: &mut DiagBag) -> ParsedUnit {
	let prev_file = diag.current_file();
	diag.set_current_file(file_id);

	let mut ast = AstRepo::new();
	let mut parser = Parser::from_source(buffer.as_str(), &mut ast, diag);
	let program = parser.parse_program();

	diag.set_current_file(prev_file);
	ParsedUnit { ast, program }
}