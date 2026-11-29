use crate::diagnostics::DiagBag;
use crate::frontend::ast::{AstRepo, Program};
use crate::frontend::parser::engine::Parser;

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod semantic;

/// Output of the parsing stage: interned AST arena plus top-level item list.
#[derive(Debug, Clone)]
pub struct ParsedUnit {
	pub ast: AstRepo,
	pub program: Program,
}

/// Lexes and parses `src` into a [`ParsedUnit`], recording syntax diagnostics in `diag`.
pub fn parse_source(src: &str, diag: &mut DiagBag) -> ParsedUnit {
	let mut ast = AstRepo::new();
	let mut parser = Parser::from_source(src, &mut ast, diag);
	let program = parser.parse_program();
	ParsedUnit { ast, program }
}
