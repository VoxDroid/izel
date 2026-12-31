//! Types and utilities for high-fidelity error reporting, structured diagnostic codes,
//! and machine-applicable fixits.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use codespan_reporting::diagnostic::{Diagnostic as CsDiagnostic, Label as CsLabel};
pub use codespan_reporting::diagnostic::{LabelStyle, Severity};
use izel_span::Span;

pub type Diagnostic = CsDiagnostic<izel_span::SourceId>;
pub type Label = CsLabel<izel_span::SourceId>;

/// Broad compiler phase / category for a structured diagnostic code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticCategory {
    Lexer,
    Parser,
    Resolver,
    TypeChecker,
    BorrowChecker,
    Lint,
}

impl DiagnosticCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lexer => "lexer",
            Self::Parser => "parser",
            Self::Resolver => "resolver",
            Self::TypeChecker => "typeck",
            Self::BorrowChecker => "borrow",
            Self::Lint => "lint",
        }
    }
}

/// Metadata entry for a stable `E0xxx` or `W0xxx` diagnostic code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagnosticCode {
    pub code: &'static str,
    pub title: &'static str,
    pub category: DiagnosticCategory,
    pub explanation: &'static str,
}

/// Complete catalog of stable Izel compiler error (`E0xxx`) and lint warning (`W0xxx`) codes.
pub const DIAGNOSTIC_CATALOG: &[DiagnosticCode] = &[
    // Lexer errors (E0001..E0009)
    DiagnosticCode {
        code: "E0001",
        title: "Unterminated string literal",
        category: DiagnosticCategory::Lexer,
        explanation: "A string literal was opened with `\"` but reached the end of the file before a closing `\"`. Add the missing closing quote or escape embedded quotes with `\\\"`.",
    },
    DiagnosticCode {
        code: "E0002",
        title: "Invalid numeric literal",
        category: DiagnosticCategory::Lexer,
        explanation: "A numeric literal contained invalid digits, radix prefix, or suffix. Check integer/float syntax (e.g., `42`, `0xff`, `3.14`).",
    },
    DiagnosticCode {
        code: "E0003",
        title: "Unknown token or character",
        category: DiagnosticCategory::Lexer,
        explanation: "The lexer encountered a character or symbol sequence that is not valid in Izel source code.",
    },
    // Parser errors (E0101..E0109)
    DiagnosticCode {
        code: "E0101",
        title: "Unexpected token",
        category: DiagnosticCategory::Parser,
        explanation: "The parser encountered a token that is not valid in this grammatical position. Check for missing semicolons, braces, or keywords.",
    },
    DiagnosticCode {
        code: "E0102",
        title: "Expected expression",
        category: DiagnosticCategory::Parser,
        explanation: "An expression was expected here, such as a literal, identifier, call, or block.",
    },
    DiagnosticCode {
        code: "E0103",
        title: "Expected type annotation",
        category: DiagnosticCategory::Parser,
        explanation: "A type annotation (such as `i64`, `str`, `bool`, or a named `shape`) was expected here.",
    },
    DiagnosticCode {
        code: "E0104",
        title: "Invalid contract annotation",
        category: DiagnosticCategory::Parser,
        explanation: "A `@requires`, `@ensures`, or `@invariant` contract clause is malformed or missing its boolean predicate.",
    },
    // Resolver errors (E0201..E0209)
    DiagnosticCode {
        code: "E0201",
        title: "Unresolved symbol",
        category: DiagnosticCategory::Resolver,
        explanation: "The referenced identifier could not be resolved in the current scope. Check spelling or import the module with `draw`.",
    },
    DiagnosticCode {
        code: "E0202",
        title: "Duplicate definition",
        category: DiagnosticCategory::Resolver,
        explanation: "Another item with the same name is already defined in this scope.",
    },
    DiagnosticCode {
        code: "E0203",
        title: "Unresolved module import",
        category: DiagnosticCategory::Resolver,
        explanation: "The module referenced by `draw` could not be found in the project or standard library.",
    },
    // Typechecker errors (E0301..E0310)
    DiagnosticCode {
        code: "E0301",
        title: "Type mismatch",
        category: DiagnosticCategory::TypeChecker,
        explanation: "An expression's inferred type does not match the expected type required by its context, assignment, or parameter.",
    },
    DiagnosticCode {
        code: "E0302",
        title: "Undefined variable or function",
        category: DiagnosticCategory::TypeChecker,
        explanation: "The variable, function (`forge`), or type name is not defined in the current lexical scope or imported modules.",
    },
    DiagnosticCode {
        code: "E0303",
        title: "Argument count mismatch",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A function call supplied a different number of arguments than declared in the `forge` signature.",
    },
    DiagnosticCode {
        code: "E0304",
        title: "Invalid operator for operand types",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A unary or binary operator cannot be applied to operands of the given types.",
    },
    DiagnosticCode {
        code: "E0305",
        title: "Return type mismatch",
        category: DiagnosticCategory::TypeChecker,
        explanation: "The value returned via `give` or tail expression does not match the `forge`'s declared return type.",
    },
    DiagnosticCode {
        code: "E0306",
        title: "Unknown shape field or type",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A field access, literal, or pattern referenced a field or `shape` that does not exist.",
    },
    DiagnosticCode {
        code: "E0307",
        title: "Effect violation",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A `forge` performed an effectful operation (such as `io`, `net`, `fs`, or `alloc`) that is not listed in its `!effect` clause.",
    },
    DiagnosticCode {
        code: "E0308",
        title: "Contract verification error",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A `@requires`, `@ensures`, or `@invariant` predicate did not typecheck as `bool` or failed static verification.",
    },
    DiagnosticCode {
        code: "E0309",
        title: "Witness or refinement check error",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A witness proof or refinement type constraint could not be satisfied.",
    },
    DiagnosticCode {
        code: "E0310",
        title: "Generic or weave constraint error",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A generic type argument, `weave` implementation, or associated type does not satisfy the required bounds.",
    },
    // Borrow checker errors (E0401..E0404)
    DiagnosticCode {
        code: "E0401",
        title: "Use of moved value",
        category: DiagnosticCategory::BorrowChecker,
        explanation: "A value was moved out of a binding and then used again. Borrow it instead or clone it before moving.",
    },
    DiagnosticCode {
        code: "E0402",
        title: "Conflicting borrow",
        category: DiagnosticCategory::BorrowChecker,
        explanation: "A value cannot be borrowed mutably while another active mutable or immutable borrow exists.",
    },
    DiagnosticCode {
        code: "E0403",
        title: "Assignment to immutable binding",
        category: DiagnosticCategory::BorrowChecker,
        explanation: "Attempted to mutate a binding that was not declared mutable (`var` / `let mut`).",
    },
    DiagnosticCode {
        code: "E0404",
        title: "Escaping zone reference",
        category: DiagnosticCategory::BorrowChecker,
        explanation: "A reference allocated inside a `zone` arena cannot escape the lifetime of that `zone` block.",
    },
    // Linter warnings (W0001..W0011)
    DiagnosticCode {
        code: "W0001",
        title: "Non-snake_case forge name",
        category: DiagnosticCategory::Lint,
        explanation: "By convention, `forge` function names in Izel use `snake_case` (e.g., `compute_sum` rather than `computeSum`).",
    },
    DiagnosticCode {
        code: "W0002",
        title: "Empty forge body",
        category: DiagnosticCategory::Lint,
        explanation: "A `forge` body contains no statements or tail expression. Remove it or implement its body.",
    },
    DiagnosticCode {
        code: "W0003",
        title: "Non-PascalCase type name",
        category: DiagnosticCategory::Lint,
        explanation: "Type declarations (`shape`, `scroll`, `weave`, `dual`) should start with an uppercase letter in `PascalCase`.",
    },
    DiagnosticCode {
        code: "W0004",
        title: "Duplicate parameter name",
        category: DiagnosticCategory::Lint,
        explanation: "A `forge` declares two parameters with the same name, shadowing the earlier parameter.",
    },
    DiagnosticCode {
        code: "W0005",
        title: "Empty zone block",
        category: DiagnosticCategory::Lint,
        explanation: "A `zone` arena block has an empty body and performs no allocations or work.",
    },
    DiagnosticCode {
        code: "W0006",
        title: "Redundant self-assignment",
        category: DiagnosticCategory::Lint,
        explanation: "Assigning a variable to itself (`x = x`) has no effect and is usually a typo.",
    },
    DiagnosticCode {
        code: "W0007",
        title: "Unreachable statement after `give`",
        category: DiagnosticCategory::Lint,
        explanation: "Statements placed after an unconditional `give` expression can never execute.",
    },
    DiagnosticCode {
        code: "W0008",
        title: "Redundant boolean literal comparison",
        category: DiagnosticCategory::Lint,
        explanation: "Comparing a boolean expression directly to `true` or `false` (e.g., `flag == true`) can be simplified to `flag` or `!flag`.",
    },
    DiagnosticCode {
        code: "W0009",
        title: "Unused local variable",
        category: DiagnosticCategory::Lint,
        explanation: "A local variable was bound with `let` but never read. Prefix its name with `_` if intentionally unused.",
    },
    DiagnosticCode {
        code: "W0010",
        title: "Dead or duplicate import",
        category: DiagnosticCategory::Lint,
        explanation: "A `draw` import is duplicated or never referenced in this module. Remove the unused `draw` statement.",
    },
    DiagnosticCode {
        code: "W0011",
        title: "Over-specified effect clause",
        category: DiagnosticCategory::Lint,
        explanation: "A `forge` declares an effect in its `!effect` clause that is not exercised by any operation in its body.",
    },
    DiagnosticCode {
        code: "E-REQ-0",
        title: "Contract precondition (@requires) violation",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A call site or proof obligation failed a statically checked `@requires` contract precondition under `--check-contracts`.",
    },
    DiagnosticCode {
        code: "E-ENS-0",
        title: "Contract postcondition (@ensures) violation",
        category: DiagnosticCategory::TypeChecker,
        explanation: "A function return path failed a statically checked `@ensures` contract postcondition under `--check-contracts`.",
    },
];

