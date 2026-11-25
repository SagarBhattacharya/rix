use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use rix::backend::codegen::emit_qbe;
use rix::backend::lowerer::lower_program;
use rix::parser::engine::Parser;

fn main() -> ExitCode {
	let args: Vec<String> = env::args().collect();

	match args.as_slice() {
		[_, cmd, file_path] if cmd == "run" => match run_file(Path::new(file_path)) {
			Ok(code) => ExitCode::from(code),
			Err(err) => {
				eprintln!("error: {err}");
				ExitCode::FAILURE
			}
		},
		_ => {
			eprintln!("usage: rix run <file.rix>");
			ExitCode::FAILURE
		}
	}
}

fn run_file(source_path: &Path) -> Result<u8, String> {
	if source_path.extension().and_then(|s| s.to_str()) != Some("rix") {
		return Err(format!(
			"expected a `.rix` source file, got `{}`",
			source_path.display()
		));
	}

	let slug = source_path
		.file_stem()
		.and_then(|s| s.to_str())
		.ok_or_else(|| format!("invalid file name `{}`", source_path.display()))?;

	let src = fs::read_to_string(source_path)
		.map_err(|e| format!("failed to read `{}`: {e}", source_path.display()))?;

	let out_dir = Path::new("out");
	fs::create_dir_all(out_dir).map_err(|e| format!("failed to create `out/`: {e}"))?;

	let runtime_obj = ensure_runtime_obj(out_dir)?;
	let bin_path = compile_source(out_dir, &runtime_obj, slug, &src)?;

	let status = Command::new(&bin_path)
		.status()
		.map_err(|e| format!("failed to run {}: {e}", bin_path.display()))?;

	Ok(status.code().unwrap_or(1) as u8)
}

fn ensure_runtime_obj(out_dir: &Path) -> Result<PathBuf, String> {
	let runtime_src = Path::new("runtime.c");
	let runtime_obj = out_dir.join("runtime.o");

	let needs_rebuild = match (fs::metadata(runtime_src), fs::metadata(&runtime_obj)) {
		(Ok(src_meta), Ok(obj_meta)) => src_meta.modified().ok() > obj_meta.modified().ok(),
		_ => true,
	};

	if needs_rebuild {
		run_cmd(
			Command::new("cc")
				.args(["-c", "runtime.c", "-o"])
				.arg(&runtime_obj),
			"compile runtime.c",
		)?;
	}

	Ok(runtime_obj)
}

fn compile_source(
	out_dir: &Path,
	runtime_obj: &Path,
	slug: &str,
	src: &str,
) -> Result<PathBuf, String> {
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