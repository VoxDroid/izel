//! v0.28.0 Continuous Fuzzing & Zero-Panic Frontend Stress Gate.
//!
//! Deterministically exercises `izel_lexer` -> `izel_parser` -> `izel_resolve` ->
//! `izel_ast_lower` -> `izel_typeck` across hundreds of seeded fuzz inputs,
//! grammar-directed mutations, delimiter bombs, and malformed edge cases to
//! guarantee zero compiler panics or infinite loops.

use std::collections::HashMap;

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9e3779b97f4a7c15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

fn run_frontend_no_panic(source: &str) {
    let source_id = izel_span::SourceId(0);
    let mut lexer = izel_lexer::Lexer::new(source, source_id);
    let mut tokens = Vec::new();
    let max_tokens = source.len().saturating_mul(4).saturating_add(64);
    for _ in 0..max_tokens {
        let token = lexer.next_token();
        let is_eof = token.kind == izel_lexer::TokenKind::Eof;
        tokens.push(token);
        if is_eof {
            break;
        }
    }
    assert!(
        tokens
            .last()
            .is_some_and(|t| t.kind == izel_lexer::TokenKind::Eof),
        "lexer failed to reach Eof within bounded steps"
    );

    let owned = source.to_string();
    let mut parser = izel_parser::Parser::new(tokens, owned.clone());
    let cst = parser.parse_source_file();

    let mut resolver = izel_resolve::Resolver::new(None);
    resolver.resolve_source_file(&cst, &owned);

    let ast_lowerer = izel_ast_lower::Lowerer::new(&owned);
    let ast = ast_lowerer.lower_module(&cst);

    let mut typeck = izel_typeck::TypeChecker::with_builtins();
    typeck.span_to_def = resolver.def_ids.clone();
    typeck.check_project(&ast, HashMap::new());
}

#[test]
fn fuzz_lexer_random_ascii_and_utf8_never_panics() {
    let alphabet: &[&str] = &[
        "a",
        "z",
        "0",
        "9",
        "_",
        " ",
        "\t",
        "\n",
        "\r\n",
        "\"",
        "'",
        "/",
        "//",
        "/*",
        "*/",
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        ";",
        ":",
        ",",
        ".",
        "+",
        "-",
        "*",
        "%",
        "=",
        "==",
        "!=",
        "<",
        "<=",
        ">",
        ">=",
        "&&",
        "||",
        "!",
        "~",
        "@",
        "->",
        "=>",
        "::",
        "#",
        "?",
        "\\",
        "λ",
        "⬡",
        "日本語",
        "🦀",
        "\0",
    ];
    let mut rng = XorShift64::new(0x2800_1e4e_5eed);
    for _ in 0..400 {
        let len = rng.next_usize(128) + 1;
        let mut s = String::with_capacity(len * 2);
        for _ in 0..len {
            s.push_str(alphabet[rng.next_usize(alphabet.len())]);
        }
        let source_id = izel_span::SourceId(0);
        let mut lexer = izel_lexer::Lexer::new(&s, source_id);
        let mut count = 0usize;
        let limit = s.len() * 4 + 64;
        loop {
            let tok = lexer.next_token();
            count += 1;
            if tok.kind == izel_lexer::TokenKind::Eof {
                break;
            }
            assert!(count <= limit, "lexer infinite loop on fuzz input");
        }
    }
}

#[test]
fn fuzz_parser_token_soup_and_nested_delimiters_never_panics() {
    let vocab: &[&str] = &[
        "forge",
        "let",
        "~",
        "give",
        "given",
        "else",
        "while",
        "zone",
        "ward",
        "draw",
        "match",
        "form",
        "enum",
        "trait",
        "impl",
        "raw",
        "proof",
        "true",
        "false",
        "int",
        "i32",
        "bool",
        "str",
        "f64",
        "!io",
        "!alloc",
        "@requires",
        "@ensures",
        "main",
        "x",
        "y",
        "0",
        "1",
        "42",
        "\"hi\"",
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        ";",
        ":",
        ",",
        "->",
        "=",
        "+",
        "-",
        "*",
        "/",
        "==",
        "<=",
        "&&",
        "||",
        "\n",
    ];
    let mut rng = XorShift64::new(0x2800_ba5e_f00d);
    for _ in 0..250 {
        let count = rng.next_usize(48) + 1;
        let mut s = String::new();
        for _ in 0..count {
            s.push_str(vocab[rng.next_usize(vocab.len())]);
            s.push(' ');
        }
        run_frontend_no_panic(&s);
    }

    // Bounded nested delimiter stress
    for depth in [16usize, 32, 48] {
        let open_parens = "(".repeat(depth);
        let close_parens = ")".repeat(depth);
        let expr_prog = format!(
            "forge main() -> int {{ give {}42{}; }}",
            open_parens, close_parens
        );
        run_frontend_no_panic(&expr_prog);

        let open_braces = "{ ".repeat(depth);
        let close_braces = " }".repeat(depth);
        let block_prog = format!(
            "forge main() -> int {{ {}let x = 1;{} give 0; }}",
            open_braces, close_braces
        );
        run_frontend_no_panic(&block_prog);
    }
}

#[test]
fn fuzz_full_frontend_pipeline_mutations_never_panic() {
    let seeds: &[&str] = &[
        r#"forge add(a: int, b: int) -> int { give a + b; }
forge main() -> int { let ~x = add(1, 2); given x > 0 { x = x + 1; } else { x = 0; } give x; }"#,
        r#"@requires(n >= 0)
@ensures(result >= 0)
forge sq(n: int) -> int { give n * n; }
forge main() -> int { zone s { let v = sq(6); } give 0; }"#,
        r#"ward w { forge f(x: int) -> int { while x > 0 { give x - 1; } give 0; } }
forge main() -> int !io { give f(3); }"#,
    ];

    let mut rng = XorShift64::new(0x2800_d1ff_cafe);
    for seed in seeds {
        let bytes = seed.as_bytes();
        // Prefix truncations across every byte boundary (UTF-8 safe)
        for (idx, _) in seed.char_indices() {
            run_frontend_no_panic(&seed[..idx]);
        }
        // Random single- and multi-byte ASCII mutations
        for _ in 0..80 {
            let mut mutated = bytes.to_vec();
            let edits = rng.next_usize(4) + 1;
            for _ in 0..edits {
                if mutated.is_empty() {
                    break;
                }
                let pos = rng.next_usize(mutated.len());
                mutated[pos] = (rng.next_usize(95) + 32) as u8;
            }
            let s = String::from_utf8_lossy(&mutated);
            run_frontend_no_panic(&s);
        }
    }
}

#[test]
fn fuzz_edge_case_corpus_zero_panic() {
    let cases = [
        "",
        "   \t\n\r\n  ",
        "\u{FEFF}forge main() -> int { give 0; }",
        "/* unterminated block comment",
        "// trailing comment without newline",
        "forge main() -> int { let s = \"unterminated",
        "forge main() -> int { let x = 999999999999999999999999999999999; give 0; }",
        "forge main() -> int { let x = 1 + + + * / % ; give ; }",
        "@@@@@@@@@requires((((((",
        "draw / / / ;;; ward { { { zone { { {",
        "forge () -> { give }",
        "let ~ = ; while { } given { } else { }",
    ];
    for case in cases {
        run_frontend_no_panic(case);
    }
}
