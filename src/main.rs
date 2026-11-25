use std::fs;
use std::path::Path;
use std::process::Command;
use rix::backend::codegen::emit_qbe;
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

fn main() -> Int {
    collatz_steps(27)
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

fn main() -> Int {
    if is_valid_range(15, 0, 20) {
        shadow_test(42)
    } else {
        -1
    }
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

fn main() -> Int {
    classify(-9) + classify(0) + classify(7) * 10
}
"#;

const SAMPLES: &[(&str, &str, &str)] = &[
	("01_factorial", "1. Recursion & Value-Producing If/Else", FACTORIAL_AND_FIB),
	("02_collatz", "2. Mutable Slots, While, Break & Continue", COLLATZ_LOOP),
	("03_short_circuit", "3. Short-Circuit &&/|| & Block Shadowing", SHORT_CIRCUIT_AND_SCOPES),
	("04_euclid_gcd", "4. Euclid GCD & Multi-Function Module", EUCLID_GCD),
	("05_early_return", "5. Early Returns Inside Branches", EARLY_RETURN_BRANCHES),
];

fn main() -> Result<(), String> {
	let out_dir = Path::new("out");
	fs::create_dir_all(out_dir).map_err(|e| format!("failed to create `out/`: {e}"))?;

	let runtime_obj = out_dir.join("runtime.o");
	run_cmd(
		Command::new("cc")
			.args(["-c", "runtime.c", "-o"])
			.arg(&runtime_obj),
		"compile runtime.c",
	)?;

	for &(slug, title, src) in SAMPLES {
		println!("============================================================");
		println!("{title}");

		let bin_path = compile_sample(out_dir, &runtime_obj, slug, src)?;
		let output = Command::new(&bin_path)
			.output()
			.map_err(|e| format!("failed to run {}: {e}", bin_path.display()))?;

		if !output.status.success() {
			return Err(format!(
				"{} exited with status {}",
				bin_path.display(),
				output.status
			));
		}

		print!("binary: {}  =>  {}", bin_path.display(), String::from_utf8_lossy(&output.stdout));
	}

	Ok(())
}

fn compile_sample(
	out_dir: &Path,
	runtime_obj: &Path,
	slug: &str,
	src: &str,
) -> Result<std::path::PathBuf, String> {
	let mut parser = Parser::from_source(src);
	let program = parser.parse_program();
	if !parser.errors.is_empty() {
		let msgs: Vec<String> = parser
			.errors
			.iter()
			.map(|e| format!("{:?}: {}", e.span, e.message))
			.collect();
		return Err(format!("parse errors in {slug}:\n{}", msgs.join("\n")));
	}

	let ir_module = lower_program(&program)
		.map_err(|e| format!("lower error in {slug} at {:?}: {}", e.span, e.message))?;
	let qbe_il = emit_qbe(&ir_module);

	let ssa_path = out_dir.join(format!("{slug}.ssa"));
	let asm_path = out_dir.join(format!("{slug}.s"));
	let bin_path = out_dir.join(slug);

	fs::write(&ssa_path, qbe_il)
		.map_err(|e| format!("failed to write {}: {e}", ssa_path.display()))?;

	run_cmd(
		Command::new("qbe").arg("-o").arg(&asm_path).arg(&ssa_path),
		&format!("qbe {slug}"),
	)?;

	run_cmd(
		Command::new("cc")
			.arg(&asm_path)
			.arg(runtime_obj)
			.arg("-o")
			.arg(&bin_path),
		&format!("link {slug}"),
	)?;

	Ok(bin_path)
}

fn run_cmd(cmd: &mut Command, step: &str) -> Result<(), String> {
	let output = cmd
		.output()
		.map_err(|e| format!("failed to spawn `{step}`: {e}"))?;

	if !output.status.success() {
		let stderr = String::from_utf8_lossy(&output.stderr);
		return Err(format!("`{step}` failed:\n{stderr}"));
	}
	Ok(())
}