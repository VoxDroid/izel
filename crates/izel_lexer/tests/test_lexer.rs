use izel_lexer::{Base, Lexer, TokenKind};
use izel_span::SourceId;

fn lex_kinds(source: &str) -> Vec<TokenKind> {
    let mut lexer = Lexer::new(source, SourceId(0));
    let mut kinds = Vec::new();

    loop {
        let token = lexer.next_token();
        if token.kind == TokenKind::Eof {
            break;
        }
        if token.kind != TokenKind::Whitespace {
            kinds.push(token.kind);
        }
    }

    kinds
}

#[test]
fn lexes_numeric_literals_across_supported_bases() {
    let kinds = lex_kinds("0b1010 0o77 0xFF 42");
    assert_eq!(
        kinds,
        vec![
            TokenKind::Int {
                base: Base::Binary,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Octal,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Hexadecimal,
                empty_int: false,
            },
            TokenKind::Int {
                base: Base::Decimal,
                empty_int: false,
            },
        ]
    );
}

#[test]
fn malformed_hex_prefix_does_not_panic_and_stream_progresses() {
    let kinds = lex_kinds("0xG");
    assert!(matches!(
        kinds.first(),
        Some(TokenKind::Int {
            base: Base::Hexadecimal,
            ..
        })
    ));
    assert!(kinds.contains(&TokenKind::Ident));
}

#[test]
fn unterminated_string_literal_is_reported_in_token_kind() {
    let kinds = lex_kinds("\"unterminated");
    assert_eq!(kinds, vec![TokenKind::Str { terminated: false }]);
}

#[test]
fn nested_block_and_doc_comments_are_tokenized() {
    let kinds = lex_kinds("/~ outer /~ nested ~/ outer ~/\n/// docs");
    let comment_count = kinds.iter().filter(|k| **k == TokenKind::Comment).count();
    assert_eq!(comment_count, 2);
}

#[test]
fn lexes_max_u128_binary_literal_without_panicking() {
    let literal = format!("0b{}", "1".repeat(128));
    let kinds = lex_kinds(&literal);

    assert_eq!(
        kinds,
        vec![TokenKind::Int {
            base: Base::Binary,
            empty_int: false,
        }]
    );
}

#[test]
fn trailing_underscore_number_still_tokenizes_as_integer_for_regression_tracking() {
    let kinds = lex_kinds("1_000_");
    assert_eq!(kinds.len(), 1);
    assert!(matches!(
        kinds.first(),
        Some(TokenKind::Int {
            base: Base::Decimal,
            ..
        })
    ));
}

