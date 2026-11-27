use enumset::enum_set;
use crate::errors::DiagBag;
use crate::frontend::ast::{AstRepo, Span};
use crate::frontend::lexer::{Token, TokenKind};
use crate::frontend::parser::engine::Parser;
use crate::frontend::parser::engine::recovery::{ITEM_RECOVERY, TokenSet};

#[test]
fn token_set_matches_exact_members() {
	let set = enum_set!(TokenKind::Fn | TokenKind::Semi | TokenKind::Eof);
	assert!(set.contains(TokenKind::Fn));
	assert!(set.contains(TokenKind::Semi));
	assert!(set.contains(TokenKind::Eof));
	assert!(!set.contains(TokenKind::Var));
	assert!(!set.contains(TokenKind::Ident));
}

#[test]
fn with_offset_shifts_token_and_error_spans() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let parser = Parser::with_offset("fn @", 100, &mut ast, &mut diag);
	assert_eq!(parser.span(), Span::new(100, 102));
	assert_eq!(diag.items().len(), 1);
	assert_eq!(diag.items()[0].primary, Span::new(103, 104));
}

#[test]
fn recover_from_advances_past_stuck_token_and_stops_at_boundary() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut parser = Parser::from_source("123 junk fn ok() {}", &mut ast, &mut diag);
	parser.recover_from(0, ITEM_RECOVERY, false);
	assert_eq!(parser.curr(), Token::Fn);

	// When already sitting on a recovery token at `start_pos`, guarantees +1 forward step.
	let stuck_pos = parser.pos;
	parser.recover_from(stuck_pos, ITEM_RECOVERY, false);
	assert_eq!(parser.curr(), Token::Ident);
}

#[test]
fn parses_delimited_lists_and_nested_type_annotations() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut parser = Parser::from_source("Map[Str, List[Int]]", &mut ast, &mut diag);
	let ty = parser.parse_type_ann().expect("expected valid type annotation");
	assert!(!diag.has_errors());
	assert_eq!(ast.resolve(ty.name), "Map");
	assert_eq!(ty.args.len(), 2);
	assert_eq!(ast.resolve(ty.args[1].name), "List");
	assert_eq!(ast.resolve(ty.args[1].args[0].name), "Int");
}