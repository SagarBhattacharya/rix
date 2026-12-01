use thiserror::Error;

use crate::diagnostics::Diagnostic;
use crate::parser::frontend::ast::Span;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LoadError {
	#[error("cannot find module `{path}` (searched {searched})")]
	ModuleNotFound {
		path: String,
		searched: String,
		span: Span,
	},

	#[error("cannot resolve `{path}`: `RIX_PACKAGE_PATH` environment variable is not set")]
	PackageRootUnset { path: String, span: Span },

	#[error("import cycle detected: {cycle}")]
	ImportCycle { cycle: String, span: Span },

	#[error("failed to read module `{path}`: {reason}")]
	IoError {
		path: String,
		reason: String,
		span: Span,
	},
}

impl From<LoadError> for Diagnostic {
	fn from(err: LoadError) -> Self {
		let msg = err.to_string();
		let span = match err {
			LoadError::ModuleNotFound { span, .. }
			| LoadError::PackageRootUnset { span, .. }
			| LoadError::ImportCycle { span, .. }
			| LoadError::IoError { span, .. } => span,
		};
		Diagnostic::error(msg, span)
	}
}
