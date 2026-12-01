use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rix::backend::codegen::emit_qbe;
use rix::backend::rix_ir::lower::RixModuleBuilder;
use rix::diagnostics::{DiagBag, SourceMap};
use rix::sema::analyze_graph;
use rix::sema::loader::config::LoaderConfig;
use rix::sema::loader::module::ModuleGraph;
use rix::sema::loader::provider::OsFileProvider;

struct ExampleCase {
	slug: String,
	entry_path: PathBuf,
	package_root: PathBuf,
}

#[test]
fn run_all_examples() {
	let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
	let examples_dir = manifest_dir.join("examples");
	let std_dir = manifest_dir.join("std");
	let runtime_lib = build_runtime_lib(manifest_dir);

	let work_dir = manifest_dir.join("target").join("example_tests");
	fs::create_dir_all(&work_dir).expect("failed to create target/example_tests");

	let cases = collect_example_cases(&examples_dir);
	assert!(
		!cases.is_empty(),
		"expected at least one .rix example in {}",
		examples_dir.display()
	);

	for case in cases {
		let entry_src = fs::read_to_string(&case.entry_path)
			.unwrap_or_else(|e| panic!("failed to read {}: {e}", case.entry_path.display()));

		let config = LoaderConfig {
			std_root: Some(std_dir.clone()),
			package_root: Some(case.package_root.clone()),
		};

		let bin_path = compile_example(
			&work_dir,
			&runtime_lib,
			&case.slug,
			&case.entry_path,
			&config,
		);
		let output = Command::new(&bin_path)
			.output()
			.unwrap_or_else(|e| panic!("failed to execute {}: {e}", bin_path.display()));

		let stdout = String::from_utf8_lossy(&output.stdout);
		let stderr = String::from_utf8_lossy(&output.stderr);
		assert!(
			output.status.success(),
			"example `{}` exited with {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
			case.slug,
			output.status.code()
		);

		let expected_lines = parse_expected_stdout(&entry_src);
		if !expected_lines.is_empty() {
			let actual_lines: Vec<&str> = stdout.lines().collect();
			assert_eq!(
				actual_lines, expected_lines,
				"stdout mismatch for example `{}`",
				case.slug
			);
		}
	}
}

fn collect_example_cases(examples_dir: &Path) -> Vec<ExampleCase> {
	let mut entries: Vec<PathBuf> = fs::read_dir(examples_dir)
		.expect("missing examples/ directory")
		.filter_map(|e| Some(e.ok()?.path()))
		.collect();
	entries.sort();

	let mut cases = Vec::new();
	for path in entries {
		if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("rix") {
			let slug = path
				.file_stem()
				.and_then(|s| s.to_str())
				.expect("invalid example filename")
				.to_string();
			cases.push(ExampleCase {
				slug,
				entry_path: path,
				package_root: examples_dir.to_path_buf(),
			});
		} else if path.is_dir() {
			let main_rix = path.join("main.rix");
			if main_rix.is_file() {
				let slug = path
					.file_name()
					.and_then(|s| s.to_str())
					.expect("invalid example directory name")
					.to_string();
				cases.push(ExampleCase {
					slug,
					entry_path: main_rix,
					package_root: path,
				});
			}
		}
	}
	cases
}

fn build_runtime_lib(manifest_dir: &Path) -> PathBuf {
	let output = Command::new("cargo")
		.args(["build", "-p", "rix-rt"])
		.current_dir(manifest_dir)
		.output()
		.expect("failed to invoke cargo build -p rix-rt");

	assert!(
		output.status.success(),
		"failed to build rix-rt:\n{}",
		String::from_utf8_lossy(&output.stderr)
	);

	manifest_dir
		.join("target")
		.join("debug")
		.join("librix_rt.a")
}

fn compile_example(
	work_dir: &Path,
	runtime_lib: &Path,
	slug: &str,
	entry_path: &Path,
	config: &LoaderConfig,
) -> PathBuf {
	let mut sources = SourceMap::new();
	let mut diag = DiagBag::new();

	let graph = ModuleGraph::load(entry_path, config, &OsFileProvider, &mut sources, &mut diag)
		.unwrap_or_else(|| {
			panic!(
				"example `{slug}` failed module loading:\n{:#?}",
				diag.items()
			)
		});

	let checked = analyze_graph(&graph, &sources, &mut diag);

	assert!(
		!diag.has_errors(),
		"example `{slug}` failed semantic analysis:\n{:#?}",
		diag.items()
	);

	let ir_module = RixModuleBuilder::new().lower_graph(&graph, &checked);
	let qbe_il = emit_qbe(&ir_module);

	let ssa_path = work_dir.join(format!("{slug}.ssa"));
	let asm_path = work_dir.join(format!("{slug}.s"));
	let bin_path = work_dir.join(slug);

	fs::write(&ssa_path, qbe_il).expect("failed to write .ssa file");

	let qbe_out = Command::new("qbe")
		.arg("-o")
		.arg(&asm_path)
		.arg(&ssa_path)
		.output()
		.expect("failed to invoke qbe");
	assert!(
		qbe_out.status.success(),
		"qbe failed on `{slug}`:\n{}",
		String::from_utf8_lossy(&qbe_out.stderr)
	);

	let cc_out = Command::new("cc")
		.arg(&asm_path)
		.arg(runtime_lib)
		.arg("-lgc")
		.arg("-o")
		.arg(&bin_path)
		.output()
		.expect("failed to invoke cc");
	assert!(
		cc_out.status.success(),
		"cc failed on `{slug}`:\n{}",
		String::from_utf8_lossy(&cc_out.stderr)
	);

	bin_path
}

/// Extracts `// expect: <line>` assertions from a `.rix` source file, if present.
fn parse_expected_stdout(src: &str) -> Vec<&str> {
	src
		.lines()
		.filter_map(|line| line.trim().strip_prefix("// expect:"))
		.map(|expected| expected.strip_prefix(' ').unwrap_or(expected))
		.collect()
}
