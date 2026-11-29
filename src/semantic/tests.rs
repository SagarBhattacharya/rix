use crate::diagnostics::{DiagBag, FileId, SemaError, SourceBuffer};
use crate::parser::ast::{ExprId, ExprKind, ItemKind, Span, StmtKind};
use crate::parser::{ParsedUnit, parse_file};
use crate::semantic;
use crate::semantic::check::types::{
	Callee, CheckedModule, ImplicitEnumCtor, TryKind, VarAccess,
};

fn analyze_ok(src: &str) -> (ParsedUnit, CheckedModule) {
	let mut diag = DiagBag::new();
	let buf = SourceBuffer::from_str(src);
	let parsed = parse_file(FileId(0), &buf, &mut diag);
	assert!(
		!diag.has_errors(),
		"unexpected parse errors:\n{:#?}",
		diag.items()
	);

	let checked = semantic::analyze(&parsed, &mut diag);
	assert!(
		!diag.has_errors(),
		"unexpected semantic errors:\n{:#?}",
		diag.items()
	);
	(parsed, checked)
}

fn analyze_sema_errors(src: &str) -> Vec<SemaError> {
	let mut parse_diag = DiagBag::new();
	let buf = SourceBuffer::from_str(src);
	let parsed = parse_file(FileId(0), &buf, &mut parse_diag);
	assert!(
		!parse_diag.has_errors(),
		"expected clean parse before semantic failure, got:\n{:#?}",
		parse_diag.items()
	);

	// Verify the public `semantic::analyze` facade populates `DiagBag` consistently.
	let mut facade_diag = DiagBag::new();
	let _ = semantic::analyze(&parsed, &mut facade_diag);

	let (env, mut errors) = semantic::collect::collect_program(&parsed.ast, &parsed.program);
	let (_, check_errors) = semantic::check::check_program(&parsed.ast, &parsed.program, env);
	errors.extend(check_errors);

	assert!(
		!errors.is_empty(),
		"expected semantic errors, but none were emitted"
	);
	assert_eq!(errors.len(), facade_diag.error_count());
	errors
}

fn span_slice(src: &str, span: Span) -> &str {
	&src[span.start as usize..span.end as usize]
}

fn find_fn<'a>(parsed: &'a ParsedUnit, name: &str) -> &'a crate::parser::ast::FnDecl {
	let item = parsed
		.program
		.items
		.iter()
		.copied()
		.find(|&item| match &parsed.ast[item].kind {
			ItemKind::Fn(decl) => parsed.ast.resolve(decl.name) == name,
			_ => false,
		})
		.expect("function should exist");
	let ItemKind::Fn(decl) = &parsed.ast[item].kind else {
		unreachable!()
	};
	decl
}

#[test]
fn validates_entry_point_and_duplicate_declarations() {
	let missing_main = analyze_sema_errors("fn helper() -> Int { 1 }");
	assert_eq!(missing_main, vec![SemaError::MissingEntryPoint]);

	let bad_main_src = "fn main(x: Int) -> Int { x }";
	let bad_main = analyze_sema_errors(bad_main_src);
	assert_eq!(bad_main.len(), 1);
	assert!(matches!(
		bad_main[0],
		SemaError::InvalidMainArity { found: 1, .. }
	));

	let dup_src = r"
		struct Point { x: Int }
		struct Point { y: Int }
		fn main() {}
	";
	let dup_errors = analyze_sema_errors(dup_src);
	assert_eq!(dup_errors.len(), 1);
	match &dup_errors[0] {
		SemaError::DuplicateType {
			name,
			span,
			first_defined,
		} => {
			assert_eq!(name, "Point");
			assert_eq!(
				span_slice(dup_src, *first_defined),
				"struct Point { x: Int }"
			);
			assert_eq!(span_slice(dup_src, *span), "struct Point { y: Int }");
			assert_ne!(span, first_defined);
		}
		other => panic!("expected DuplicateType, got {other:?}"),
	}
}

