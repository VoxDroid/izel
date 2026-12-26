use izel_ast_lower::Lowerer;
use izel_lexer::{Lexer, TokenKind};
use izel_parser::ast;
use izel_parser::Parser;
use izel_span::SourceId;

fn lower_module(source: &str) -> ast::Module {
    let mut lexer = Lexer::new(source, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let token = lexer.next_token();
        let kind = token.kind;
        tokens.push(token);
        if kind == TokenKind::Eof {
            break;
        }
    }

    let mut parser = Parser::new(tokens, source.to_string());
    let cst = parser.parse_source_file();
    Lowerer::new(source).lower_module(&cst)
}

#[test]
fn lowers_shape_and_forge_items() {
    let source = r#"
shape Point { x: i32, y: i32 }
forge main() { give 0 }
"#;
    let module = lower_module(source);

    assert!(module
        .items
        .iter()
        .any(|item| { matches!(item, ast::Item::Shape(shape) if shape.name == "Point") }));
    assert!(module
        .items
        .iter()
        .any(|item| { matches!(item, ast::Item::Forge(forge) if forge.name == "main") }));
}

#[test]
fn lowers_draw_path_segments() {
    let module = lower_module("draw std::io");
    let draw = module
        .items
        .iter()
        .find_map(|item| match item {
            ast::Item::Draw(draw) => Some(draw),
            _ => None,
        })
        .expect("expected one draw item");

    assert_eq!(draw.path, vec!["std".to_string(), "io".to_string()]);
    assert!(!draw.is_wildcard);
}

#[test]
fn lowers_zone_allocator_call_shape() {
    let module = lower_module(
        r#"
forge main() {
    zone arena {
        let alloc = zone::allocator()
    }
}
"#,
    );

    let forge = module
        .items
        .iter()
        .find_map(|item| match item {
            ast::Item::Forge(forge) if forge.name == "main" => Some(forge),
            _ => None,
        })
        .expect("expected forge main");

    let body = forge.body.as_ref().expect("main must have a body");
    let zone_body = body
        .stmts
        .iter()
        .find_map(|stmt| match stmt {
            ast::Stmt::Expr(ast::Expr::Zone { body, .. }) => Some(body),
            _ => None,
        })
        .or_else(|| {
            body.expr.as_deref().and_then(|expr| match expr {
                ast::Expr::Zone { body, .. } => Some(body),
                _ => None,
            })
        })
        .expect("expected zone expression in main body");

    let init_expr = zone_body
        .stmts
        .iter()
        .find_map(|stmt| match stmt {
            ast::Stmt::Let {
                init: Some(expr), ..
            } => Some(expr),
            _ => None,
        })
        .expect("expected let initializer inside zone body");

    match init_expr {
        ast::Expr::Call(callee, args) => {
            assert!(args.is_empty(), "zone allocator call should have no args");
            match callee.as_ref() {
                ast::Expr::Path(path, _) => {
                    assert_eq!(
                        path,
                        &vec!["zone".to_string(), "allocator".to_string()],
                        "zone allocator should lower as a two-segment path"
                    );
                }
                ast::Expr::Member(obj, method, _) => {
                    assert_eq!(method, "allocator");
                    assert!(matches!(obj.as_ref(), ast::Expr::Ident(name, _) if name == "zone"));
                }
                other => panic!("unexpected call callee for zone allocator: {other:?}"),
            }
        }
        other => panic!("zone allocator let initializer should lower to Call, got: {other:?}"),
    }
}

#[test]
fn lowers_contextual_keyword_member_call() {
    let module = lower_module(
        r#"
forge main() {
    let a = it.next()
}
"#,
    );

    let forge = module
        .items
        .iter()
        .find_map(|item| match item {
            ast::Item::Forge(forge) if forge.name == "main" => Some(forge),
            _ => None,
        })
        .expect("expected forge main");

    let body = forge.body.as_ref().expect("main must have a body");
    let init_expr = body
        .stmts
        .iter()
        .find_map(|stmt| match stmt {
            ast::Stmt::Let {
                init: Some(expr), ..
            } => Some(expr),
            _ => None,
        })
        .expect("expected let initializer");

    match init_expr {
        ast::Expr::Call(callee, args) => {
            assert!(args.is_empty());
            match callee.as_ref() {
                ast::Expr::Member(obj, method, _) => {
                    assert_eq!(method, "next");
                    assert!(matches!(obj.as_ref(), ast::Expr::Ident(name, _) if name == "it"));
                }
                other => panic!("expected Member callee, got: {other:?}"),
            }
        }
        other => panic!("expected Call expr, got: {other:?}"),
    }
}

#[test]
fn lowers_percent_rem_operator() {
    let module = lower_module("forge main() -> i32 { give 10 % 3 }");
    let rendered = format!("{:?}", module);
    assert!(
        rendered.contains("Rem"),
        "expected BinaryOp::Rem, got: {}",
        rendered
    );
}

