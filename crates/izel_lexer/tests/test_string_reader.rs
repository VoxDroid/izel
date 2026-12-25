use izel_lexer::cursor::Cursor;
use izel_lexer::string_reader::eat_escape;

fn remainder_after_escape(input_after_backslash: &str) -> char {
    let mut cursor = Cursor::new(input_after_backslash);
    eat_escape(&mut cursor, true);
    cursor.first()
}

#[test]
fn simple_escapes_consume_single_character() {
    assert_eq!(remainder_after_escape("nX"), 'X');
    assert_eq!(remainder_after_escape("rX"), 'X');
    assert_eq!(remainder_after_escape("tX"), 'X');
    assert_eq!(remainder_after_escape("\\X"), 'X');
    assert_eq!(remainder_after_escape("\"X"), 'X');
    assert_eq!(remainder_after_escape("'X"), 'X');
    assert_eq!(remainder_after_escape("0X"), 'X');
}

#[test]
fn unicode_escape_consumes_braced_hex_sequence_when_present() {
    assert_eq!(remainder_after_escape("u{41}X"), 'X');
    assert_eq!(remainder_after_escape("u{4_1}X"), 'X');
}

#[test]
fn unicode_escape_without_closing_brace_leaves_cursor_at_first_invalid_char() {
    assert_eq!(remainder_after_escape("u{41X"), 'X');
}

#[test]
fn unicode_escape_without_open_brace_consumes_only_u() {
    assert_eq!(remainder_after_escape("uX"), 'X');
}

#[test]
fn hex_escape_consumes_up_to_two_hex_digits() {
    assert_eq!(remainder_after_escape("x4fX"), 'X');
    assert_eq!(remainder_after_escape("x4X"), 'X');
}

#[test]
fn hex_escape_with_non_hex_followup_stops_immediately() {
    assert_eq!(remainder_after_escape("xZX"), 'Z');
}

#[test]
fn unknown_escape_consumes_escape_codepoint_only() {
    assert_eq!(remainder_after_escape("qX"), 'X');
}

#[test]
fn eat_escape_reports_valid_vs_invalid_escapes() {
    for valid in [
        "n", "r", "t", "\\", "'", "\"", "0", "x4f", "u{1F600}", "u{4_1}",
    ] {
        let mut cursor = izel_lexer::cursor::Cursor::new(valid);
        assert!(
            eat_escape(&mut cursor, true),
            "expected valid escape: {valid}"
        );
    }
    for invalid in ["q", "x", "x4", "xZ", "u{}", "u{___}", "u{123", "uX", ""] {
        let mut cursor = izel_lexer::cursor::Cursor::new(invalid);
        assert!(
            !eat_escape(&mut cursor, true),
            "expected invalid escape: {invalid}"
        );
    }
}

#[test]
fn eat_escape_rejects_unicode_when_disallowed() {
    let mut cursor = izel_lexer::cursor::Cursor::new("u{41}");
    assert!(!eat_escape(&mut cursor, false));
}

#[test]
fn eat_escape_enforces_ascii_range_for_unicode_hex_escapes() {
    let mut c1 = izel_lexer::cursor::Cursor::new("x7f");
    assert!(eat_escape(&mut c1, true));
    let mut c2 = izel_lexer::cursor::Cursor::new("x80");
    assert!(!eat_escape(&mut c2, true));
    let mut c3 = izel_lexer::cursor::Cursor::new("xFF");
    assert!(!eat_escape(&mut c3, true));
    let mut c4 = izel_lexer::cursor::Cursor::new("xFF");
    assert!(eat_escape(&mut c4, false));
}
