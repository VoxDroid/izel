use izel_diagnostics::{
    emit, error, help, note, primary_label, render_to_string, secondary_label, warning,
    DiagnosticBag, Severity,
};
use izel_span::{BytePos, SourceId, SourceMap, Span};

#[test]
fn builders_and_rendering_work() {
    let mut sm = SourceMap::new();
    let id = sm.add(
        "demo.iz".to_string(),
        "forge main() -> int { give 0 }".to_string(),
    );
    let span = Span::new(BytePos(0), BytePos(5), id);

    let err = error("unexpected token")
        .with_code("E001")
        .with_labels(vec![
            primary_label(span, "here"),
            secondary_label(Span::new(BytePos(6), BytePos(10), id), "in main"),
        ])
        .with_notes(vec!["check syntax".to_string()]);
    let warn = warning("unused variable");
    let n = note("additional info");
    let h = help("try prefixing with `_`");

    assert_eq!(err.severity, Severity::Error);
    assert_eq!(warn.severity, Severity::Warning);
    assert_eq!(n.severity, Severity::Note);
    assert_eq!(h.severity, Severity::Help);

    let rendered = render_to_string(&sm, &err);
    assert!(rendered.contains("error[E001]: unexpected token"));
    assert!(rendered.contains("demo.iz:1:1"));
    assert!(rendered.contains("check syntax"));

    emit(&sm, &err);

    // Invalid SourceId exercises the error fallback paths cleanly
    let bad_span = Span::new(BytePos(0), BytePos(1), SourceId(999));
    let bad_diag = error("bad source").with_labels(vec![primary_label(bad_span, "missing")]);
    emit(&sm, &bad_diag);
    let bad_rendered = render_to_string(&sm, &bad_diag);
    assert!(bad_rendered.contains("failed to render diagnostic:"));

    let mut bag = DiagnosticBag::new();
    assert!(bag.is_empty());
    assert!(!bag.has_errors());
    bag.push(warn);
    assert!(!bag.has_errors());
    assert_eq!(bag.warning_count(), 1);
    bag.push(err);
    assert!(bag.has_errors());
    assert_eq!(bag.error_count(), 1);
    assert_eq!(bag.len(), 2);
    assert_eq!(bag.iter().count(), 2);
    let all = bag.render_all(&sm);
    assert!(all.contains("unused variable"));
    assert!(all.contains("unexpected token"));
    bag.clear();
    assert!(bag.is_empty());
}