#[test]
fn lower_compound_assignment_operators() {
    let src = "forge main() { let ~x = 10\n x += 2\n x -= 1\n x *= 3\n x /= 2\n x %= 4 }";
    let module = lower_module(src);
    if let izel_parser::ast::Item::Forge(f) = &module.items[0] {
        let body = f.body.as_ref().unwrap();
        assert_eq!(body.stmts.len(), 6);
        for (idx, expected_op) in [
            izel_parser::ast::BinaryOp::Add,
            izel_parser::ast::BinaryOp::Sub,
            izel_parser::ast::BinaryOp::Mul,
            izel_parser::ast::BinaryOp::Div,
            izel_parser::ast::BinaryOp::Rem,
        ]
        .iter()
        .enumerate()
        {
            match &body.stmts[idx + 1] {
                izel_parser::ast::Stmt::Assign {
                    expr: izel_parser::ast::Expr::Binary(op, _, _),
                    ..
                } => assert_eq!(op, expected_op),
                other => panic!("expected desugared binary assign, got {:?}", other),
            }
        }
    } else {
        panic!("expected forge item");
    }
}

#[test]
fn lower_bitwise_and_shift_operators() {
    let src = "forge main() -> i32 { give ((1 << 4) | (3 & 5) ^ 2) >> 1 }";
    let module = lower_module(src);
    let rendered = format!("{:?}", module);
    for op in ["Shl", "BitOr", "BitAnd", "BitXor", "Shr"] {
        assert!(rendered.contains(op), "missing {} in {}", op, rendered);
    }
}

#[test]
fn lowers_given_with_else_block_preserving_both_branches() {
    let source = "forge f(n: int) -> int { given n == 0 { give 1 } else { give 2 } }";
    let module = lower_module(source);
    let Some(izel_parser::ast::Item::Forge(f)) = module.items.first() else {
        panic!("expected forge item");
    };
    let body = f.body.as_ref().expect("expected body");
    let given_expr = body
        .expr
        .as_deref()
        .or_else(|| match body.stmts.first() {
            Some(izel_parser::ast::Stmt::Expr(e)) => Some(e),
            _ => None,
        })
        .expect("expected given expr");
    match given_expr {
        izel_parser::ast::Expr::Given {
            then_block,
            else_expr,
            ..
        } => {
            assert!(else_expr.is_some());
            assert!(!then_block.stmts.is_empty() || then_block.expr.is_some());
        }
        other => panic!("expected Given expr, got {other:?}"),
    }
}

#[test]
fn v0770_weave_parent_ident_is_lowered_rlib() {
    let src = "weave Sub : Base { forge f(); }";
    let mut lx = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
    let m = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
    match &m.items[0] {
        izel_parser::ast::Item::Weave(w) => assert_eq!(w.parents.len(), 1),
        other => panic!("expected Weave, got {other:?}"),
    }
}

#[test]
fn test_v0780_lower_weave_path_expr_parent() {
    let src = "weave Sub : pkg::Base { forge run() -> i32 { give 1 } }";
    let mut lx = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
    let lowerer = izel_ast_lower::Lowerer::new(src);
    let module = lowerer.lower_module(&cst);
    let izel_parser::ast::Item::Weave(w) = &module.items[0] else {
        panic!("expected weave item");
    };
    assert_eq!(w.name, "Sub");
    assert_eq!(
        w.parents.len(),
        1,
        "expected qualified parent weave: {:?}",
        w.parents
    );
}

#[test]
fn test_v0820_rlib_lower_char_byte_bytestr_patterns() {
    let src = r#"
forge f(c: i64) -> i64 {
    branch c {
        'z' => 1,
        b'y' => 2,
        b"hi" => 3,
        _ => 0,
    }
}
"#;
    let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let t = lexer.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        tokens.push(t);
        if eof {
            break;
        }
    }
    let mut parser = izel_parser::Parser::new(tokens, src.to_string());
    let cst = parser.parse_source_file();
    let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
    let izel_parser::ast::Item::Forge(f) = &module.items[0] else {
        panic!("expected forge");
    };
    let Some(izel_parser::ast::Expr::Branch { arms, .. }) =
        f.body.as_ref().unwrap().expr.as_deref()
    else {
        panic!("expected branch tail expr: {:?}", f.body);
    };
    assert_eq!(
        arms[0].pattern,
        izel_parser::ast::Pattern::Literal(izel_parser::ast::Literal::Int('z' as i128))
    );
    assert_eq!(
        arms[1].pattern,
        izel_parser::ast::Pattern::Literal(izel_parser::ast::Literal::Int('y' as i128))
    );
    assert_eq!(
        arms[2].pattern,
        izel_parser::ast::Pattern::Literal(izel_parser::ast::Literal::ByteStr(b"hi".to_vec()))
    );
}

#[test]
fn test_v0830_rlib_lower_escaped_bytestr_patterns() {
    let src = r###"forge main() {
    branch x {
        b"a\nb\rc\td\0e\\f\"g\'h\x41\x80\xff" => 1,
        br#"a\n\x41"# => 2,
        _ => 3
    }
}"###;
    let ast = lower_module(src);
    let izel_parser::ast::Item::Forge(f) = &ast.items[0] else {
        panic!("expected forge");
    };
    let Some(izel_parser::ast::Expr::Branch { arms, .. }) =
        f.body.as_ref().and_then(|b| b.expr.as_deref())
    else {
        panic!("expected branch tail expr: {:?}", f.body);
    };
    assert_eq!(
        arms[0].pattern,
        izel_parser::ast::Pattern::Literal(izel_parser::ast::Literal::ByteStr(
            b"a\nb\rc\td\0e\\f\"g'hA\x80\xff".to_vec()
        ))
    );
    assert_eq!(
        arms[1].pattern,
        izel_parser::ast::Pattern::Literal(izel_parser::ast::Literal::ByteStr(
            br#"a\n\x41"#.to_vec()
        ))
    );
}