#[test]
fn raw_string_with_nested_quotes_is_tokenized() {
    let kinds = lex_kinds(r##"r#" "quotes" "#"##);
    assert_eq!(kinds, vec![TokenKind::Str { terminated: true }]);
}

#[test]
fn multiline_interpolated_string_stays_single_token() {
    let kinds = lex_kinds("`sum: {x +\n y}`");
    assert_eq!(kinds, vec![TokenKind::InterpolatedStr { terminated: true }]);
}

#[test]
fn invalid_unicode_escape_does_not_panic_lexer() {
    let kinds = lex_kinds("\"\\u{XYZZY}\"");
    assert_eq!(kinds, vec![TokenKind::Str { terminated: false }]);
}

#[test]
fn v0740_unicode_scalar_and_escape_termination_validation() {
    assert_eq!(
        lex_kinds("\"\\u{41}\\u{1F600}\""),
        vec![TokenKind::Str { terminated: true }]
    );
    for bad in [
        "\"\\u{D800}\"",
        "\"\\u{110000}\"",
        "\"\\u{_41}\"",
        "\"\\u{0000041}\"",
        "\"\\u{}\"",
        "\"\\u{41\"",
        "\"\\x4\"",
        "\"\\\"",
    ] {
        assert_eq!(
            lex_kinds(bad),
            vec![TokenKind::Str { terminated: false }],
            "expected unterminated for {bad}"
        );
    }
    assert_eq!(
        lex_kinds("`\\x4`"),
        vec![TokenKind::InterpolatedStr { terminated: false }]
    );
    assert_eq!(
        lex_kinds("b\"\\x4\""),
        vec![TokenKind::ByteStr { terminated: false }]
    );
    assert_eq!(
        lex_kinds("'\\x4'"),
        vec![TokenKind::Char { terminated: false }]
    );
    assert_eq!(
        lex_kinds("b'\\x4'"),
        vec![TokenKind::Byte { terminated: false }]
    );
}

#[test]
fn doc_comments_at_eof_are_emitted_as_comment_tokens() {
    let kinds = lex_kinds("/// outer doc\n//! inner doc");
    let comment_count = kinds.iter().filter(|k| **k == TokenKind::Comment).count();
    assert_eq!(comment_count, 2);
}

#[test]
fn lexes_remaining_operator_and_fallback_token_paths() {
    let kinds = lex_kinds("..= ^ §");
    assert_eq!(
        kinds,
        vec![TokenKind::DotDotEq, TokenKind::Caret, TokenKind::Unknown]
    );
}

#[test]
fn lexes_byte_literal_and_byte_string_escape_paths() {
    let kinds = lex_kinds("b'\\n' b\"\\t\"");
    assert_eq!(
        kinds,
        vec![
            TokenKind::Byte { terminated: true },
            TokenKind::ByteStr { terminated: true }
        ]
    );
}

#[test]
fn raw_and_interpolated_string_edge_paths_are_tokenized() {
    let kinds = lex_kinds("`\\n` r# r#\"unterminated");
    assert_eq!(
        kinds,
        vec![
            TokenKind::InterpolatedStr { terminated: true },
            TokenKind::Ident,
            TokenKind::Pound,
            TokenKind::Str { terminated: false },
        ]
    );
}

#[test]
fn unterminated_char_and_byte_literal_paths_are_tokenized() {
    let kinds = lex_kinds("'\nb'");
    assert_eq!(
        kinds,
        vec![
            TokenKind::Char { terminated: false },
            TokenKind::Byte { terminated: false },
        ]
    );
}

#[test]
fn lone_quote_char_path_sets_unterminated_char_token() {
    let kinds = lex_kinds("'");
    assert_eq!(kinds, vec![TokenKind::Char { terminated: false }]);
}

#[test]
fn terminated_char_literal_path_is_tokenized() {
    let kinds = lex_kinds("'a'");
    assert_eq!(kinds, vec![TokenKind::Char { terminated: true }]);
}

#[test]
fn lexes_remaining_keywords_and_escaped_char_literal() {
    use izel_lexer::{Lexer, TokenKind};
    use izel_span::SourceId;

    let src = r"sole of comptime extern alias '\n'";
    let mut lexer = Lexer::new(src, SourceId(0));
    let mut kinds = Vec::new();
    loop {
        let tok = lexer.next_token();
        let kind = tok.kind;
        if kind == TokenKind::Eof {
            break;
        }
        if kind != TokenKind::Whitespace {
            kinds.push(kind);
        }
    }
    assert_eq!(
        kinds,
        vec![
            TokenKind::Sole,
            TokenKind::Of,
            TokenKind::Comptime,
            TokenKind::Extern,
            TokenKind::Alias,
            TokenKind::Char { terminated: true },
        ]
    );
}

#[test]
fn lexes_escaped_and_unterminated_byte_literals() {
    assert_eq!(
        lex_kinds("b'\\n' b'a"),
        vec![
            TokenKind::Byte { terminated: true },
            TokenKind::Byte { terminated: false },
        ]
    );
}

#[test]
fn lexes_logical_and_bitwise_bar_ampersand_operators() {
    assert_eq!(
        lex_kinds("&& || ! | & |> &~"),
        vec![
            TokenKind::And,
            TokenKind::Or,
            TokenKind::Bang,
            TokenKind::Bar,
            TokenKind::Ampersand,
            TokenKind::Pipe,
            TokenKind::AmpersandTilde,
        ]
    );
}

#[test]
fn test_v0570_empty_char_and_byte_literals_rlib() {
    let mut lex = Lexer::new("'' b'' x", SourceId(0));
    let t0 = lex.next_token();
    assert_eq!(t0.kind, TokenKind::Char { terminated: false });
    let _ws1 = lex.next_token();
    let t1 = lex.next_token();
    assert_eq!(t1.kind, TokenKind::Byte { terminated: false });
    let _ws2 = lex.next_token();
    let t2 = lex.next_token();
    assert_eq!(t2.kind, TokenKind::Ident);
}

#[test]
fn test_v0580_uppercase_radix_and_scientific_floats_rlib() {
    let mut lexer = Lexer::new("0X1A 0B11 0O17 3e2 4.5E-1 6e+2 7e+z", SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lexer.next_token();
        if t.kind == TokenKind::Eof {
            break;
        }
        if t.kind != TokenKind::Whitespace {
            toks.push(t.kind);
        }
    }
    assert_eq!(
        toks,
        vec![
            TokenKind::Int {
                base: Base::Hexadecimal,
                empty_int: false
            },
            TokenKind::Int {
                base: Base::Binary,
                empty_int: false
            },
            TokenKind::Int {
                base: Base::Octal,
                empty_int: false
            },
            TokenKind::Float,
            TokenKind::Float,
            TokenKind::Float,
            TokenKind::Int {
                base: Base::Decimal,
                empty_int: false
            },
            TokenKind::Ident,
            TokenKind::Plus,
            TokenKind::Ident,
        ]
    );
}

#[test]
fn test_v0620_rlib_interpolated_string_nested_backtick() {
    use izel_lexer::{Lexer, TokenKind};
    use izel_span::SourceId;
    let src = "let s = `outer {`inner`}`";
    let mut lexer = Lexer::new(src, SourceId(0));
    let mut found = false;
    loop {
        let tok = lexer.next_token();
        if matches!(tok.kind, TokenKind::InterpolatedStr { terminated: true }) {
            found = true;
        }
        if matches!(tok.kind, TokenKind::Eof) {
            break;
        }
    }
    assert!(found);
}

#[test]
fn test_v0630_interpolated_string_quoted_delimiters() {
    for src in [
        "`{\"}\"}`",
        "`{\"`\"}`",
        "`{'`'}`",
        "`{'}'}`",
        "`\"outside\" 'c' {a}`",
    ] {
        let mut lexer = Lexer::new(src, SourceId(0));
        let tok = lexer.next_token();
        assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
        assert_eq!(tok.span.hi.0 as usize, src.len());
    }
}

#[test]
fn test_v0640_interpolated_string_skips_comments_integration() {
    for src in [
        "`a/b`",
        "`{a / b}`",
        "`{1 // } `\n + 2}`",
        "`{1 /~ } ` ~/ + 2}`",
    ] {
        let mut lexer = Lexer::new(src, SourceId(0));
        let tok = lexer.next_token();
        assert_eq!(tok.kind, TokenKind::InterpolatedStr { terminated: true });
        assert_eq!(tok.span.hi.0 as usize, src.len());
    }
}

#[test]
fn test_v0650_interpolated_string_raw_strings_integration() {
    for src in [
        "`{r\"a\\\"}`",
        "`{r#\"a\"}`\"#}`",
        "`{bar\"x\" + _r\"y\"}`",
        "`{r + 1}`",
    ] {
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let tok = lexer.next_token();
        assert_eq!(
            tok.kind,
            izel_lexer::TokenKind::InterpolatedStr { terminated: true }
        );
        assert_eq!(tok.span.hi.0 as usize, src.len());
    }
}

#[test]
fn test_v0710_rlib_interpolated_raw_byte_string() {
    let src = r#"`prefix {br"a\"} suffix`"#;
    let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let tok = lexer.next_token();
    assert_eq!(
        tok.kind,
        izel_lexer::TokenKind::InterpolatedStr { terminated: true }
    );
}

#[test]
fn test_v0720_raw_byte_strings_and_interpolated_backslash() {
    let mut lex = Lexer::new(
        r##"br"hello\n" br#"a"b"# br#x br "ok" br"unterm"##,
        SourceId(0),
    );
    let mut toks = Vec::new();
    loop {
        let t = lex.next_token();
        if t.kind == TokenKind::Eof {
            break;
        }
        if t.kind != TokenKind::Whitespace {
            toks.push(t.kind);
        }
    }
    assert_eq!(toks[0], TokenKind::ByteStr { terminated: true });
    assert_eq!(toks[1], TokenKind::ByteStr { terminated: true });
    assert_eq!(toks[2], TokenKind::Ident);
    assert_eq!(toks[3], TokenKind::Pound);
    assert_eq!(toks[4], TokenKind::Ident);
    assert_eq!(toks[5], TokenKind::Ident);
    assert_eq!(toks[6], TokenKind::Str { terminated: true });
    assert_eq!(toks[7], TokenKind::ByteStr { terminated: false });

    // Backslash inside {...} does not eat the closing brace
    let mut lex2 = Lexer::new(r#"`a \n {x \} b`"#, SourceId(0));
    let t4 = lex2.next_token();
    assert_eq!(t4.kind, TokenKind::InterpolatedStr { terminated: true });
}

#[test]
fn test_v0750_nested_interpolated_and_byte_escape_validation() {
    // Nested invalid/unterminated literals inside interpolated strings propagate terminated=false
    for bad in [
        r#"`{"\x4"}`"#,
        r#"`{'\x4'}`"#,
        r#"`{r#"unterm}`"#,
        r#"`{`unterm}`"#,
    ] {
        let mut lex = Lexer::new(bad, SourceId(0));
        let tok = lex.next_token();
        assert_eq!(
            tok.kind,
            TokenKind::InterpolatedStr { terminated: false },
            "expected terminated=false for {bad}"
        );
    }

    // Byte strings and byte literals reject \u{...} and non-ASCII characters
    for bad_bs in [r#"b"\u{41}""#, "b\"é\""] {
        let mut lex = Lexer::new(bad_bs, SourceId(0));
        assert_eq!(
            lex.next_token().kind,
            TokenKind::ByteStr { terminated: false },
            "expected ByteStr terminated=false for {bad_bs}"
        );
    }
    for bad_b in [r#"b'\u{41}'"#, "b'é'"] {
        let mut lex = Lexer::new(bad_b, SourceId(0));
        assert_eq!(
            lex.next_token().kind,
            TokenKind::Byte { terminated: false },
            "expected Byte terminated=false for {bad_b}"
        );
    }
    let mut good_bs = Lexer::new(r#"b"\x41""#, SourceId(0));
    assert_eq!(
        good_bs.next_token().kind,
        TokenKind::ByteStr { terminated: true }
    );
    let mut good_b = Lexer::new("b'A'", SourceId(0));
    assert_eq!(
        good_b.next_token().kind,
        TokenKind::Byte { terminated: true }
    );

    // Nested interpolated string with invalid escape propagates terminated: false
    let mut lexer = Lexer::new(r#"`outer {`inner \q`}`"#, SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::InterpolatedStr { terminated: false }
    );
}

#[test]
fn test_v0760_rlib_raw_and_nested_byte_literals_validate_ascii() {
    let mut l_ok = Lexer::new(r##"br#"ok"#"##, SourceId(0));
    assert_eq!(
        l_ok.next_token().kind,
        TokenKind::ByteStr { terminated: true }
    );
    let mut l_bad = Lexer::new("br#\"é\"#", SourceId(0));
    assert_eq!(
        l_bad.next_token().kind,
        TokenKind::ByteStr { terminated: false }
    );
    for valid in [
        r#"`{b"ok"}`"#,
        r#"`{b'a'}`"#,
        r##"`{br#"ok"#}`"##,
        r#"`{r"é"}`"#,
    ] {
        let mut lexer = Lexer::new(valid, SourceId(0));
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::InterpolatedStr { terminated: true },
            "expected valid for {valid}"
        );
    }
    for invalid in [
        "`{b\"é\"}`",
        "`{b'é'}`",
        "`{br#\"é\"#}`",
        r#"`{b"\u{41}"}`"#,
    ] {
        let mut lexer = Lexer::new(invalid, SourceId(0));
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::InterpolatedStr { terminated: false },
            "expected invalid for {invalid}"
        );
    }
}

#[test]
fn test_v0770_interpolated_escapes_and_char_byte_recovery() {
    for valid in [r"`\{not_interp\}`", r"`a \` b`"] {
        let mut lexer = Lexer::new(valid, SourceId(0));
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::InterpolatedStr { terminated: true },
            "expected valid interpolated escape for {valid}"
        );
    }

    // Multi-char and multi-byte literals resync at closing quote
    let mut lexer = Lexer::new("'ab' ok", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::Char { terminated: false }
    );
    assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
    assert_eq!(lexer.next_token().kind, TokenKind::Ident);

    let mut lexer = Lexer::new("b'ab' ok", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::Byte { terminated: false }
    );
    assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
    assert_eq!(lexer.next_token().kind, TokenKind::Ident);

    // Unterminated multi-char/byte hitting newline stops at newline
    let mut lexer = Lexer::new("'ab\nok", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::Char { terminated: false }
    );
    assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
    assert_eq!(lexer.next_token().kind, TokenKind::Ident);

    let mut lexer = Lexer::new("b'ab\nok", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::Byte { terminated: false }
    );
    assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
    assert_eq!(lexer.next_token().kind, TokenKind::Ident);

    // Immediate newline after b' stops without consuming the newline
    let mut lexer = Lexer::new("b'\nok", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::Byte { terminated: false }
    );
    assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
    assert_eq!(lexer.next_token().kind, TokenKind::Ident);
}

#[test]
fn test_v0780_crlf_char_byte_guards_and_unmatched_interp_brace() {
    // Immediate CR/CRLF after ' or b' stops without consuming \r
    for src in ["'\r\nok", "'ab\r\nok"] {
        let mut lexer = Lexer::new(src, SourceId(0));
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::Char { terminated: false }
        );
        assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
        assert_eq!(lexer.next_token().kind, TokenKind::Ident);
    }
    for src in ["b'\r\nok", "b'ab\r\nok"] {
        let mut lexer = Lexer::new(src, SourceId(0));
        assert_eq!(
            lexer.next_token().kind,
            TokenKind::Byte { terminated: false }
        );
        assert_eq!(lexer.next_token().kind, TokenKind::Whitespace);
        assert_eq!(lexer.next_token().kind, TokenKind::Ident);
    }
    // Unmatched '}' in interpolated string reports terminated: false
    let mut lexer = Lexer::new("`hello } world`", SourceId(0));
    assert_eq!(
        lexer.next_token().kind,
        TokenKind::InterpolatedStr { terminated: false }
    );
}
