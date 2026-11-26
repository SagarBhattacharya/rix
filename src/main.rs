use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ariadne::{Color, Label, Report, ReportKind, Source};
use clap::{Parser as CliParser, Subcommand};
use thiserror::Error;

use rix::backend::codegen::emit_qbe;
use rix::backend::rix_ir::lower::RixModuleBuilder;
use rix::diag::{DiagBag, Diagnostic, Severity};
use rix::frontend::ast::AstRepo;
use rix::frontend::parser::engine::Parser;
use rix::frontend::semantic;

#[derive(CliParser)]
#[command(name = "rix", about = "The rix programming language compiler")]
struct Cli {
	#[command(subcommand)]
	command: Commands,
}

#[derive(Subcommand)]
enum Commands {
	/// Compile and execute a `.rix` source file
	Run {
		/// Path to the `.rix` source file
		file: PathBuf,
		/// Print lowered SSA IR before QBE codegen
		#[arg(long)]
		emit_ir: bool,
		/// Print generated QBE IL (.ssa)
		#[arg(long)]
		emit_ssa: bool,
	},
}

#[derive(Debug, Error)]
enum CompileError {
	#[error("expected a `.rix` source file, got `{}`", .0.display())]
	InvalidExtension(PathBuf),

	#[error("invalid file name `{}`", .0.display())]
	InvalidFileName(PathBuf),

	#[error("I/O error on `{path}`: {source}")]
	Io {
		path: PathBuf,
		#[source]
		source: io::Error,
	},

	#[error("compilation aborted due to {0} error(s)")]
	DiagnosticsFailed(usize),

	#[error("`{step}` failed:\n{stderr}")]
	ToolFailed { step: String, stderr: String },
}

fn main() -> ExitCode {
	let cli = Cli::parse();

	match cli.command {
		Commands::Run {
			file,
			emit_ir,
			emit_ssa,
		} => match run_file(&file, emit_ir, emit_ssa) {
			Ok(code) => ExitCode::from(code),
			Err(err) => {
				eprintln!("error: {err}");
				ExitCode::FAILURE
			}
		},
	}
}

fn run_file(source_path: &Path, emit_ir: bool, emit_ssa: bool) -> Result<u8, CompileError> {
	if source_path.extension().and_then(|s| s.to_str()) != Some("rix") {
		return Err(CompileError::InvalidExtension(source_path.to_path_buf()));
	}

	let slug = source_path
		.file_stem()
		.and_then(|s| s.to_str())
		.ok_or_else(|| CompileError::InvalidFileName(source_path.to_path_buf()))?;

	let src = fs::read_to_string(source_path).map_err(|source| CompileError::Io {
		path: source_path.to_path_buf(),
		source,
	})?;

	let out_dir = Path::new("out");
	fs::create_dir_all(out_dir).map_err(|source| CompileError::Io {
		path: out_dir.to_path_buf(),
		source,
	})?;

	let runtime_lib = ensure_runtime_lib()?;
	let filename = source_path.to_string_lossy();
	let bin_path = compile_source(
		out_dir,
		&runtime_lib,
		&filename,
		slug,
		&src,
		emit_ir,
		emit_ssa,
	)?;

	let status = Command::new(&bin_path)
		.status()
		.map_err(|source| CompileError::Io {
			path: bin_path.clone(),
			source,
		})?;

	Ok(status.code().unwrap_or(1) as u8)
}

fn ensure_runtime_lib() -> Result<PathBuf, CompileError> {
	let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
	let mut cmd = Command::new("cargo");
	cmd.args(["build", "-p", "rix-rt"])
		.current_dir(manifest_dir);

	#[cfg(not(debug_assertions))]
	cmd.arg("--release");

	run_cmd(&mut cmd, "build rix-rt")?;

	let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
	Ok(manifest_dir.join("target").join(profile).join("librix_rt.a"))
}

fn compile_source(
	out_dir: &Path,
	runtime_obj: &Path,
	filename: &str,
	slug: &str,
	src: &str,
	emit_ir: bool,
	emit_ssa: bool,
) -> Result<PathBuf, CompileError> {
	let mut ast = AstRepo::new();
	let mut diag = DiagBag::new();

	let mut parser = Parser::from_source(src, &mut ast, &mut diag);
	let program = parser.parse_program();

	// Run semantic analysis even if parse errors occurred so independent
	// errors across valid items are reported together, then abort if any error exists.
	let resolved = semantic::analyze(&ast, &program, &mut diag);

	if diag.has_errors() {
		render_diagnostics(filename, src, diag.items());
		return Err(CompileError::DiagnosticsFailed(diag.error_count()));
	}

	let ir_module = RixModuleBuilder::new().lower(&ast, &resolved, &program);

	if emit_ir {
		println!("=== Core SSA IR ({slug}) ===\n{ir_module}");
	}

	let qbe_il = emit_qbe(&ir_module);
	if emit_ssa {
		println!("=== QBE IL ({slug}.ssa) ===\n{qbe_il}");
	}

	let ssa_path = out_dir.join(format!("{slug}.ssa"));
	let asm_path = out_dir.join(format!("{slug}.s"));
	let bin_path = out_dir.join(slug);

	fs::write(&ssa_path, qbe_il).map_err(|source| CompileError::Io {
		path: ssa_path.clone(),
		source,
	})?;

	run_cmd(
		Command::new("qbe").arg("-o").arg(&asm_path).arg(&ssa_path),
		&format!("qbe {slug}"),
	)?;

	run_cmd(
		Command::new("cc")
			.arg(&asm_path)
			.arg(runtime_obj)
			.arg("-lgc")
			.arg("-o")
			.arg(&bin_path),
		&format!("link {slug}"),
	)?;

	Ok(bin_path)
}

fn render_diagnostics(filename: &str, src: &str, diagnostics: &[Diagnostic]) {
	let source = Source::from(src);
	for diag in diagnostics {
		let primary_range = (diag.primary.start as usize)..(diag.primary.end as usize);
		let (kind, primary_color) = match diag.severity {
			Severity::Error => (ReportKind::Error, Color::Red),
			Severity::Warning => (ReportKind::Warning, Color::Yellow),
		};

		let mut report = Report::build(kind, (filename, primary_range.clone()))
			.with_message(&diag.message)
			.with_label(
				Label::new((filename, primary_range))
					.with_message(&diag.message)
					.with_color(primary_color),
			);

		for sub in &diag.labels {
			let sub_range = (sub.span.start as usize)..(sub.span.end as usize);
			report = report.with_label(
				Label::new((filename, sub_range))
					.with_message(&sub.message)
					.with_color(Color::Blue),
			);
		}

		report.finish().eprint((filename, &source)).ok();
	}
}

fn run_cmd(cmd: &mut Command, step: &str) -> Result<(), CompileError> {
	let output = cmd.output().map_err(|source| CompileError::Io {
		path: PathBuf::from(step),
		source,
	})?;

	if !output.status.success() {
		return Err(CompileError::ToolFailed {
			step: step.to_string(),
			stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
		});
	}
	Ok(())
}