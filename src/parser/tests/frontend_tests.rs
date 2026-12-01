use crate::parser::frontend::lexer::Token;
use logos::Logos;
use std::ops::Range;

fn lex_kinds(src: &str) -> Vec<Result<Token, ()>> {
	Token::lexer(src).collect()
}

fn lex_spanned(src: &str) -> Vec<(Result<Token, ()>, &str, Range<usize>)> {
	Token::lexer(src)
		.spanned()
		.map(|(tok, span)| (tok, &src[span.clone()], span))
		.collect()
}

#[test]
fn lexes_keywords_and_identifier_boundaries() {
	let src = r"
		var final fn struct enum
		interface impl self move
		if else while for in
		break continue return
		match true false _ throws
	";
	assert_eq!(
		lex_kinds(src),
		vec![
			Ok(Token::Var),
			Ok(Token::Final),
			Ok(Token::Fn),
			Ok(Token::Struct),
			Ok(Token::Enum),
			Ok(Token::Interface),
			Ok(Token::Impl),
			Ok(Token::SelfLower),
			Ok(Token::Move),
			Ok(Token::If),
			Ok(Token::Else),
			Ok(Token::While),
			Ok(Token::For),
			Ok(Token::In),
			Ok(Token::Break),
			Ok(Token::Continue),
			Ok(Token::Return),
			Ok(Token::Match),
			Ok(Token::True),
			Ok(Token::False),
			Ok(Token::Underscore),
			Ok(Token::Throws)
		]
	);

	// Prefixed/suffixed words must remain
	// identifiers, not keywords or wildcard
	let idents = "varName final_val _unused self2 in_out trueish";
	assert_eq!(lex_kinds(idents), vec![Ok(Token::Ident); 6]);
}

#[test]
fn lexes_numbers_and_separate_unary_minus() {
	let tokens = lex_spanned("0 42 3.14 -7");
	assert_eq!(
		tokens,
		vec![
			(Ok(Token::Int(0)), "0", 0..1),
			(Ok(Token::Int(42)), "42", 2..4),
			(Ok(Token::Float(3.14)), "3.14", 5..9),
			(Ok(Token::Minus), "-", 10..11),
			(Ok(Token::Int(7)), "7", 11..12),
		]
	);
}

#[test]
fn lexes_multi_char_operators_and_delimiters() {
	let src = r"
		( ) { } [ ] , :: : ; .. .
		-> => ? = += -= *= /= ==
		!= <= < >= > && ||
		! + - * / %
	";
	assert_eq!(
		lex_kinds(src),
		vec![
			Ok(Token::LParen),
			Ok(Token::RParen),
			Ok(Token::LBrace),
			Ok(Token::RBrace),
			Ok(Token::LBracket),
			Ok(Token::RBracket),
			Ok(Token::Comma),
			Ok(Token::ColonColon),
			Ok(Token::Colon),
			Ok(Token::Semi),
			Ok(Token::DotDot),
			Ok(Token::Dot),
			Ok(Token::Arrow),
			Ok(Token::FatArrow),
			Ok(Token::Question),
			Ok(Token::Eq),
			Ok(Token::PlusEq),
			Ok(Token::MinusEq),
			Ok(Token::StarEq),
			Ok(Token::SlashEq),
			Ok(Token::EqEq),
			Ok(Token::BangEq),
			Ok(Token::LtEq),
			Ok(Token::Lt),
			Ok(Token::GtEq),
			Ok(Token::Gt),
			Ok(Token::AndAnd),
			Ok(Token::OrOr),
			Ok(Token::Bang),
			Ok(Token::Plus),
			Ok(Token::Minus),
			Ok(Token::Star),
			Ok(Token::Slash),
			Ok(Token::Percent),
		]
	);
}

#[test]
fn lexes_strings_escapes_and_nested_interpolation() {
	let plain = r#""hello \"world\"\n""#;
	assert_eq!(
		lex_spanned(plain),
		vec![(Ok(Token::Str), plain, 0..plain.len())]
	);

	let interp = r#""status: ${match ok { true => "yes", false => "no" }} ($code)""#;
	assert_eq!(
		lex_spanned(interp),
		vec![(Ok(Token::Str), interp, 0..interp.len())]
	);
}

#[test]
fn lexes_nested_interpolated_strings_with_quoted_braces() {
	let source = r#""${"outer ${"inner"}"}""#;
	assert_eq!(
		lex_spanned(source),
		vec![(Ok(Token::Str), source, 0..source.len())]
	);
}

#[test]
fn skips_comments_and_whitespace() {
	let src = r"
		// header comment
		final x = 10; // trailing comment
		var y = 20;
	";
	assert_eq!(
		lex_kinds(src),
		vec![
			Ok(Token::Final),
			Ok(Token::Ident),
			Ok(Token::Eq),
			Ok(Token::Int(10)),
			Ok(Token::Semi),
			Ok(Token::Var),
			Ok(Token::Ident),
			Ok(Token::Eq),
			Ok(Token::Int(20)),
			Ok(Token::Semi),
		]
	);
}

#[test]
fn reports_invalid_tokens_with_exact_spans() {
	let src = "var @ x = 1;";
	let tokens = lex_spanned(src);
	assert_eq!(
		tokens,
		vec![
			(Ok(Token::Var), "var", 0..3),
			(Err(()), "@", 4..5),
			(Ok(Token::Ident), "x", 6..7),
			(Ok(Token::Eq), "=", 8..9),
			(Ok(Token::Int(1)), "1", 10..11),
			(Ok(Token::Semi), ";", 11..12),
		]
	);
}
