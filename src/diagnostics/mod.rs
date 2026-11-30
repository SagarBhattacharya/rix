#![allow(unused_imports)]

mod bag;
mod load;
mod parse;
mod render;
mod semantic;
mod source;

pub use bag::{DiagBag, Diagnostic, Severity, SubLabel};
pub use load::LoadError;
pub use parse::ParseError;
pub use render::render_diagnostics;
pub use semantic::SemaError;
pub use source::{FileId, SourceBuffer, SourceMap};
