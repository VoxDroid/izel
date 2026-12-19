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

#[test]
fn wave8_rlib_eval_expr_complete() {
    use izel_parser::ast::{BinaryOp, Block, Expr, Literal, UnaryOp};
    use izel_parser::eval::{eval_expr, ConstValue};
    use izel_span::Span;
    use std::collections::HashMap;

    let ctx: HashMap<String, ConstValue> = HashMap::new();
    // L30: Given with Bool(true)
    let g = Expr::Given {
        cond: Box::new(Expr::Literal(Literal::Bool(true))),
        then_block: Block {
            stmts: vec![],
            expr: Some(Box::new(Expr::Literal(Literal::Int(7)))),
            span: Span::dummy(),
        },
        else_expr: None,
    };
    assert_eq!(eval_expr(&g, &ctx), ConstValue::Int(7));

    // L43 / L46: short-circuit And(false, _) and Or(true, _)
    let and_f = Expr::Binary(
        BinaryOp::And,
        Box::new(Expr::Literal(Literal::Bool(false))),
        Box::new(Expr::Literal(Literal::Bool(true))),
    );
    assert_eq!(eval_expr(&and_f, &ctx), ConstValue::Bool(false));
    let or_t = Expr::Binary(
        BinaryOp::Or,
        Box::new(Expr::Literal(Literal::Bool(true))),
        Box::new(Expr::Literal(Literal::Bool(false))),
    );
    assert_eq!(eval_expr(&or_t, &ctx), ConstValue::Bool(true));

    // L70: BitAnd
    let band = Expr::Binary(
        BinaryOp::BitAnd,
        Box::new(Expr::Literal(Literal::Int(6))),
        Box::new(Expr::Literal(Literal::Int(3))),
    );
    assert_eq!(eval_expr(&band, &ctx), ConstValue::Int(2));

    // L96: Float Add
    let fadd = Expr::Binary(
        BinaryOp::Add,
        Box::new(Expr::Literal(Literal::Float(1.5))),
        Box::new(Expr::Literal(Literal::Float(2.5))),
    );
    assert_eq!(eval_expr(&fadd, &ctx), ConstValue::Float(4.0));

    // L128: String Add
    let sadd = Expr::Binary(
        BinaryOp::Add,
        Box::new(Expr::Literal(Literal::Str("a".into()))),
        Box::new(Expr::Literal(Literal::Str("b".into()))),
    );
    assert_eq!(eval_expr(&sadd, &ctx), ConstValue::String("ab".into()));

    // L146: Unary BitNot
    let bnot = Expr::Unary(UnaryOp::BitNot, Box::new(Expr::Literal(Literal::Int(5))));
    assert_eq!(eval_expr(&bnot, &ctx), ConstValue::Int(!5));
}

#[test]
fn wave8_rlib_parser_lib_and_expr_closure() {
    // Empty token stream hits expr.rs L76 F
    let mut empty_p = Parser::new(vec![], String::new());
    let _ = empty_p.parse_source_file();

    let cases = [
        // expr.rs: whitespace before !, bracket macro args, EOF before ]
        "forge f() { let a = foo ! [ 1",
        // expr.rs: :: non-ident/non-<, ?. non-ident
        "forge f() { let a = x::123; let b = y?.123; }",
        // lib.rs: pkg without (, type without name, bridge with string ABI
        "pkg forge f() {}",
        "type = i64",
        "bridge \"C\" {}",
        // lib.rs: scroll variants unterminated { and (, with/without comma
        "scroll S { A { x: i64",
        "scroll S { A(i64",
        "scroll S { A }",
        "scroll S { A, B }",
        // lib.rs: raw type with leading trivia so !children.is_empty() is true
        "forge f(x:  raw { 1 }) {}",
        // lib.rs: type path with non-ident after ::
        "type T = a::123",
        // lib.rs: shape without name, weave parent list EOF, generic params/args EOF
        "shape { x: i64 }",
        "weave W : A",
        "shape S<T",
        "type T = Box<i64",
        // lib.rs: !pure effect, bracket attr unterminated (
        "forge f() -> i64 !pure { 1 }",
        "#[attr(1",
    ];
    for src in cases {
        let mut p = Parser::new(lex_all(src), src.to_string());
        let _ = p.parse_source_file();
    }
}
