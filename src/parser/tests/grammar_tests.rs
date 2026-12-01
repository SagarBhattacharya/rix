use std::sync::Arc;

use crate::diagnostics::{DiagBag, Diagnostic, FileId, SourceBuffer};
use crate::parser::engine::ParseContext;
use crate::parser::frontend::ast::{
	AssignOp, AstRepo, EnumPatternPayload, ItemKind, PatternKind, Program, StmtKind, TypeAnnKind,
};
use lasso::Rodeo;
use crate::parser::Parser;
use crate::parser::components::PatternParser;

fn parse_program_ok(src: &str) -> (AstRepo, Program) {
	let buffer = SourceBuffer::from_str(src);
	let mut diag = DiagBag::new();
	let parsed = Parser::parse_single(FileId(0), &buffer, &mut diag);
	assert!(!diag.has_errors(), "unexpected errors: {:?}", diag.items());
	(parsed.ast, parsed.program)
}

fn parse_program_err(src: &str) -> (AstRepo, Program, Vec<Diagnostic>) {
	let buffer = SourceBuffer::from_str(src);
	let mut diag = DiagBag::new();
	let parsed = Parser::parse_single(FileId(0), &buffer, &mut diag);
	assert!(diag.has_errors(), "expected parse errors");
	(parsed.ast, parsed.program, diag.into_items())
}

#[test]
fn distinguishes_statements_from_block_tail_expr() {
	let (ast, prog) = parse_program_ok(
		r"
			fn compute(items: List<Int>) -> Int {
				var total: Int = 0;
				for item in items {
					total += item;
				}
				while total < 100 {
					if total > 50 { break; }
					total *= 2;
				}
				total + 1
			}
		",
	);

	let ItemKind::Fn(f) = &ast[prog.items[0]].kind else {
		panic!("expected fn item");
	};
	assert_eq!(f.body.stmts.len(), 3);
	assert!(f.body.tail_expr.is_some());
}

#[test]
fn validates_assignment_lvalues() {
	let (ast, ok) = parse_program_ok(
		r#"
			fn mutate(req: Request, arr: List<Int>) {
				req.path = "/api";
				arr[0] += 1;
			}
		"#,
	);
	let ItemKind::Fn(f) = &ast[ok.items[0]].kind else {
		panic!("expected fn item");
	};
	assert!(matches!(
		ast[f.body.stmts[0]].kind,
		StmtKind::Assign {
			op: AssignOp::Assign,
			..
		}
	));

	let (_, _, errors) = parse_program_err("fn bad() { get_req() = 1; 1 + 2 = 3; }");
	assert_eq!(errors.len(), 2);
	assert!(errors[0].message.contains("invalid assignment target"));
	assert!(errors[1].message.contains("invalid assignment target"));
}

#[test]
fn parses_nested_patterns_with_negative_literals_and_field_punning() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		r"Event::Request { method: Method::Post, body: Payload::Bytes(raw), retries: -1, ok }",
		&mut ast,
		&mut interner,
		&mut diag,
	);

	let pat = PatternParser::parse(&mut parser).expect("expected valid pattern");
	ast.attach_interner(Arc::new(interner));
	assert!(!diag.has_errors());

	let PatternKind::Enum {
		enum_name,
		variant,
		payload: EnumPatternPayload::Struct(fields),
	} = &ast[pat].kind
	else {
		panic!("expected enum struct pattern");
	};
	assert_eq!(
		(ast.resolve(*enum_name), ast.resolve(*variant)),
		("Event", "Request")
	);
	assert_eq!(fields.len(), 4);
	assert!(matches!(
		ast[fields[2].pattern.unwrap()].kind,
		PatternKind::Int(-1)
	));
	assert!(fields[3].pattern.is_none());
}

#[test]
fn recovers_across_interface_methods_impl_bodies_and_items() {
	let (ast, prog, errors) = parse_program_err(
		r"
			interface Service {
				fn broken_sig(self, x: );
				fn valid_sig(self) -> Int;
			}

			impl Service for App {
				fn broken_body(self) {
					var a = 10
					final b: Int = 20;
				}
				fn valid_body(self) -> Int { 42 }
			}

			fn after_recovery() -> Bool { true }
		",
	);

	assert_eq!(errors.len(), 2);
	assert_eq!(prog.items.len(), 3);

	let ItemKind::Interface(t) = &ast[prog.items[0]].kind else {
		panic!("expected interface");
	};
	assert_eq!(t.methods.len(), 1);
	assert_eq!(ast.resolve(t.methods[0].name), "valid_sig");

	let ItemKind::Impl(imp) = &ast[prog.items[1]].kind else {
		panic!("expected impl");
	};
	assert_eq!(imp.methods.len(), 2);
}