/// Look up a diagnostic code entry by its stable identifier (e.g. `"E0301"`, `"W0009"`).
pub fn lookup_code(code: &str) -> Option<&'static DiagnosticCode> {
    if let Some(entry) = DIAGNOSTIC_CATALOG.iter().find(|entry| entry.code == code) {
        return Some(entry);
    }
    let normalized = if let Some(rest) = code.strip_prefix("E-REQ-") {
        (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())).then_some("E-REQ-0")
    } else if let Some(rest) = code.strip_prefix("E-ENS-") {
        (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())).then_some("E-ENS-0")
    } else {
        None
    }?;
    DIAGNOSTIC_CATALOG
        .iter()
        .find(|entry| entry.code == normalized)
}

/// Infer a stable `E0xxx` diagnostic code from an untagged compiler error message.
/// Return the explicit diagnostic code when present, or infer one from the message.
pub fn resolved_code(diag: &Diagnostic) -> &str {
    diag.code
        .as_deref()
        .unwrap_or_else(|| infer_error_code(&diag.message))
}

pub fn infer_error_code(msg: &str) -> &'static str {
    let lower = msg.to_ascii_lowercase();
    let has_word = |word: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|w| w == word)
    };
    let is_ident_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let has_phrase = |phrase: &str| {
        let bytes = lower.as_bytes();
        lower.match_indices(phrase).any(|(idx, _)| {
            let before_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
            let end = idx + phrase.len();
            let after_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
            before_ok && after_ok
        })
    };
    let has_using_call = || {
        let bytes = lower.as_bytes();
        lower.match_indices("using").any(|(idx, _)| {
            let before_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
            if !before_ok {
                return false;
            }
            let rest = &lower[idx + 5..];
            rest.trim_start_matches([' ', '\t']).starts_with('(')
        })
    };
    let is_field_shape_variant =
        has_word("field") || has_word("fields") || has_word("shape") || has_word("variant");
    if has_word("zone")
        && [
            "escape",
            "escapes",
            "escaped",
            "escaping",
            "converge",
            "converges",
            "converged",
            "converging",
        ]
        .iter()
        .any(|w| has_word(w))
    {
        "E0404"
    } else if has_word("moved") || has_phrase("use after move") {
        "E0401"
    } else if has_word("borrow")
        || has_word("borrowed")
        || has_word("borrows")
        || has_word("aliased")
        || has_phrase("return reference to local")
    {
        "E0402"
    } else if is_field_shape_variant
        && (has_phrase("not found")
            || has_word("undefined")
            || has_word("unknown")
            || has_word("unresolved"))
    {
        "E0306"
    } else if has_word("undefined")
        || has_phrase("unknown identifier")
        || has_phrase("not found")
        || has_word("unresolved")
    {
        "E0302"
    } else if has_word("immutable") {
        "E0403"
    } else if has_word("effect") || has_word("effects") || has_using_call() {
        "E0307"
    } else if has_word("contract")
        || has_word("contracts")
        || has_phrase("@requires")
        || has_phrase("@ensures")
    {
        "E0308"
    } else if has_word("witness")
        || has_word("witnesses")
        || has_word("refinement")
        || has_word("refinements")
    {
        "E0309"
    } else if has_word("generic") || has_word("generics") || has_word("weave") || has_word("trait")
    {
        "E0310"
    } else if has_word("argument")
        || has_word("arguments")
        || has_word("arity")
        || (has_word("expects") && (has_word("arg") || has_word("args")))
    {
        "E0303"
    } else if has_word("return") || has_word("returns") || has_word("give") {
        "E0305"
    } else if is_field_shape_variant {
        "E0306"
    } else if has_word("operator")
        || has_word("operators")
        || has_word("binary")
        || has_word("unary")
    {
        "E0304"
    } else if has_word("duplicate") || has_word("duplicates") {
        "E0202"
    } else if has_phrase("unterminated string") {
        "E0001"
    } else if has_phrase("unexpected token") {
        "E0101"
    } else {
        "E0301"
    }
}

