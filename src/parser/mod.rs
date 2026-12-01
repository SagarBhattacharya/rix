use crate::diagnostics::{DiagBag, FileId, SourceBuffer};
use crate::parser::components::ItemParser;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{AstRepo, Program, Span};
use crate::parser::frontend::lexer::Token;
use lasso::Rodeo;
use std::sync::Arc;

pub mod frontend;
pub mod components;
pub mod engine;

#[cfg(test)]
mod tests;

/// Output of single-file parsing: file ID,
/// file-local AST arena, and top-level item list.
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

pub struct Parser;

impl Parser {
	pub fn parse(
		file_id: FileId,
		buffer: &SourceBuffer,
		interner: &mut Rodeo,
		diag: &mut DiagBag,
	) -> ParsedUnit {
		let prev_file = diag.current_file();
		diag.set_current_file(file_id);

		let mut ast = AstRepo::new();
		let mut parser = ParseContext::from_source(
			buffer.as_str(),
			&mut ast,
			interner,
			diag
		);

		let mut items = Vec::new();
		while !parser.at(Token::Eof) {
			items.push(ItemParser::parse(&mut parser));
		}
		let program = Program { items };

		diag.set_current_file(prev_file);
		ParsedUnit { file_id, ast, program }
	}

	pub fn parse_single(
		file_id: FileId,
		buffer: &SourceBuffer,
		diag: &mut DiagBag,
	) -> ParsedUnit {
		let mut interner = Rodeo::new();
		let mut unit = Self::parse(file_id, buffer, &mut interner, diag);
		unit.ast.attach_interner(Arc::new(interner));
		unit
	}
}