#[test]
fn rejects_invalid_interface_definitions_and_implementations() {
	let src = r#"
		interface Shape {
			fn missing_self(x: Int) -> Int;
			fn area(self) -> Int;
			fn scale(self, factor: Int) -> Int;
			fn label(self) -> Str;
		}

		struct Rect { w: Int, h: Int }

		impl Shape for Rect {
			fn area(self) -> Str { "wrong_ret" }
			fn scale(self, factor: Str) -> Int { 0 }
			fn extra(self) {}
		}

		fn main() {}
	"#;
	let errors = analyze_sema_errors(src);

	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::InterfaceMethodMissingSelf { method, interface, .. }
			if method == "missing_self" && interface == "Shape"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::InterfaceReturnTypeMismatch { method, actual, expected, .. }
			if method == "area" && actual == "Str" && expected == "Int"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::InterfaceParamTypeMismatch { index: 1, method, actual, expected, .. }
			if method == "scale" && actual == "Str" && expected == "Int"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::MethodNotInInterface { method, interface, .. }
			if method == "extra" && interface == "Shape"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::MissingInterfaceMethods { interface, target, missing, .. }
			if interface == "Shape" && target == "Rect" && missing == "missing_self, label"
	)));
}

#[test]
fn inherent_methods_shadow_interfaces_while_ambiguous_interfaces_error() {
	// 1. Inherent method takes priority over interface implementation on concrete receivers.
	let (parsed, checked) = analyze_ok(
		r"
			interface Measurable {
				fn size(self) -> Int;
			}

			struct Box2D { w: Int, h: Int }

			impl Box2D {
				fn size(self) -> Int { self.w + self.h }
			}

			impl Measurable for Box2D {
				fn size(self) -> Int { self.w * self.h }
			}

			fn main() -> Int {
				final b = Box2D { w: 3, h: 4 };
				b.size()
			}
		",
	);

	let main_item = parsed.program.items.last().copied().unwrap();
	let ItemKind::Fn(main_fn) = &parsed.ast[main_item].kind else {
		panic!("expected `main` function");
	};
	let tail_expr: ExprId = main_fn.body.tail_expr.expect("expected tail call");
	match checked.callee_of(tail_expr) {
		Some(Callee::StaticMethod {
			target_type,
			interface_name,
			method,
		}) => {
			assert_eq!(parsed.ast.resolve(*target_type), "Box2D");
			assert!(
				interface_name.is_none(),
				"expected inherent method to shadow interface"
			);
			assert_eq!(parsed.ast.resolve(*method), "size");
		}
		other => panic!("expected Callee::StaticMethod, got {other:?}"),
	}

	// 2. Two interfaces with the same method name and no inherent method produce ambiguity error.
	let amb_src = r"
		interface Alpha { fn ping(self) -> Int; }
		interface Beta { fn ping(self) -> Int; }
		struct Node { id: Int }
		impl Alpha for Node { fn ping(self) -> Int { 1 } }
		impl Beta for Node { fn ping(self) -> Int { 2 } }

		fn main() -> Int {
			final n = Node { id: 0 };
			n.ping()
		}
	";
	let amb_errors = analyze_sema_errors(amb_src);
	assert_eq!(amb_errors.len(), 1);
	match &amb_errors[0] {
		SemaError::AmbiguousMethod {
			method,
			ty,
			interfaces,
			span,
		} => {
			assert_eq!(method, "ping");
			assert_eq!(ty, "Node");
			assert_eq!(interfaces, "Alpha, Beta");
			assert_eq!(span_slice(amb_src, *span), "n.ping()");
		}
		other => panic!("expected AmbiguousMethod, got {other:?}"),
	}
}

