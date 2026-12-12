//! Types and utilities for high-fidelity error reporting.

use codespan_reporting::diagnostic::{Diagnostic as CsDiagnostic, Label as CsLabel};
pub use codespan_reporting::diagnostic::{LabelStyle, Severity};
use izel_span::Span;

pub type Diagnostic = CsDiagnostic<izel_span::SourceId>;
pub type Label = CsLabel<izel_span::SourceId>;

pub fn error(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error().with_message(msg)
}

pub fn warning(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::warning().with_message(msg)
}

pub fn note(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::note().with_message(msg)
}

pub fn help(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::help().with_message(msg)
}

pub fn primary_label(span: Span, msg: impl Into<String>) -> Label {
    Label::primary(span.source_id, span.lo.0 as usize..span.hi.0 as usize).with_message(msg)
}

pub fn secondary_label(span: Span, msg: impl Into<String>) -> Label {
    Label::secondary(span.source_id, span.lo.0 as usize..span.hi.0 as usize).with_message(msg)
}

/// Render a diagnostic to a plain UTF-8 string (suitable for LSP, WASM playground, and tests).
pub fn render_to_string(source_map: &izel_span::SourceMap, diagnostic: &Diagnostic) -> String {
    use codespan_reporting::term;
    use codespan_reporting::term::termcolor::Buffer;

    let mut buffer = Buffer::no_color();
    let config = term::Config::default();
    if let Err(err) = term::emit(&mut buffer, &config, source_map, diagnostic) {
        return format!("failed to render diagnostic: {err}");
    }
    String::from_utf8_lossy(buffer.as_slice()).into_owned()
}

pub fn emit(source_map: &izel_span::SourceMap, diagnostic: &Diagnostic) {
    use codespan_reporting::term;
    use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};

    let writer = StandardStream::stderr(ColorChoice::Auto);
    let config = term::Config::default();
    let mut lock = writer.lock();

    if let Err(err) = term::emit(&mut lock, &config, source_map, diagnostic) {
        eprintln!("failed to emit diagnostic: {err}");
    }
}

/// Accumulates diagnostics across compilation phases.
#[derive(Debug, Default, Clone)]
pub struct DiagnosticBag {
    diagnostics: Vec<Diagnostic>,
}

impl DiagnosticBag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn len(&self) -> usize {
        self.diagnostics.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter()
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| matches!(d.severity, Severity::Error | Severity::Bug))
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    pub fn render_all(&self, source_map: &izel_span::SourceMap) -> String {
        self.diagnostics
            .iter()
            .map(|d| render_to_string(source_map, d))
            .collect::<Vec<_>>()
            .join("")
    }

    pub fn clear(&mut self) {
        self.diagnostics.clear();
    }
}
