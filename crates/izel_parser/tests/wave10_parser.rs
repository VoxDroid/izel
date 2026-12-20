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
        "enum E { 123 }",
        "forge f(x:  raw { 1 }) !pure {}",
        "dual 123 {}",
        "dual shape 456 {}",
    ];
    for s in srcs {
        let t = lex(s);
        let _ = Parser::new(t, s.to_string()).parse_source_file();
    }
}