#[test]
fn parses_inherent_impl_and_associated_function_calls() {
	let (ast, prog) = parse_program_ok(
		r"
			struct Rect { w: Int, h: Int }
			impl Rect {
				fn new(w: Int, h: Int) -> Rect { Rect { w: w, h: h } }
				fn area(self) -> Int { self.w * self.h }
			}
			fn main() {
				final r = Rect::new(3, 4);
			}
		",
	);
	assert_eq!(prog.items.len(), 3);
	let ItemKind::Impl(imp) = &ast[prog.items[1]].kind else {
		panic!("expected inherent impl block");
	};
	assert!(imp.interface_name.is_none());
	assert_eq!(ast.resolve(imp.target_type), "Rect");
	assert_eq!(imp.methods.len(), 2);
}

#[test]
fn parses_optional_types_and_throws_signatures() {
	let (ast, prog) = parse_program_ok(
		r"
			fn find_user(id: Int) -> User? throws DbErr { Option::None }
			fn ping() throws DbErr {}
		",
	);
	let ItemKind::Fn(f1) = &ast[prog.items[0]].kind else {
		panic!("expected fn");
	};
	assert!(matches!(
		f1.ret_type.as_ref().map(|t| &t.kind),
		Some(TypeAnnKind::Optional(_))
	));
	assert!(f1.throws_type.is_some());

	let ItemKind::Fn(f2) = &ast[prog.items[1]].kind else {
		panic!("expected fn");
	};
	assert!(f2.ret_type.is_none());
	assert!(f2.throws_type.is_some());

	// `throws` must not be accepted in non-signature type annotations.
	let (_, _, errs) = parse_program_err("fn bad() { final x: Int throws Str = 1; }");
	assert!(!errs.is_empty());
}

#[test]
fn parses_imports_and_pub_visibility() {
	let (ast, prog) = parse_program_ok(
		r#"
			import "std/io";
			import "../users/db" as db;
			import { getUser, User as AccountUser, } from "package/users/db";

			pub struct Account { id: Int }
			pub fn load() -> Int { 1 }
			impl Account {
				pub fn new(id: Int) -> Account { Account { id: id } }
				fn secret(self) -> Int { self.id }
			}
		"#,
	);
	assert_eq!(prog.items.len(), 6);
	assert!(ast[prog.items[3]].is_pub);
	assert!(ast[prog.items[4]].is_pub);

	let (_, _, errs) = parse_program_err(r#"import "std/io.rix"; pub impl Account {}"#);
	assert_eq!(errs.len(), 2);
}

#[test]
fn parses_generics_and_turbofish_calls() {
	let (ast, prog) = parse_program_ok(
		r#"
			struct Box<T> { value: T }
			enum Pair<A, B> { Both(A, B), Empty }
			interface Mapper<T> { fn map<U>(self, x: T) -> U; }
			impl<T> Box<T> {
				fn get(self) -> T { self.value }
			}
			fn id<T>(x: T) -> T { x }
			fn main() {
				final a = id::<Int>(42);
				final b = Box::<Int> { value: 1 };
				final c = Pair::<Int, Str>::Both(1, "ok");
				final d = b.get::<Int>();
			}
		"#,
	);
	assert_eq!(prog.items.len(), 6);
	let ItemKind::Struct(s) = &ast[prog.items[0]].kind else {
		panic!("expected generic struct");
	};
	assert_eq!(s.type_params.len(), 1);
	assert_eq!(ast.resolve(s.type_params[0].name), "T");
}

#[test]
fn rejects_turbofish_in_patterns() {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();
	let mut interner = Rodeo::new();

	let mut parser = ParseContext::from_source(
		"Foo::<Int>",
		&mut ast,
		&mut interner,
		&mut diag,
	);

	assert!(PatternParser::parse(&mut parser).is_err());
	assert!(diag.has_errors());
}

#[test]
fn reports_unterminated_string_in_import_path() {
	let (_, _, errors) = parse_program_err(
		r#"import "some/module"#,
	);

	assert!(errors.iter().any(|error| {
		error.message == "unterminated string literal"
	}));
}