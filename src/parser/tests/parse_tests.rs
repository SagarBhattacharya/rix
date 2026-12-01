use crate::diagnostics::DiagBag;
use crate::parser::engine::ParseContext;
use crate::parser::engine::recovery::{ITEM_RECOVERY, RecoveryMode, STMT_RECOVERY};
use crate::parser::frontend::ast::{AstRepo, Span, TypeAnnKind};
use crate::parser::frontend::lexer::Token;
use lasso::Rodeo;
use std::sync::Arc;
use crate::parser::components::TypeParser;

#[test]
fn with_offset_shifts_token_and_error_spans() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let parser = ParseContext::with_offset("fn @", 100, &mut ast, &mut interner, &mut diag);

	assert_eq!(parser.cursor.span(), Span::new(100, 102));
	assert_eq!(diag.items().len(), 1);
	assert_eq!(diag.items()[0].primary, Span::new(103, 104));
}

#[test]
fn recover_from_advances_past_stuck_token_and_stops_at_boundary() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source("123 junk fn ok() {}", &mut ast, &mut interner, &mut diag);

	parser.recover_from(0, ITEM_RECOVERY, RecoveryMode::ConsumeSemicolon);
	assert_eq!(parser.curr(), Token::Fn);

	// When already sitting on a recovery token at `start_pos`, guarantees +1 forward step.
	let stuck_pos = parser.cursor.position();
	parser.recover_from(stuck_pos, ITEM_RECOVERY, RecoveryMode::Preserve);
	assert_eq!(parser.curr(), Token::Ident);
}

#[test]
fn parses_delimited_lists_and_nested_type_annotations() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source("Map<Str, List<Int>>", &mut ast, &mut interner, &mut diag);
	let ty = TypeParser::parse_type_ann(&mut parser)
		.expect("expected valid type annotation");
	ast.attach_interner(Arc::new(interner));

	let TypeAnnKind::Named { name, args } = &ty.kind else {
		panic!("expected named type");
	};
	assert_eq!(ast.resolve(*name), "Map");
	assert_eq!(args.len(), 2);
	let TypeAnnKind::Named {
		name: list_name,
		args: list_args,
	} = &args[1].kind
	else {
		panic!("expected List type");
	};
	assert_eq!(ast.resolve(*list_name), "List");
	let TypeAnnKind::Named { name: int_name, .. } = &list_args[0].kind else {
		panic!("expected Int type");
	};
	assert_eq!(ast.resolve(*int_name), "Int");
}

#[test]
fn recovery_preserves_synchronization_tokens() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		"123 fn main() {}",
		&mut ast,
		&mut interner,
		&mut diag,
	);

	parser.advance_until(ITEM_RECOVERY, RecoveryMode::Preserve);

	assert_eq!(parser.curr(), Token::Fn);
}

#[test]
fn recovery_can_consume_semicolon() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		"123 ; fn main() {}",
		&mut ast,
		&mut interner,
		&mut diag,
	);

	parser.advance_until(STMT_RECOVERY, RecoveryMode::ConsumeSemicolon);

	assert_eq!(parser.curr(), Token::Fn);
}

#[test]
fn cursor_lookahead_does_not_consume_tokens_and_eof_is_stable() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser =
		ParseContext::from_source("fn main() {}", &mut ast, &mut interner, &mut diag);

	assert_eq!(parser.cursor.peek(0), Token::Fn);
	assert_eq!(parser.cursor.peek(1), Token::Ident);
	assert_eq!(parser.cursor.position(), 0);
	assert_eq!(parser.curr(), Token::Fn);

	parser.cursor.bump();

	assert_eq!(parser.curr(), Token::Ident);
	assert_eq!(parser.cursor.position(), 1);
	assert_eq!(parser.cursor.peek(usize::MAX), Token::Eof);

	for _ in 0..20 {
		parser.cursor.bump();
	}

	assert_eq!(parser.curr(), Token::Eof);
	parser.cursor.bump();
	assert_eq!(parser.curr(), Token::Eof);
}