/// A single byte-span replacement edit within a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub span: Span,
    pub replacement: String,
}

/// A machine-applicable fixit consisting of one or more non-overlapping [`TextEdit`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixit {
    pub title: String,
    pub code: String,
    pub edits: Vec<TextEdit>,
    pub is_preferred: bool,
}

impl Fixit {
    pub fn single(
        title: impl Into<String>,
        code: impl Into<String>,
        span: Span,
        replacement: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            code: code.into(),
            edits: vec![TextEdit {
                span,
                replacement: replacement.into(),
            }],
            is_preferred: true,
        }
    }

    pub fn multi(title: impl Into<String>, code: impl Into<String>, edits: Vec<TextEdit>) -> Self {
        Self {
            title: title.into(),
            code: code.into(),
            edits,
            is_preferred: true,
        }
    }
}

/// Apply a [`Fixit`] to `source`, returning the updated source text.
/// Edits are sorted in descending byte-offset order so multi-edit fixits preserve spans.
/// Out-of-bounds or overlapping edits are safely skipped.
pub fn apply_fixit(source: &str, fixit: &Fixit) -> String {
    let mut edits = fixit.edits.clone();
    edits.sort_by_key(|a| std::cmp::Reverse(a.span.lo.0));

    let mut out = source.to_string();
    let mut last_lo = usize::MAX;
    for edit in edits {
        let lo = edit.span.lo.0 as usize;
        let hi = edit.span.hi.0 as usize;
        if lo <= hi
            && hi <= out.len()
            && hi <= last_lo
            && out.is_char_boundary(lo)
            && out.is_char_boundary(hi)
        {
            out.replace_range(lo..hi, &edit.replacement);
            last_lo = lo;
        }
    }
    out
}