#[test]
fn reports_path_call_and_enum_constructor_errors() {
	let src = r"
		enum Opt {
			None,
			Some(Int),
		}

		struct Rect { w: Int, h: Int }

		impl Rect {
			fn area(self) -> Int { self.w * self.h }
		}

		fn main() {
			final a = Rect::area();
			final b = Rect::missing(1);
			final c = UnknownType::make();
			final d = Opt::Some(1, 2);
			final e = Opt::None(42);
		}
	";
	let errors = analyze_sema_errors(src);

	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::InstanceMethodCalledAsAssoc { qualifier, method, span }
			if qualifier == "Rect" && method == "area" && span_slice(src, *span) == "Rect::area()"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::NoSuchAssocFn { qualifier, method, span }
			if qualifier == "Rect" && method == "missing" && span_slice(src, *span) == "Rect::missing(1)"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::UndefinedQualifier { name, span }
			if name == "UnknownType" && span_slice(src, *span) == "UnknownType::make()"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::EnumTupleArityMismatch { enum_name, variant, expected: 1, found: 2, .. }
			if enum_name == "Opt" && variant == "Some"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::EnumPayloadKindMismatch { enum_name, variant, .. }
			if enum_name == "Opt" && variant == "None"
	)));
}

#[test]
fn detects_non_exhaustive_matches_and_tracks_exhaustiveness() {
	let src = r"
		enum Color { Red, Green, Blue }

		fn main() {
			final c = Color::Red;
			final x = match c {
				Color::Red => 1,
				Color::Green => 2,
			};

			final b = true;
			final y = match b {
				true => 10,
			};

			final n = 5;
			final z = match n {
				0 => 100,
			};
		}
	";
	let errors = analyze_sema_errors(src);

	assert_eq!(errors.len(), 3);
	assert!(matches!(
		&errors[0],
		SemaError::NonExhaustiveMatch { missing, .. } if missing == "`Color::Blue` not covered"
	));
	assert!(matches!(
		&errors[1],
		SemaError::NonExhaustiveMatch { missing, .. } if missing == "`false` not covered"
	));
	assert!(matches!(
		&errors[2],
		SemaError::NonExhaustiveMatch { missing, .. } if missing == "wildcard `_` arm required"
	));

	// Exhaustive match sets `exhaustive_matches[match_id] == true`.
	let (parsed, checked) = analyze_ok(
		r"
			enum Color { Red, Green, Blue }
			fn main() -> Int {
				final c = Color::Blue;
				match c {
					Color::Red => 1,
					Color::Green => 2,
					Color::Blue => 3,
				}
			}
		",
	);
	let main_item = parsed.program.items.last().copied().unwrap();
	let ItemKind::Fn(main_fn) = &parsed.ast[main_item].kind else {
		panic!("expected `main`");
	};
	let match_expr = main_fn.body.tail_expr.expect("expected match tail expr");
	assert!(matches!(
		parsed.ast[match_expr].kind,
		ExprKind::Match { .. }
	));
	assert!(checked.is_match_exhaustive(match_expr));
}

#[test]
fn enforces_final_immutability_and_collection_element_types() {
	let src = r#"
		fn main() {
			final count: Int = 10;
			count = 20;

			final wrong: Int = "not_an_int";
			var nums: List[Int] = [1, 2];
			nums.push("bad");
		}
	"#;
	let errors = analyze_sema_errors(src);

	assert_eq!(errors.len(), 3);
	match &errors[0] {
		SemaError::AssignToFinal {
			name,
			span,
			declared_at,
		} => {
			assert_eq!(name, "count");
			assert_eq!(span_slice(src, *span), "count");
			assert_eq!(span_slice(src, *declared_at), "final count: Int = 10;");
		}
		other => panic!("expected AssignToFinal, got {other:?}"),
	}
	assert!(matches!(
		&errors[1],
		SemaError::TypeMismatch { expected, found, span }
			if expected == "Int" && found == "Str" && span_slice(src, *span) == "not_an_int"
	));

	assert!(matches!(
		&errors[2],
		SemaError::ListPushTypeMismatch { expected, found, span }
			if expected == "Int" && found == "Str" && span_slice(src, *span) == "bad"
	));

	// Verify `StmtKind::VarDecl` recorded `VarAccess::Immutable` vs `VarAccess::Mutable`.
	let (parsed, checked) = analyze_ok(
		r"
			fn main() {
				final a = 1;
				var b = 2;
				b = a + 3;
			}
		",
	);
	let main_item = parsed.program.items[0];
	let ItemKind::Fn(main_fn) = &parsed.ast[main_item].kind else {
		panic!("expected `main`");
	};
	assert!(matches!(
		parsed.ast[main_fn.body.stmts[0]].kind,
		StmtKind::VarDecl { is_final: true, .. }
	));
	assert_eq!(
		checked.access_of_stmt(main_fn.body.stmts[0]),
		Some(VarAccess::Immutable)
	);
	assert_eq!(
		checked.access_of_stmt(main_fn.body.stmts[1]),
		Some(VarAccess::Mutable)
	);
}

