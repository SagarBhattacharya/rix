use rix::backend::lowerer::lower_program;
use rix::parser::engine::Parser;

const FACTORIAL_AND_FIB: &str = r#"
fn factorial(n: Int) -> Int {
    if n <= 1 {
        1
    } else {
        n * factorial(n - 1)
    }
}

fn main() -> Int {
    final base = factorial(5);
    base + 8
}
"#;

const COLLATZ_LOOP: &str = r#"
fn collatz_steps(start: Int) -> Int {
    var n = start;
    var steps = 0;

    while n > 1 {
        steps += 1;
        if n % 2 == 0 {
            n /= 2;
            continue;
        }
        n = n * 3 + 1;
        if steps > 1000 {
            break;
        }
    }

    steps
}
"#;

const SHORT_CIRCUIT_AND_SCOPES: &str = r#"
fn is_valid_range(x: Int, lo: Int, hi: Int) -> Bool {
    final above_lo = x >= lo && lo >= 0;
    final out_of_bounds = x > hi || !above_lo;
    !out_of_bounds
}

fn shadow_test(x: Int) -> Int {
    var total = x;
    {
        final x = 100;
        total += x;
    }
    total - x
}
"#;

const EUCLID_GCD: &str = r#"
fn gcd(a: Int, b: Int) -> Int {
    var x = a;
    var y = b;
    while y != 0 {
        final rem = x % y;
        x = y;
        y = rem;
    }
    x
}

fn main() -> Int {
    gcd(48, 18)
}
"#;

const EARLY_RETURN_BRANCHES: &str = r#"
fn classify(n: Int) -> Int {
    if n < 0 {
        return -1;
    } else {
        if n == 0 {
            return 0;
        }
    }
    1
}
"#;

const SAMPLES: &[(&str, &str)] = &[
	("1. Recursion & Value-Producing If/Else", FACTORIAL_AND_FIB),
	("2. Mutable Slots, While, Break & Continue", COLLATZ_LOOP),
	("3. Short-Circuit &&/|| & Block Shadowing", SHORT_CIRCUIT_AND_SCOPES),
	("4. Euclid GCD & Multi-Function Module", EUCLID_GCD),
	("5. Early Returns Inside Branches", EARLY_RETURN_BRANCHES),
];

fn main() {
	for (title, src) in SAMPLES {
		println!("============================================================");
		println!("{title}");
		println!("------------------------------------------------------------");
		println!("{}", src.trim());
		println!("--- Lowered SSA IR -----------------------------------------");

		let mut parser = Parser::from_source(src);
		let program = parser.parse_program();
		if !parser.errors.is_empty() {
			for err in &parser.errors {
				eprintln!("parse error at {:?}: {}", err.span, err.message);
			}
			continue;
		}

		match lower_program(&program) {
			Ok(ir_module) => print!("{ir_module}"),
			Err(err) => eprintln!("lower error at {:?}: {}", err.span, err.message),
		}
	}
}