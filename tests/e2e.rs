use std::fs;
use std::path::Path;
use std::process::Command;

use rix::backend::codegen::emit_qbe;
use rix::backend::rix_ir::lower::RixModuleBuilder;
use rix::frontend::ast::AstRepo;
use rix::frontend::parser::engine::Parser;

#[test]
fn slice_1_examples_compile_and_run() {
	let cases = [
		("01_factorial", "rix_main => 128\n"),
		("02_collatz", "rix_main => 111\n"),
		("03_short_circuit", "rix_main => 100\n"),
		("04_euclid_gcd", "rix_main => 6\n"),
		("05_early_return", "rix_main => 9\n")
	];

	let work_dir = Path::new("target/e2e");
	fs::create_dir_all(work_dir).expect("failed to create target/e2e");

	let mut build_rt = Command::new("cargo");
	build_rt.args(["build", "-p", "rix-rt"]);
	#[cfg(not(debug_assertions))]
	build_rt.arg("--release");

	let rt_out = build_rt.output().expect("failed to spawn cargo");
	assert!(
		rt_out.status.success(),
		"cargo build -p rix-rt failed: {}",
		String::from_utf8_lossy(&rt_out.stderr)
	);

	let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
	let runtime_lib = Path::new("target").join(profile).join("librix_rt.a");

	for (slug, expected_stdout) in cases {
		let src_path = Path::new("examples").join(format!("{slug}.rix"));
		let src = fs::read_to_string(&src_path)
			.unwrap_or_else(|e| panic!("failed to read {}: {e}", src_path.display()));

		let mut ast = AstRepo::new();
		let mut parser = Parser::from_source(&src, &mut ast);
		let program = parser.parse_program();
		assert!(parser.errors.is_empty(), "parse errors in {slug}: {:?}", parser.errors);

		let module_builder = RixModuleBuilder::new();
		let ir_module = module_builder.lower(&ast, &program)
			.unwrap_or_else(|e| panic!("lower error in {slug}: {:?}", e));
		
		let qbe_il = emit_qbe(&ir_module);

		let ssa_path = work_dir.join(format!("{slug}.ssa"));
		let asm_path = work_dir.join(format!("{slug}.s"));
		let bin_path = work_dir.join(slug);

		fs::write(&ssa_path, qbe_il).unwrap();

		let qbe = Command::new("qbe")
			.arg("-o")
			.arg(&asm_path)
			.arg(&ssa_path)
			.output()
			.expect("failed to spawn qbe");
		assert!(qbe.status.success(), "qbe failed on {slug}: {}", String::from_utf8_lossy(&qbe.stderr));

		let ld = Command::new("cc")
			.arg(&asm_path)
			.arg(&runtime_lib)
			.arg("-lgc")
			.arg("-o")
			.arg(&bin_path)
			.output()
			.expect("failed to spawn cc");
		assert!(ld.status.success(), "link failed on {slug}: {}", String::from_utf8_lossy(&ld.stderr));

		let run = Command::new(&bin_path).output().expect("failed to execute binary");
		assert!(run.status.success(), "{slug} exited with {}", run.status);
		assert_eq!(String::from_utf8_lossy(&run.stdout), expected_stdout, "mismatch on {slug}");
	}
}