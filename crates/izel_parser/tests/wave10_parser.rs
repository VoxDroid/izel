use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;
use izel_span::SourceId;

fn lex(src: &str) -> Vec<izel_lexer::Token> {
    let mut lexer = Lexer::new(src, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if eof {
            break;
        }
    }
    tokens
}

#[test]
fn wave10_parser_rlib_edge_branches() {
    let mut toks = lex("1 + 2");
    toks.pop();
    let _ = Parser::new(toks, "1 + 2".to_string()).parse_source_file();

    let srcs = [
        "tide E { 123 }",
        "forge f(x:  raw { 1 }) !pure {}",
        "dual 123 {}",
        "dual shape 456 {}",
        "bridge \"C\" { forge ext(); }",
        "tide Shape { Circle { r: f64 }, Point(f64, f64), 123 }",
    ];
    for s in srcs {
        let t = lex(s);
        let _ = Parser::new(t, s.to_string()).parse_source_file();
    }
    // L681 T: parse_type with leading whitespace trivia before `raw`
    let raw_src = "  raw { 1 }";
    let _ = Parser::new(lex(raw_src), raw_src.to_string()).parse_type();
}

#[test]
fn v0960_generic_args_and_array_repeat_parsing() {
    let src1 = "forge f(x: Arr<A < B>, y: Vec<Option<i32>>) -> i32 { let a = [0; 4]; let b = [1, 2]; give 0; }";
    let cst1 = Parser::new(lex(src1), src1.to_string()).parse_source_file();
    assert_eq!(cst1.kind, izel_parser::cst::NodeKind::SourceFile);
    let edge_cases = [
        "forge f(x: Arr<N >> 1>, y: Arr<M::C + 1>) -> i32 { give 0; }",
        "forge f(x: Foo<A   ",
        "forge f(x: Foo<A::>, y: Foo<A::1>) -> i32 { give 0; }",
        "forge f(x: Foo<a < (b > c), d>, y: Foo<a < b>) -> i32 { give 0; }",
        "forge f(x: Foo<a < b)) -> i32 { give 0; }",
        "forge f(x: Foo<a < b",
        "forge f(x: Foo<a < (b, c)>) -> i32 { give 0; }",
    ];
    for s in edge_cases {
        let _ = Parser::new(lex(s), s.to_string()).parse_source_file();
    }
}
