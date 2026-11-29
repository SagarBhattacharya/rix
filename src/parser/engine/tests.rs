use std::sync::Arc;
use crate::diagnostics::DiagBag;
use crate::parser::ast::{AstRepo, Span, TypeAnnKind};
use crate::parser::engine::Parser;
use crate::parser::engine::recovery::ITEM_RECOVERY;
use crate::parser::lexer::{Token, TokenKind};
use enumset::enum_set;
use lasso::Rodeo;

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
	let mut interner = Rodeo::new();

	let parser = Parser::with_offset(
		"fn @", 100,
		&mut ast, &mut interner, &mut diag
	);

	assert_eq!(parser.span(), Span::new(100, 102));
	assert_eq!(diag.items().len(), 1);
	assert_eq!(diag.items()[0].primary, Span::new(103, 104));
}

#[test]
fn recover_from_advances_past_stuck_token_and_stops_at_boundary() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = Parser::from_source(
		"123 junk fn ok() {}",
		&mut ast, &mut interner, &mut diag
	);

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
	let mut interner = Rodeo::new();

	let mut parser = Parser::from_source("Map[Str, List[Int]]", &mut ast, &mut interner, &mut diag);
	let ty = parser
		.parse_type_ann()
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
