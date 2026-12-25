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

#[test]
fn diagnostic_catalog_and_fixits_work() {
    use izel_diagnostics::{
        apply_fixit, error_with_code, infer_error_code, lookup_code, warning_with_code,
        DiagnosticCategory, Fixit, TextEdit, DIAGNOSTIC_CATALOG,
    };

    assert!(DIAGNOSTIC_CATALOG.len() >= 30);
    let e301 = lookup_code("E0301").expect("E0301 should exist");
    assert_eq!(e301.category, DiagnosticCategory::TypeChecker);
    let w009 = lookup_code("W0009").expect("W0009 should exist");
    assert_eq!(w009.category, DiagnosticCategory::Lint);
    assert!(lookup_code("Z9999").is_none());

    assert_eq!(infer_error_code("use of moved value x"), "E0401");
    assert_eq!(infer_error_code("effect io not declared"), "E0307");
    assert_eq!(infer_error_code("undefined identifier foo"), "E0302");
    assert_eq!(infer_error_code("type mismatch: expected i32"), "E0301");

    let e = error_with_code("E0301", "mismatch");
    assert_eq!(e.code.as_deref(), Some("E0301"));
    let w = warning_with_code("W0009", "unused");
    assert_eq!(w.code.as_deref(), Some("W0009"));

    // Multi-edit fixit applied safely in descending offset order
    let source = "forge myFunc() { myFunc(); }";
    let fixit = Fixit::multi(
        "Rename `myFunc` to `my_func`",
        "W0001",
        vec![
            TextEdit {
                span: Span::new(BytePos(6), BytePos(12), SourceId(0)),
                replacement: "my_func".to_string(),
            },
            TextEdit {
                span: Span::new(BytePos(17), BytePos(23), SourceId(0)),
                replacement: "my_func".to_string(),
            },
        ],
    );
    assert_eq!(
        apply_fixit(source, &fixit),
        "forge my_func() { my_func(); }"
    );
}

#[test]
fn v0730_phrase_boundaries_and_horizontal_using_call() {
    let diag = |msg: &str| izel_diagnostics::Diagnostic::error().with_message(msg);
    // Newline between `using` and `(` must not trigger E0307
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("failed using\n(int)")),
        "E0301"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("missing using (io)")),
        "E0307"
    );
    // Word-bounded phrases must not false-match inside larger words
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("reuse after movement")),
        "E0301"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("use after move detected")),
        "E0401"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("cannot return reference to local")),
        "E0402"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("@requires_extra failed")),
        "E0301"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("@requires failed")),
        "E0308"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("unterminated string literal")),
        "E0001"
    );
    assert_eq!(
        izel_diagnostics::resolved_code(&diag("unexpected token ';'")),
        "E0101"
    );
}