#[test]
fn resolves_optional_and_throws_types_and_rejects_builtin_redefinition() {
	let src = r#"
		enum Option { X }
		struct Result { a: Int }
		interface Store {
			fn get(self, id: Int) -> Str? throws Str;
		}
		struct MemStore {}
		impl Store for MemStore {
			fn get(self, id: Int) -> Str throws Str { Result::Ok("ok") }
		}
		fn main() {}
	"#;
	let errors = analyze_sema_errors(src);
	assert!(errors.iter().any(|e| matches!(
		 e,
		SemaError::ReservedBuiltinType { name, .. } if name == "Option"
	)));
	assert!(errors.iter().any(|e| matches!(
		e,
		SemaError::ReservedBuiltinType { name, .. } if name == "Result"
	)));
	assert!(errors.iter().any(|e| matches!(
		 e,
		SemaError::InterfaceReturnTypeMismatch { method, actual, expected, .. }
		if method == "get" && actual == "Str throws Str" && expected == "Str? throws Str"
	)));
}

#[test]
fn checks_option_and_result_constructors_patterns_and_exhaustiveness() {
	let (_, checked) = analyze_ok(
		r#"                                                                                                                                       
			fn lookup(flag: Bool) -> Int? {                                                                                                           
				if flag { Option::Some(42) } else { Option::None }                                                                                        
			}                                                                                                                                         
			fn parse_val(flag: Bool) -> Int throws Str {                                                                                              
				if flag { Result::Ok(10) } else { Result::Err("bad") }                                                                                    
			}
			                                                                                                                                        
			fn main() -> Int {                                                                                                                        
				final a = match lookup(true) {                                                                                                            
					Option::Some(v) => v + 1,                                                                                                                 
					Option::None => 0,                                                                                                                        
				};                                                                                                                                        
				final b = match parse_val(false) {                                                                                                        
					Result::Ok(n) => n,                                                                                                                       
					Result::Err(_) => -1,                                                                                                                     
				};                                                                                                                                        
				a + b                                                                                                                                     
			}                                                                                                                                         
		"#,
	);
	assert!(
		checked
			.env
			.fn_sigs
			.contains_key(&checked.env.fn_sigs.keys().next().copied().unwrap())
	);

	let err_src = r"
		fn make() -> Int throws Str { Result::Ok(1) }
		fn main() {
			final x: Int? = Option::None;
			final y = match x {
				Option::Some(v) => v,
			};
			final r = make();
			final z = match r {
				Result::Ok(v) => v,
			};
		}
	";
	let errors = analyze_sema_errors(err_src);
	assert_eq!(errors.len(), 2);
	assert!(matches!(
		&errors[0],
		SemaError::NonExhaustiveMatch { missing, .. } if missing == "`Option::None` not covered"
	));
	assert!(matches!(
		&errors[1],
		SemaError::NonExhaustiveMatch { missing, .. } if missing == "`Result::Err` not covered"
	));
}

