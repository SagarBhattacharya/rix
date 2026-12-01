use crate::diagnostics::DiagBag;
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{AstRepo, BinaryOp, ExprId, ExprKind};
use lasso::Rodeo;
use crate::parser::components::ExprParser;

fn parse_expr_ok(src: &str) -> (AstRepo, ExprId) {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		src, &mut ast, &mut interner, &mut diag
	);
	
	let expr = ExprParser::parse(&mut parser, true)
		.expect("expected valid expression");

	assert!(!diag.has_errors(), "unexpected errors: {:?}", diag.items());
	(ast, expr)
}

#[test]
fn respects_precedence_and_left_associativity() {
	// 10 - 3 - 2 == 5  -->  (((10 - 3) - 2) == 5)
	let (ast, expr) = parse_expr_ok("10 - 3 - 2 == 5");
	let ExprKind::Binary {
		op: BinaryOp::Eq,
		lhs,
		..
	} = ast[expr].kind
	else {
		panic!("expected `==` at root");
	};
	let ExprKind::Binary {
		op: BinaryOp::Sub,
		lhs: inner,
		..
	} = ast[lhs].kind
	else {
		panic!("expected left-associative `-`");
	};
	assert!(matches!(
		ast[inner].kind,
		ExprKind::Binary {
			op: BinaryOp::Sub,
			..
		}
	));
}

#[test]
fn binds_postfix_tighter_than_unary() {
	// -a.b(c)?[0]  -->  -( (((a.b(c))?)[0]) )
	let (ast, expr) = parse_expr_ok("-a.b(c)?[0]");
	let ExprKind::Unary { expr: inner, .. } = ast[expr].kind else {
		panic!("expected unary `-` at root");
	};
	let ExprKind::Index { object, .. } = ast[inner].kind else {
		panic!("expected index inside unary");
	};
	assert!(matches!(ast[object].kind, ExprKind::Try(_)));
}

#[test]
fn expr_ctx_suppresses_and_restores_struct_init() {
	let (ast, expr) = parse_expr_ok(
		r"
			if ready {
					Point { x: 1, y: 2 }.x
			} else if (Point { x: 3, y: 4 }).x == 3 {
					10
			} else {
					0
			}
		",
	);
	assert!(matches!(ast[expr].kind, ExprKind::If { .. }));
}

#[test]
fn desugars_interpolated_strings_and_preserves_error_offsets() {
	let (ast, ok) = parse_expr_ok(r#""Hello, ${match ok { true => "a", false => "b" }} ($id)\n""#);
	assert!(matches!(
		ast[ok].kind,
		ExprKind::Binary {
			op: BinaryOp::Add,
			..
		}
	));

	let src = r#""prefix ${1 + } suffix""#;
	let mut err_ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		src, &mut err_ast, &mut interner, &mut diag
	);
	
	assert!(ExprParser::parse(&mut parser, true).is_err());
	assert_eq!(diag.items().len(), 1);
	assert_eq!(
		diag.items()[0].primary.start as usize,
		src.find('}').unwrap()
	);
}

#[test]
fn parses_nested_interpolated_strings() {
	let (ast, expr) = parse_expr_ok(r#""${"outer ${"inner"}"}""#);
	assert!(matches!(
		ast[expr].kind,
		ExprKind::Binary {
			op: BinaryOp::Add,
			..
		}
	));
}

#[test]
fn reports_unterminated_interpolated_string() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		r#""unterminated string"#,
		&mut ast,
		&mut interner,
		&mut diag,
	);

	assert!(ExprParser::parse(&mut parser, true).is_err());

	assert!(diag.items().iter().any(|error| {
		error.message == "unterminated string literal"
	}));
}
