use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;
use izel_typeck::TypeChecker;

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
fn wave7_rlib_typeck_coverage() {
    let cases = [
        "forge pick(x: i64) -> i64 { give x }\nforge pick<T>(x: T) -> T { give x }\nforge main() -> i64 { give pick(1) }",
        "shape Pt { x: i64, y: i64 }\nchoice Opt { Some(i64), None }\nforge f(p: Pt, o: Opt) -> i64 { match o { Opt::Some(v) => v + p.x, Opt::None => p.y } }",
        "forge eff() -> i64 !io { give 1 }\nforge bad_eff() -> i64 { give eff() }",
        "forge err() -> i64 { let x: i64 = true; give x }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let ast = Lowerer::new(src).lower_module(&root);
        let mut tc = TypeChecker::new();
        tc.check_ast(&ast);
    }
}
