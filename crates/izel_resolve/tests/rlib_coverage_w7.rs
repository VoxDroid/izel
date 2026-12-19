use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;
use izel_resolve::Resolver;

fn lex_all(src: &str) -> Vec<izel_lexer::Token> {
    let mut lexer = Lexer::new(src, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let is_eof = tok.kind == TokenKind::Eof;
        tokens.push(tok);
        if is_eof {
            break;
        }
    }
    tokens
}

#[test]
fn wave7_rlib_resolve_coverage() {
    let cases = [
        "shape Foo { x: i64 }\nimpl Foo { forge bar(self) -> i64 { give 1 } }\nward W { forge m() -> i64 }\nforge main() -> i64 { let ~a = 1; let b = a; give b }",
        "choice Opt { Some(i64), None }\nforge f(x: i64) -> i64 { given x > 0 { give 1 } else { give 2 } }",
        "forge u() -> i64 { give unknown_sym }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let mut r = Resolver::new(None);
        r.resolve_source_file(&root, src);
    }
}
