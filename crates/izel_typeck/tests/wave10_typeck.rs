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

#[test]
fn v0960_array_heterogeneous_repeat_and_invariant_fn_effects() {
    let check_src = |src: &str| {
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
        tc.diagnostics
    };

    let diags_het = check_src("forge main() -> i32 { let a = [1, \"two\"]; give 0; }");
    assert!(
        diags_het.iter().any(|d| d.code.as_deref() == Some("E0001")),
        "expected E0001 on heterogeneous array literal, got: {:?}",
        diags_het
    );

    let diags_rep_err = check_src("forge main() -> i32 { let a = [1; \"bad\"]; give 0; }");
    assert!(
        diags_rep_err
            .iter()
            .any(|d| d.code.as_deref() == Some("E0001")),
        "expected E0001 on non-integer array repeat count, got: {:?}",
        diags_rep_err
    );

    let diags_rep_ok = check_src("forge main() -> i32 { let a = [42; 3]; give 0; }");
    assert!(
        diags_rep_ok.is_empty(),
        "expected no diagnostics on valid array repeat, got: {:?}",
        diags_rep_ok
    );

    let mut tc = TypeChecker::new();
    let fn_pure = izel_typeck::type_system::Type::Function {
        params: vec![],
        ret: Box::new(izel_typeck::type_system::Type::Prim(
            izel_typeck::type_system::PrimType::I32,
        )),
        effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
    };
    let fn_io = izel_typeck::type_system::Type::Function {
        params: vec![],
        ret: Box::new(izel_typeck::type_system::Type::Prim(
            izel_typeck::type_system::PrimType::I32,
        )),
        effects: izel_typeck::type_system::EffectSet::Concrete(vec![
            izel_typeck::type_system::Effect::IO,
        ]),
    };
    let s_pure = izel_typeck::type_system::Type::Static(vec![("f".to_string(), fn_pure)]);
    let s_io = izel_typeck::type_system::Type::Static(vec![("f".to_string(), fn_io)]);
    assert!(
        !tc.unify(&s_io, &s_pure),
        "invariant function effects must reject mismatched effect sets under !allow_promotion"
    );
    assert!(tc.unify(&s_pure, &s_pure));
}
