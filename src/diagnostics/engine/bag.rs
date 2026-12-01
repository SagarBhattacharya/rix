use crate::diagnostics::engine::source::FileId;
use crate::parser::frontend::ast::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
	Error,
	Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubLabel {
	pub file: FileId,
	pub span: Span,
	pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
	pub severity: Severity,
	pub message: String,
	pub file: FileId,
	pub primary: Span,
	pub labels: Vec<SubLabel>,
}

impl Diagnostic {
	pub fn error(message: impl Into<String>, primary: Span) -> Self {
		Self {
			severity: Severity::Error,
			message: message.into(),
			file: FileId::default(),
			primary,
			labels: Vec::new(),
		}
	}

	pub fn warning(message: impl Into<String>, primary: Span) -> Self {
		Self {
			severity: Severity::Warning,
			message: message.into(),
			file: FileId::default(),
			primary,
			labels: Vec::new(),
		}
	}

	pub fn in_file(mut self, file: FileId) -> Self {
		self.file = file;
		for label in &mut self.labels {
			label.file = file;
		}
		self
	}

	pub fn with_label(mut self, span: Span, message: impl Into<String>) -> Self {
		self.labels.push(SubLabel {
			file: self.file,
			span,
			message: message.into(),
		});
		self
	}

	pub fn with_label_in(mut self, file: FileId, span: Span, message: impl Into<String>) -> Self {
		self.labels.push(SubLabel {
			file,
			span,
			message: message.into(),
		});
		self
	}
}

#[derive(Debug, Default, Clone)]
pub struct DiagBag {
	current_file: FileId,
	items: Vec<Diagnostic>,
}

impl DiagBag {
	pub fn new() -> Self {
		Self::default()
	}

	#[inline]
	pub fn set_current_file(&mut self, file: FileId) {
		self.current_file = file;
	}

	#[inline]
	pub fn current_file(&self) -> FileId {
		self.current_file
	}

	#[inline]
	pub fn push(&mut self, diag: Diagnostic) {
		self.items.push(diag);
	}

	#[inline]
	pub fn emit(&mut self, err: impl Into<Diagnostic>) {
		self.items.push(err.into().in_file(self.current_file));
	}

	#[inline]
	pub fn emit_in(&mut self, file: FileId, err: impl Into<Diagnostic>) {
		self.items.push(err.into().in_file(file));
	}

	#[inline]
	pub fn err(&mut self, message: impl Into<String>, primary: Span) {
		self.push(Diagnostic::error(message, primary).in_file(self.current_file));
	}

	#[inline]
	pub fn err_with_note(
		&mut self,
		message: impl Into<String>,
		primary: Span,
		note_span: Span,
		note_msg: impl Into<String>,
	) {
		self.push(
			Diagnostic::error(message, primary)
				.in_file(self.current_file)
				.with_label(note_span, note_msg),
		);
	}

	#[inline]
	pub fn warn(&mut self, message: impl Into<String>, primary: Span) {
		self.push(Diagnostic::warning(message, primary).in_file(self.current_file));
	}

	#[inline]
	pub fn extend(&mut self, other: DiagBag) {
		self.items.extend(other.items);
	}

	#[inline]
	pub fn has_errors(&self) -> bool {
		self.items.iter().any(|d| d.severity == Severity::Error)
	}

	#[inline]
	pub fn error_count(&self) -> usize {
		self
			.items
			.iter()
			.filter(|d| d.severity == Severity::Error)
			.count()
	}

	#[inline]
	pub fn items(&self) -> &[Diagnostic] {
		&self.items
	}

	#[inline]
	pub fn into_items(self) -> Vec<Diagnostic> {
		self.items
	}
}