#[test]
fn validates_try_operator_propagation_and_records_try_kinds() {
	let (parsed, checked) = analyze_ok(
		r#"
			fn find_num(ok: Bool) -> Int? {
				if ok { Option::Some(21) } else { Option::None }
			}
			fn double_opt(ok: Bool) -> Int? {
				final n = find_num(ok)?;
				Option::Some(n * 2)
			}
			fn parse_num(ok: Bool) -> Int throws Str {
				if ok { Result::Ok(10) } else { Result::Err("bad") }
			}
			fn bump_res(ok: Bool) -> Int? throws Str {
				final n = parse_num(ok)?;
				Result::Ok(Option::Some(n + 1))
			}
			fn main() {}
		"#,
	);

	// Verify `find_num(ok)?` recorded `TryKind::Option` with unwrapped type `Int`.
	let ItemKind::Fn(double_fn) = &parsed.ast[parsed.program.items[1]].kind else {
		panic!("expected double_opt");
	};
	let StmtKind::VarDecl { init, .. } = parsed.ast[double_fn.body.stmts[0]].kind else {
		panic!("expected VarDecl");
	};
	assert_eq!(checked.try_kind_of(init), Some(TryKind::Option));
	assert_eq!(checked.type_of(init), semantic::collect::types::TypeId::INT);

	let err_src = r#"                                                                                                                        
		fn get_opt() -> Int? { Option::None }                                                                                                     
		fn get_res() -> Int throws Str { Result::Err("e") }                                                                                       
																																																																			 
		fn bad_non_fallible() -> Int? {                                                                                                           
			final x = 10?;                                                                                                                            
			Option::Some(x)                                                                                                                           
		}                                                                                                                                         
		fn bad_opt_in_res() -> Int throws Str {
			final x = get_opt()?;
			Result::Ok(x)
		}
		fn bad_err_mismatch() -> Int throws Int {
			final x = get_res()?;
			Result::Ok(x)
		}
		fn main() {}
	"#;
	let errors = analyze_sema_errors(err_src);
	assert_eq!(errors.len(), 3);
	assert!(matches!(
		&errors[0],
		SemaError::TryOnNonFallible { found, .. } if found == "Int"
	));
	assert!(matches!(
		&errors[1],
		SemaError::TryInIncompatibleReturn { found, ret, .. }
			if found == "Int?" && ret == "Int throws Str"
	));
	assert!(matches!(
		&errors[2],
		SemaError::TryErrorMismatch { expected, found, .. }
			if expected == "Int" && found == "Str"
	));
}

#[test]
fn applies_contextual_option_and_result_return_sugar() {
	let (parsed, checked) = analyze_ok(
		r#"
			struct User { name: Str }

			fn maybe_user(found: Bool) -> User? {
				if found { User { name: "Rix" } } else { None }
			}

			fn parse_port(port: Int) -> Int throws Str {
				if port > 0 { port } else { Err("bad port") }
			}

			struct Wrapper { user: User? }
			fn accept(user: User?) {}
			fn other_contexts() {
				final maybe: User? = User { name: "Rix" };
				final wrapper = Wrapper { user: User { name: "Rix" } };
				accept(User { name: "Rix" });
				final users: List[User?] = [User { name: "Rix" }];
			}
			fn nested_none() -> User? throws Str { Result::Ok(None) }

			fn main() {}
		"#,
	);
	let maybe = find_fn(&parsed, "maybe_user");
	let ExprKind::If {
		then_branch,
		else_branch: Some(none_expr),
		..
	} = &parsed.ast[maybe.body.tail_expr.unwrap()].kind
	else {
		panic!("expected if expression");
	};
	let Some(user_expr) = then_branch.tail_expr else {
		panic!("expected user expression");
	};
	assert_eq!(
		checked.implicit_enum_ctors[user_expr],
		Some(ImplicitEnumCtor::OptionSome)
	);
	let ExprKind::Block(none_block) = &parsed.ast[*none_expr].kind else {
		panic!("expected else block");
	};
	let Some(none_value) = none_block.tail_expr else {
		panic!("expected None expression");
	};
	assert_eq!(
		checked.implicit_enum_ctors[none_value],
		Some(ImplicitEnumCtor::OptionNone)
	);

	let parse = find_fn(&parsed, "parse_port");
	let ExprKind::If {
		then_branch,
		else_branch: Some(err_expr),
		..
	} = &parsed.ast[parse.body.tail_expr.unwrap()].kind
	else {
		panic!("expected if expression");
	};
	let Some(port_expr) = then_branch.tail_expr else {
		panic!("expected success expression");
	};
	assert_eq!(
		checked.implicit_enum_ctors[port_expr],
		Some(ImplicitEnumCtor::ResultOk)
	);
	let ExprKind::Block(err_block) = &parsed.ast[*err_expr].kind else {
		panic!("expected else block");
	};
	let Some(err_value) = err_block.tail_expr else {
		panic!("expected Err expression");
	};
	assert_eq!(
		checked.implicit_enum_ctors[err_value],
		Some(ImplicitEnumCtor::ResultErr)
	);

	let other = find_fn(&parsed, "other_contexts");
	let StmtKind::VarDecl { init, .. } = parsed.ast[other.body.stmts[0]].kind else {
		panic!("expected typed local");
	};
	assert_eq!(
		checked.implicit_enum_ctors[init],
		Some(ImplicitEnumCtor::OptionSome)
	);
	let StmtKind::VarDecl { init, .. } = parsed.ast[other.body.stmts[1]].kind else {
		panic!("expected struct local");
	};
	let ExprKind::StructInit { fields, .. } = &parsed.ast[init].kind else {
		panic!("expected struct initializer");
	};
	assert_eq!(
		checked.implicit_enum_ctors[fields[0].value],
		Some(ImplicitEnumCtor::OptionSome)
	);
	let StmtKind::Expr(call) = parsed.ast[other.body.stmts[2]].kind else {
		panic!("expected function call statement");
	};
	let ExprKind::Call { args, .. } = &parsed.ast[call].kind else {
		panic!("expected direct call");
	};
	assert_eq!(
		checked.implicit_enum_ctors[args[0]],
		Some(ImplicitEnumCtor::OptionSome)
	);
	let StmtKind::VarDecl { init, .. } = parsed.ast[other.body.stmts[3]].kind else {
		panic!("expected list local");
	};
	let ExprKind::List(items) = &parsed.ast[init].kind else {
		panic!("expected list literal");
	};
	assert_eq!(
		checked.implicit_enum_ctors[items[0]],
		Some(ImplicitEnumCtor::OptionSome)
	);

	let nested = find_fn(&parsed, "nested_none");
	let ExprKind::PathCall { args, .. } =
		&parsed.ast[nested.body.tail_expr.expect("expected result constructor")].kind
	else {
		panic!("expected Result::Ok constructor");
	};
	assert_eq!(
		checked.implicit_enum_ctors[args[0]],
		Some(ImplicitEnumCtor::OptionNone)
	);
}

