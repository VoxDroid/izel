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
fn wave7_rlib_parser_coverage() {
    let cases = [
        "const A: i64 = 1 + 2 * 3 - 4 / 2 % 3\nconst B: bool = true && false || !false",
        "shape Pt<T> { x: T, y: T }\nchoice Res<T, E> { Ok(T), Err(E) }\nward Show { forge show(self) -> str }",
        "forge f(x: i64 = 1, ..rest: i64) -> i64 !io !pure { let ~a = x; a += 1; given a > 0 { give a } else { give 0 } }",
        "forge g() -> i64 { zone z { raw { let p = 1; } } seek { give 1 } catch e { give 0 } }",
        "forge h(xs: [i64]) -> i64 { while false { break } loop { continue } for x in xs { x } match xs { [a, ..rest] => a, _ => 0 } }",
        "forge broken(x: /* c */ raw) -> { let = ; give\n }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let _ = p.parse_source_file();
    }
}
