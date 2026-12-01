use std::convert::Infallible;
use std::fmt::{self, Display};
use std::sync::Arc;

use crate::diagnostics::engine::bag::{Diagnostic, Severity};
use crate::diagnostics::engine::source::{FileId, SourceBuffer, SourceMap};
use ariadne::{Cache, Color, Label, Report, ReportKind, Source};

struct SourceMapCache<'a> {
	map: &'a SourceMap,
	empty: Source<SourceBuffer>,
}

impl Cache<FileId> for SourceMapCache<'_> {
	type Storage = SourceBuffer;

	fn fetch(&mut self, id: &FileId) -> Result<&Source<Self::Storage>, impl fmt::Debug> {
		Ok::<_, Infallible>(
			self
				.map
				.entry(*id)
				.map(|entry| &entry.ariadne)
				.unwrap_or(&self.empty),
		)
	}

	fn display<'b>(&self, id: &'b FileId) -> Option<impl Display + 'b> {
		let name: Arc<str> = self
			.map
			.entry(*id)
			.map(|entry| Arc::clone(&entry.name))
			.unwrap_or_else(|| Arc::from("<input>"));
		Some(name)
	}
}

pub fn render_diagnostics(sources: &SourceMap, diagnostics: &[Diagnostic]) {
	let mut cache = SourceMapCache {
		map: sources,
		empty: Source::from(SourceBuffer::from_str("")),
	};

	for diag in diagnostics {
		let primary_range = (diag.primary.start as usize)..(diag.primary.end as usize);
		let (kind, primary_color) = match diag.severity {
			Severity::Error => (ReportKind::Error, Color::Red),
			Severity::Warning => (ReportKind::Warning, Color::Yellow),
		};

		let mut report = Report::build(kind, (diag.file, primary_range.clone()))
			.with_message(&diag.message)
			.with_label(
				Label::new((diag.file, primary_range))
					.with_message(&diag.message)
					.with_color(primary_color),
			);

		for sub in &diag.labels {
			let sub_range = (sub.span.start as usize)..(sub.span.end as usize);
			report = report.with_label(
				Label::new((sub.file, sub_range))
					.with_message(&sub.message)
					.with_color(Color::Blue),
			);
		}

		report.finish().eprint(&mut cache).ok();
	}
}
