use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;

fn lex_all(src: &str) -> Vec<izel_lexer::Token> {
    let mut lexer = Lexer::new(src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lexer.next_token();
        let eof = t.kind == TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    toks
}

#[test]
fn wave7_rlib_ast_lower_coverage() {
    let cases = [
        "const K: i64 = 10\nshape Pt<T> { x: T, y: T }\nchoice Opt<T> { Some(T), None }\nward Show { forge show(self) -> str }",
        "forge f(x: i64 = 1) -> i64 !io { let ~a = x; a = a + 1; given a > 0 { give a } else { give 0 } }",
        "forge g(xs: [i64]) -> i64 { zone z { raw { let v = 1; } } match xs { [h, ..t] => h, _ => 0 } }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let m = Lowerer::new(src).lower_module(&root);
        assert!(!m.items.is_empty());
    }
}
