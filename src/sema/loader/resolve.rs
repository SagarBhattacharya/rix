use std::path::{Component, Path, PathBuf};

use crate::diagnostics::{DiagBag, LoadError};
use crate::parser::frontend::ast::Span;

use super::config::LoaderConfig;
use super::provider::FileProvider;

pub(super) struct ResolvedTarget {
	pub fs_path: PathBuf,
	pub display_name: String,
	pub canonical_path: String,
}

enum ImportNamespace {
	Std,
	Package,
	Local,
}

pub(super) fn resolve_import(
	config: &LoaderConfig,
	provider: &dyn FileProvider,
	entry_root: &Path,
	importer_path: &Path,
	raw_path: &str,
	span: Span,
	diag: &mut DiagBag,
) -> Option<ResolvedTarget> {
	let (base_dir, rel_subpath, namespace) =
		if let Some(rest) = strip_namespace_prefix(raw_path, "std") {
			let root = config
				.std_root
				.clone()
				.unwrap_or_else(|| PathBuf::from("std"));

			(root, rest, ImportNamespace::Std)
		} else if let Some(rest) = strip_namespace_prefix(raw_path, "package") {
			let Some(root) = config.package_root.clone() else {
				diag.emit(LoadError::PackageRootUnset {
					path: raw_path.to_string(),
					span,
				});
				return None;
			};

			(root, rest, ImportNamespace::Package)
		} else {
			let parent = importer_path
				.parent()
				.map(Path::to_path_buf)
				.unwrap_or_else(|| PathBuf::from("."));

			(parent, raw_path, ImportNamespace::Local)
		};

	let stem_path = if rel_subpath.is_empty() {
		base_dir
	} else {
		base_dir.join(rel_subpath)
	};

	let file_candidate = append_rix_extension(&stem_path);
	let mod_candidate = stem_path.join("mod.rix");

	for candidate in [&file_candidate, &mod_candidate] {
		if provider.is_file(candidate)
			&& let Ok(canon) = provider.canonicalize(candidate)
		{
			let canonical_path = match namespace {
				ImportNamespace::Std => {
					format_prefixed_module("std", rel_subpath)
				}
				ImportNamespace::Package => {
					format_prefixed_module("pkg", rel_subpath)
				}
				ImportNamespace::Local => {
					format_local_module(entry_root, &stem_path)
				}
			};

			return Some(ResolvedTarget {
				fs_path: canon,
				display_name: format!("{raw_path}.rix"),
				canonical_path,
			});
		}
	}

	let searched = format!(
		"`{}` or `{}`",
		file_candidate.display(),
		mod_candidate.display()
	);

	diag.emit(LoadError::ModuleNotFound {
		path: raw_path.to_string(),
		searched,
		span,
	});

	None
}

fn strip_namespace_prefix<'a>(
	path: &'a str,
	prefix: &str,
) -> Option<&'a str> {
	if path == prefix {
		Some("")
	} else {
		path.strip_prefix(prefix)
			.and_then(|rest| rest.strip_prefix('/'))
	}
}

fn append_rix_extension(path: &Path) -> PathBuf {
	let mut os = path.as_os_str().to_os_string();
	os.push(".rix");
	PathBuf::from(os)
}

fn format_prefixed_module(prefix: &str, rel_subpath: &str) -> String {
	let mut out = String::from(prefix);

	for comp in Path::new(rel_subpath).components() {
		if let Component::Normal(seg) = comp {
			out.push('$');
			out.push_str(&seg.to_string_lossy());
		}
	}

	out
}

fn format_local_module(entry_root: &Path, stem_path: &Path) -> String {
	let normalized = normalize_path(stem_path);

	let rel = normalized
		.strip_prefix(entry_root)
		.unwrap_or(normalized.as_path());

	let mut parts = Vec::new();

	for comp in rel.components() {
		match comp {
			Component::Normal(seg) => {
				parts.push(seg.to_string_lossy().into_owned());
			}
			Component::ParentDir => parts.push("up".to_string()),
			_ => {}
		}
	}

	if parts.is_empty() {
		"module".to_string()
	} else {
		parts.join("$")
	}
}

pub(super) fn normalize_path(path: &Path) -> PathBuf {
	let mut out = PathBuf::new();

	for comp in path.components() {
		match comp {
			Component::CurDir => {}
			Component::ParentDir => {
				out.pop();
			}
			other => out.push(other),
		}
	}

	out
}