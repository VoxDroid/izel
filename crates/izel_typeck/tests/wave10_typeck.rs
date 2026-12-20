use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_parser::Parser;
use izel_span::SourceId;
use izel_typeck::TypeChecker;

#[test]
fn wave10_typeck_rlib_echo_const_stmt() {
    let src = "echo { 1 + 2; 3 }";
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
    let cst = Parser::new(tokens, src.to_string()).parse_source_file();
    let ast_mod = Lowerer::new(src).lower_module(&cst);
    let mut tc = TypeChecker::new();
    tc.check_ast(&ast_mod);
}

#[test]
fn wave11_typeck_rlib_add_single_effect_concrete() {
    let src = "forge f() !IO { println(\"hi\"); }";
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
    let cst = Parser::new(tokens, src.to_string()).parse_source_file();
    let ast_mod = Lowerer::new(src).lower_module(&cst);
    let mut tc = TypeChecker::new();
    tc.check_ast(&ast_mod);
}
