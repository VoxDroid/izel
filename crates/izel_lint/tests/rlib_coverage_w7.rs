use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_lint::{
    to_snake_case, BooleanComparisonLint, DeadImportLint, DuplicateParamLint, EmptyForgeBodyLint,
    EmptyZoneLint, LintManager, NoOpLint, OverSpecifiedEffectLint, PascalCaseTypeLint,
    SelfAssignLint, SnakeCaseForgeLint, UnreachableAfterGiveLint, UnusedVariableLint,
};
use izel_parser::Parser;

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
fn wave7_rlib_lint_coverage() {
    assert_eq!(to_snake_case("CamelCase"), "camel_case");
    let mut mgr = LintManager::new();
    mgr.add(NoOpLint);
    mgr.add(SnakeCaseForgeLint);
    mgr.add(EmptyForgeBodyLint);
    mgr.add(PascalCaseTypeLint);
    mgr.add(DuplicateParamLint);
    mgr.add(EmptyZoneLint);
    mgr.add(SelfAssignLint);
    mgr.add(UnreachableAfterGiveLint);
    mgr.add(BooleanComparisonLint);
    mgr.add(UnusedVariableLint);
    mgr.add(DeadImportLint);
    mgr.add(OverSpecifiedEffectLint);

    let cases = [
        "import foo::bar\nshape bad_shape { a: i64 }\nforge BadName(x: i64, x: i64) -> i64 !io { let unused = 1; x = x; given x == true { give 1; let dead = 2; } zone z {} give 0 }",
        "forge empty() -> i64 {}",
        "forge ok(a: i64) -> i64 { let b = a; give b }",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let root = p.parse_source_file();
        let ast = Lowerer::new(src).lower_module(&root);
        let diags = mgr.run(&ast);
        let _ = diags.len();
    }
}

#[test]
fn wave8_rlib_lint_remaining_three_branches() {
    let mut mgr = LintManager::new();
    mgr.add(EmptyForgeBodyLint);
    mgr.add(OverSpecifiedEffectLint);
    let src = r#"
forge tail_only() -> i64 { 42 }
forge matched_io() ~[io] { println("hi") }
forge opaque_io() ~[io] { unknown_opaque_fn() }
"#;
    let tokens = lex_all(src);
    let cst = Parser::new(tokens, src.to_string()).parse_source_file();
    let module = Lowerer::new(src).lower_module(&cst);
    let _ = mgr.run(&module);
}