pub fn error(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error().with_message(msg.into())
}

pub fn error_with_code(code: impl Into<String>, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error()
        .with_code(code.into())
        .with_message(msg.into())
}

pub fn warning(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::warning().with_message(msg.into())
}

pub fn warning_with_code(code: impl Into<String>, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::warning()
        .with_code(code.into())
        .with_message(msg.into())
}

pub fn note(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::note().with_message(msg.into())
}

pub fn help(msg: impl Into<String>) -> Diagnostic {
    Diagnostic::help().with_message(msg.into())
}

pub fn primary_label(span: Span, msg: impl Into<String>) -> Label {
    Label::primary(span.source_id, span.lo.0 as usize..span.hi.0 as usize).with_message(msg.into())
}

pub fn secondary_label(span: Span, msg: impl Into<String>) -> Label {
    Label::secondary(span.source_id, span.lo.0 as usize..span.hi.0 as usize)
        .with_message(msg.into())
}

/// Render a diagnostic to a plain UTF-8 string (suitable for LSP, WASM playground, and tests).
pub fn render_to_string(source_map: &izel_span::SourceMap, diagnostic: &Diagnostic) -> String {
    use codespan_reporting::term;
    use codespan_reporting::term::termcolor::Buffer;

    let mut buffer = Buffer::no_color();
    let config = term::Config::default();
    if let Err(err) = term::emit_to_write_style(&mut buffer, &config, source_map, diagnostic) {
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

    if let Err(err) = term::emit_to_write_style(&mut lock, &config, source_map, diagnostic) {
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

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v029_coverage_tests {
    use super::*;

    #[test]
    fn test_diagnostic_category_as_str_and_infer_error_code_all_branches() {
        assert_eq!(DiagnosticCategory::Lexer.as_str(), "lexer");
        assert_eq!(DiagnosticCategory::Parser.as_str(), "parser");
        assert_eq!(DiagnosticCategory::Resolver.as_str(), "resolver");
        assert_eq!(DiagnosticCategory::TypeChecker.as_str(), "typeck");
        assert_eq!(DiagnosticCategory::BorrowChecker.as_str(), "borrow");
        assert_eq!(DiagnosticCategory::Lint.as_str(), "lint");

        assert_eq!(infer_error_code("use after move of x"), "E0401");
        assert_eq!(infer_error_code("cannot borrow mutably"), "E0402");
        assert_eq!(
            infer_error_code("cannot assign to immutable binding"),
            "E0403"
        );
        assert_eq!(infer_error_code("value escapes zone arena"), "E0404");
        assert_eq!(infer_error_code("missing effect !io"), "E0307");
        assert_eq!(infer_error_code("failed @requires contract"), "E0308");
        assert_eq!(infer_error_code("missing refinement witness"), "E0309");
        assert_eq!(infer_error_code("trait weave bound unsatisfied"), "E0310");
        assert_eq!(infer_error_code("wrong argument arity"), "E0303");
        assert_eq!(infer_error_code("invalid return give type"), "E0305");
        assert_eq!(infer_error_code("unknown shape field"), "E0306");
        assert_eq!(infer_error_code("invalid binary operator"), "E0304");
        assert_eq!(infer_error_code("undefined symbol foo"), "E0302");
        assert_eq!(infer_error_code("duplicate definition of bar"), "E0202");
        assert_eq!(infer_error_code("unterminated string literal"), "E0001");
        assert_eq!(infer_error_code("unexpected token }"), "E0101");
        assert_eq!(infer_error_code("type mismatch"), "E0301");
    }

    #[test]
    fn test_fixit_single_and_multi_and_diagnostic_builders() {
        let sp = Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(4),
            izel_span::SourceId(0),
        );
        let f1 = Fixit::single("Fix one", "W0001", sp, "let _x");
        assert_eq!(f1.edits.len(), 1);
        assert!(f1.is_preferred);
        let f2 = Fixit::multi(
            "Fix multi",
            "W0002",
            vec![
                TextEdit {
                    span: sp,
                    replacement: "a".into(),
                },
                TextEdit {
                    span: Span::new(
                        izel_span::BytePos(5),
                        izel_span::BytePos(8),
                        izel_span::SourceId(0),
                    ),
                    replacement: "b".into(),
                },
            ],
        );
        assert_eq!(f2.edits.len(), 2);
        assert_eq!(f2.code, "W0002");
    }

    #[test]
    fn test_v0291_apply_fixit_skips_invalid_ranges() {
        let fix = Fixit {
            title: "invalid".to_string(),
            code: "E0001".to_string(),
            edits: vec![TextEdit {
                span: Span::new(
                    izel_span::BytePos(10),
                    izel_span::BytePos(5),
                    izel_span::SourceId(0),
                ),
                replacement: "x".to_string(),
            }],
            is_preferred: true,
        };
        assert_eq!(apply_fixit("abc", &fix), "abc");
    }

    #[test]
    fn infer_error_code_and_resolved_code_cover_all_branches() {
        let cases = [
            ("use after move of x", "E0401"),
            ("value was moved here", "E0401"),
            ("cannot borrow mutably", "E0402"),
            ("aliased mutable reference", "E0402"),
            ("cannot assign to immutable binding", "E0403"),
            ("zone value cannot escape", "E0404"),
            ("zone allocation ok", "E0301"),
            ("missing effect IO", "E0307"),
            ("requires using(IO)", "E0307"),
            ("requires using (IO)", "E0307"),
            ("contract violation", "E0308"),
            ("@requires failed", "E0308"),
            ("@ensures failed", "E0308"),
            ("witness proof missing", "E0309"),
            ("refinement failed", "E0309"),
            ("generic bound unsatisfied", "E0310"),
            ("weave mismatch", "E0310"),
            ("trait bound not met", "E0310"),
            ("wrong number of arguments", "E0303"),
            ("arity mismatch", "E0303"),
            ("function expects 2 arg", "E0303"),
            ("function expects nothing", "E0301"),
            ("return type mismatch", "E0305"),
            ("give value incompatible", "E0305"),
            ("unknown field foo", "E0306"),
            ("missing shape bar", "E0306"),
            ("unknown variant Baz", "E0306"),
            ("invalid operator +", "E0304"),
            ("binary op mismatch", "E0304"),
            ("unary op mismatch", "E0304"),
            ("undefined variable x", "E0302"),
            ("unknown identifier y", "E0302"),
            ("symbol not found", "E0302"),
            ("unresolved path", "E0302"),
            ("duplicate definition", "E0202"),
            ("unterminated string literal", "E0001"),
            ("unexpected token ';'", "E0101"),
            ("some other type error", "E0301"),
        ];
        for (msg, expected) in cases {
            assert_eq!(infer_error_code(msg), expected, "msg={}", msg);
        }

        let explicit = error_with_code("E9999", "custom");
        assert_eq!(resolved_code(&explicit), "E9999");
        let inferred = error("duplicate symbol");
        assert_eq!(resolved_code(&inferred), "E0202");
    }

    #[test]
    fn apply_fixit_skips_invalid_ranges_and_non_char_boundaries() {
        let mk = |lo: u32, hi: u32| {
            izel_span::Span::new(
                izel_span::BytePos(lo),
                izel_span::BytePos(hi),
                izel_span::SourceId(0),
            )
        };
        let src = "a\u{00e9}b";
        let fx = Fixit::multi(
            "edge ranges",
            "E0001",
            vec![
                TextEdit {
                    span: mk(3, 2),
                    replacement: "X".into(),
                },
                TextEdit {
                    span: mk(0, 99),
                    replacement: "X".into(),
                },
                TextEdit {
                    span: mk(2, 3),
                    replacement: "X".into(),
                },
                TextEdit {
                    span: mk(1, 2),
                    replacement: "X".into(),
                },
                TextEdit {
                    span: mk(3, 4),
                    replacement: "B".into(),
                },
                TextEdit {
                    span: mk(1, 4),
                    replacement: "Y".into(),
                },
            ],
        );
        let out = apply_fixit(src, &fx);
        assert_eq!(out, "a\u{00e9}B");
    }

    #[test]
    fn test_v0580_zone_non_convergence_maps_to_e0404() {
        assert_eq!(
            infer_error_code(
                "Zone/reference flow analysis did not converge (possible unbalanced zone loop)"
            ),
            "E0404"
        );
    }

    #[test]
    fn test_v0590_zone_escape_precedes_borrow_and_move() {
        assert_eq!(
            infer_error_code("cannot borrow value escaping zone"),
            "E0404"
        );
        assert_eq!(
            infer_error_code("moved value fails to converge in zone"),
            "E0404"
        );
    }

    #[test]
    fn test_v0600_ereq0_catalog_and_whole_word_zone() {
        assert!(lookup_code("E-REQ-0").is_some());
        assert_ne!(
            infer_error_code("invalid timezone escape sequence"),
            "E0404"
        );
    }

    #[test]
    fn test_v0620_return_local_ref_inferred_as_e0402() {
        assert_eq!(
            infer_error_code("Cannot return reference to local variable: x"),
            "E0402"
        );
    }

    #[test]
    fn test_v0650_infer_error_code_whole_word_moved() {
        assert_eq!(infer_error_code("duplicate entry removed"), "E0202");
        assert_eq!(infer_error_code("value was moved here"), "E0401");
    }

    #[test]
    fn test_v0660_infer_error_code_whole_word_effect_give_field() {
        assert_eq!(infer_error_code("effective type mismatch"), "E0301");
        assert_eq!(infer_error_code("forgive invalid syntax"), "E0301");
        assert_eq!(infer_error_code("bitfield width mismatch"), "E0301");
        assert_eq!(infer_error_code("missing effects annotation"), "E0307");
        assert_eq!(infer_error_code("unknown fields in literal"), "E0306");
    }

    #[test]
    fn test_v0670_infer_error_code_whole_word_arg() {
        assert_eq!(infer_error_code("expects a large type"), "E0301");
        assert_eq!(infer_error_code("expects 1 arg"), "E0303");
        assert_eq!(infer_error_code("expects 2 args"), "E0303");
    }

    #[test]
    fn test_v0680_infer_error_code_whole_word_arity_and_trait() {
        assert_eq!(infer_error_code("invalid parity check"), "E0301");
        assert_eq!(infer_error_code("wrong arity in call"), "E0303");
        assert_eq!(infer_error_code("straight line mismatch"), "E0301");
        assert_eq!(infer_error_code("missing trait impl"), "E0310");
    }

    #[test]
    fn test_v0690_infer_error_code_whole_word_and_precedence() {
        assert_eq!(infer_error_code("undefined effect 'foo'"), "E0302");
        assert_eq!(infer_error_code("unaliased local value"), "E0301");
        assert_eq!(infer_error_code("interweave mismatch"), "E0301");
        assert_eq!(infer_error_code("overturned result"), "E0301");
        assert_eq!(infer_error_code("deduplicate failed"), "E0301");
        assert_eq!(infer_error_code("aliased mutable reference"), "E0402");
        assert_eq!(infer_error_code("missing weave impl"), "E0310");
        assert_eq!(infer_error_code("function returns wrong type"), "E0305");
        assert_eq!(infer_error_code("duplicates found in module"), "E0202");
    }

    #[test]
    fn test_v0700_diagnostics_e0306_and_word_boundaries() {
        assert_eq!(
            infer_error_code("field 'x' not found in shape Foo"),
            "E0306"
        );
        assert_eq!(infer_error_code("undefined shape Bar"), "E0306");
        assert_eq!(infer_error_code("unknown variant Baz"), "E0306");
        assert_eq!(infer_error_code("early_return mismatch"), "E0301");
        assert_eq!(infer_error_code("value already borrowed"), "E0402");
        assert_eq!(infer_error_code("borrows conflict"), "E0402");
        assert_eq!(infer_error_code("contracts failed"), "E0308");
        assert_eq!(infer_error_code("witnesses missing"), "E0309");
        assert_eq!(infer_error_code("refinements failed"), "E0309");
        assert_eq!(infer_error_code("generics mismatch"), "E0310");
        assert_eq!(infer_error_code("wrong arguments"), "E0303");
        assert_eq!(infer_error_code("invalid operators"), "E0304");
        assert_eq!(infer_error_code("unborrowed value"), "E0301");
    }

    #[test]
    fn test_v0710_word_bounded_classifiers_and_unresolved_field() {
        assert_eq!(infer_error_code("unresolved field foo on Bar"), "E0306");
        assert_eq!(infer_error_code("reusing(x) failed"), "E0301");
        assert_eq!(infer_error_code("fusing (a, b) failed"), "E0301");
        assert_eq!(infer_error_code("missing using(IO) effect"), "E0307");
        assert_eq!(infer_error_code("disrespects arg convention"), "E0301");
        assert_eq!(infer_error_code("value in zone escapes scope"), "E0404");
        assert_eq!(infer_error_code("zone must converge"), "E0404");
        assert_eq!(infer_error_code("zone landscape mismatch"), "E0301");
        assert_eq!(infer_error_code("error using foo"), "E0301");
    }

    #[test]
    fn test_v0720_infer_error_code_word_boundaries() {
        // Decoupled `using` + `reusing(` must not trigger E0307
        assert_ne!(infer_error_code("error using foo; reusing(x)"), "E0307");
        assert_eq!(infer_error_code("missing using(io) clause"), "E0307");
        assert_eq!(infer_error_code("missing using (io) clause"), "E0307");
        // Prefix over-match `escapade` must not trigger E0404
        assert_ne!(infer_error_code("zone escapade mismatch"), "E0404");
        assert_eq!(infer_error_code("zone reference escapes scope"), "E0404");
        // Substring `cannot found` must not trigger E0302
        assert_ne!(infer_error_code("cannot foundanything"), "E0302");
        assert_eq!(infer_error_code("symbol not found"), "E0302");
        assert_eq!(infer_error_code("using(x) syntax"), "E0307");
    }

    #[test]
    fn test_v01080_lookup_code_dynamic_contract_codes() {
        assert_eq!(lookup_code("E-REQ-0").unwrap().code, "E-REQ-0");
        assert_eq!(lookup_code("E-REQ-3").unwrap().code, "E-REQ-0");
        assert_eq!(lookup_code("E-ENS-0").unwrap().code, "E-ENS-0");
        assert_eq!(lookup_code("E-ENS-2").unwrap().code, "E-ENS-0");
        assert!(lookup_code("E-REQ-").is_none());
        assert!(lookup_code("E-REQ-abc").is_none());
        assert!(lookup_code("E-ENS-").is_none());
        assert!(lookup_code("E-ENS-xyz").is_none());
        assert!(lookup_code("E9999").is_none());
    }
}
