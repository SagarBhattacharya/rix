use crate::diagnostics::engine::bag::Diagnostic;
use crate::parser::frontend::ast::Span;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
	#[error("unexpected token `{raw}`")]
	UnexpectedToken { raw: String, span: Span },

	#[error("{message}")]
	ExpectedSyntax { message: &'static str, span: Span },

	#[error("invalid assignment target (expected variable, field, or index)")]
	InvalidAssignTarget { span: Span },

	#[error("unclosed `${{` in string interpolation")]
	UnclosedInterpolation { span: Span },

	#[error("unexpected trailing tokens in string interpolation")]
	TrailingInterpolationTokens { span: Span },

	#[error("expected number after `-` in pattern")]
	InvalidNegativePattern { span: Span },

	#[error("omit the `.rix` extension in import paths")]
	ExplicitRixExtension { span: Span },

	#[error("unterminated string literal")]
	UnterminatedString { span: Span },
}

impl From<ParseError> for Diagnostic {
	fn from(err: ParseError) -> Self {
		let msg = err.to_string();
		let span = match err {
			ParseError::UnexpectedToken { span, .. }
			| ParseError::ExpectedSyntax { span, .. }
			| ParseError::InvalidAssignTarget { span }
			| ParseError::UnclosedInterpolation { span }
			| ParseError::TrailingInterpolationTokens { span }
			| ParseError::ExplicitRixExtension { span }
			| ParseError::UnterminatedString { span }
			| ParseError::InvalidNegativePattern { span } => span,
		};
		Diagnostic::error(msg, span)
	}
}