#[test]
fn requires_an_expected_type_for_bare_none_and_err() {
	let errors = analyze_sema_errors(
		r#"
			fn no_option_context() { None }
			fn no_result_context() { Err("failure") }
			fn main() {}
		"#,
	);
	assert_eq!(errors.len(), 2);
	assert!(
		errors
			.iter()
			.all(|err| matches!(err, SemaError::CannotInferFallibleConstructor { .. }))
	);
}

#[test]
fn lifts_unit_fallthrough_in_result_functions() {
	let (parsed, checked) = analyze_ok(
		r#"
		fn implicit_fallthrough(fail: Bool) throws Str {
			if fail {
				return Err("failure");
			}
		}

		fn empty_fallthrough() throws Str {}
		fn main() {}
	"#,
	);
	let implicit = find_fn(&parsed, "implicit_fallthrough");
	let tail = implicit
		.body
		.tail_expr
		.expect("expected final if expression");
	assert_eq!(
		checked.implicit_enum_ctors[tail],
		Some(ImplicitEnumCtor::ResultOk)
	);

	let empty = find_fn(&parsed, "empty_fallthrough");
	assert!(empty.body.tail_expr.is_none());
}

#[test]
fn propagates_never_type_across_diverging_branches_and_panic() {
	let (parsed, checked) = analyze_ok(
		r#"
			fn checked_div(a: Int, b: Int) -> Int throws Str {
				final safe_b = if b == 0 {
					return Err("division by zero");
				} else {
					b
				};

				match a < 0 {
					true => panic("negative dividend"),
					false => a / safe_b,
				}
			}

			fn always_fails() -> Int throws Str {
				if true {
					return Err("first");
				} else {
					panic("second")
				}
			}

			fn main() {}
		"#,
	);

	let always_fails = find_fn(&parsed, "always_fails");
	let tail = always_fails.body.tail_expr.expect("expected tail if");
	assert_eq!(
		checked.type_of(tail),
		semantic::collect::types::TypeId::NEVER
	);
}
