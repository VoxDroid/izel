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

#[test]
fn wave8_rlib_typeck_closure() {
    use izel_parser::ast;
    use izel_span::{BytePos, SourceId, Span};

    let cases = [
        // bridge static without and with initializer (L627 F & T)
        "bridge \"C\" { static A: i64\n static B: i64 = 1 }",
        // echo with evaluable expr (L751 F)
        "echo { 1 + 2 }",
        // impl on slice type (L891/893 F)
        "impl [i64] { forge len(self) -> i64 { give 0 } }",
        // #[error] on impl (L931-932) and #[error] on scroll (L1197-1198, L1215 F)
        "shape Foo { x: i64 }\n#[error] impl Foo {}\n#[error] scroll MyErr { A }",
        // generic bounds on shape (L1094) and dual (L1145)
        "weave Show { forge show(self) -> str }\nshape Boxed<T: Show> { x: T }\ndual D<T: Show> { shape S { x: T } }",
        // top-level forge with self (L1449 F) and #[intrinsic(123)] non-str arg (L1484 F) and #[proof] (L2196 T)
        "forge top_self(self) -> i64 { give 0 }\n#[intrinsic(123)] forge bad_intr() -> i64 { give 0 }\n#[proof] forge pf() -> i64 { give 0 }",
        // member assign type mismatch (L1756 F) and non-ident assign target (L1764)
        "shape Pt { x: i64 }\nforge bad_assign(p: Pt) { p.x = true; 1 = 2; }",
        // float + int literal (!is_integer_prim L2273 F)
        "forge flt() -> f64 { let f: f64 = 1.0; give f + 1 }",
        // Witness on RHS of binary op (L1630) and Witness as index (L2423)
        "forge wit(w: Witness<i64>, arr: [i64]) -> i64 { let a = 1 + w; let b = arr[w]; give a + b }",
        // Ambiguous overload tie (L2947 F)
        "forge dup(x: i64) -> i64 { give x }\nforge dup(x: i64) -> i64 { give x }\nforge call_dup() -> i64 { give dup(1) }",
    ];
    for src in cases {
        let mut lexer = izel_lexer::Lexer::new(src, SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let root = izel_parser::Parser::new(toks, src.to_string()).parse_source_file();
        let m = izel_ast_lower::Lowerer::new(src).lower_module(&root);
        let mut tc = TypeChecker::new();
        tc.check_ast(&m);
    }

    // Synthetic AST items for:
    // - Dual with encode only (decode_fn.is_none() L388 T)
    // - Impl with empty weave name (L945 F) and Path target (L988)
    // - Static with span_to_def populated (L1033-1034)
    let sp = Span {
        lo: BytePos(1),
        hi: BytePos(2),
        source_id: SourceId(0),
    };
    let mut tc = TypeChecker::new();
    tc.span_to_def
        .write()
        .unwrap()
        .insert(sp, izel_resolve::DefId(999));
    let syn_mod = ast::Module {
        items: vec![
            ast::Item::Dual(ast::Dual {
                name: "EncOnly".into(),
                generic_params: vec![],
                items: vec![ast::Item::Forge(ast::Forge {
                    name: "encode".into(),
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("i64".into()),
                    effects: vec![],
                    requires: vec![],
                    ensures: vec![],
                    body: Some(ast::Block {
                        stmts: vec![],
                        expr: None,
                        span: sp,
                    }),
                    visibility: ast::Visibility::Open,
                    attributes: vec![],
                    name_span: sp,
                    is_flow: false,
                    span: sp,
                })],
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Impl(ast::Impl {
                target: ast::Type::Path(vec!["Mod".into(), "Target".into()], vec![]),
                weave: Some(ast::Type::Prim(String::new())),
                items: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "S_DEF".into(),
                ty: ast::Type::Prim("i64".into()),
                value: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    tc.check_ast(&syn_mod);
}

#[test]
fn test_v0680_rlib_ward_draw_and_empty_path() {
    use izel_parser::ast;
    use izel_span::Span;
    use std::collections::HashMap;

    let sub_src = "#[effect_boundary(net)]
forge op() -> i64 !net { give 2 }
";
    let sub_root = Parser::new(lex_all(sub_src), sub_src.to_string()).parse_source_file();
    let sub_mod = Lowerer::new(sub_src).lower_module(&sub_root);
    let sub_mod2 = Lowerer::new(sub_src).lower_module(&sub_root);

    let main_src = "#[effect_boundary(io)]
forge op() -> i64 !io { give 1 }
ward w {
  #[effect_boundary(net)]
  forge op() -> i64 !net { give 3 }
}
forge caller() -> i64 { let a = w::op(); give a }
";
    let main_root = Parser::new(lex_all(main_src), main_src.to_string()).parse_source_file();
    let mut main_mod = Lowerer::new(main_src).lower_module(&main_root);

    // Add top-level static + ward static shadowing it, plus multi-segment & single-segment Draw,
    // plus a forge calling an empty Path expr.
    main_mod.items.push(ast::Item::Static(ast::Static {
        name: "GVAL".into(),
        ty: ast::Type::Prim("i64".into()),
        value: None,
        is_mut: false,
        visibility: ast::Visibility::Open,
        attributes: vec![],
        span: Span::dummy(),
    }));
    main_mod.items.push(ast::Item::Ward(ast::Ward {
        name: "ws".into(),
        items: vec![
            ast::Item::Static(ast::Static {
                name: "GVAL".into(),
                ty: ast::Type::Prim("bool".into()),
                value: None,
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: Span::dummy(),
            }),
            ast::Item::Static(ast::Static {
                name: "ONLY_WARD".into(),
                ty: ast::Type::Prim("i64".into()),
                value: None,
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: Span::dummy(),
            }),
        ],
        visibility: ast::Visibility::Open,
        attributes: vec![],
        span: Span::dummy(),
    }));
    main_mod.items.push(ast::Item::Draw(ast::Draw {
        path: vec!["pkg".into(), "sub".into()],
        is_wildcard: false,
        span: Span::dummy(),
    }));
    main_mod.items.push(ast::Item::Draw(ast::Draw {
        path: vec!["solo".into()],
        is_wildcard: false,
        span: Span::dummy(),
    }));
    main_mod.items.push(ast::Item::Forge(ast::Forge {
        name: "empty_path_call".into(),
        generic_params: vec![],
        params: vec![],
        ret_type: ast::Type::Prim("i64".into()),
        effects: vec![],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: vec![ast::Stmt::Expr(ast::Expr::Call(
                Box::new(ast::Expr::Path(vec![], vec![])),
                vec![],
            ))],
            expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(0)))),
            span: Span::dummy(),
        }),
        visibility: ast::Visibility::Open,
        attributes: vec![],
        name_span: Span::dummy(),
        is_flow: false,
        span: Span::dummy(),
    }));

    let mut mods = HashMap::new();
    mods.insert("pkg/sub".to_string(), sub_mod);
    mods.insert("solo".to_string(), sub_mod2);
    let mut tc = TypeChecker::new();
    tc.check_project(&main_mod, mods);
    assert!(tc.effect_boundaries.contains_key("pkg::sub::op"));
    assert!(tc.effect_boundaries.contains_key("solo::op"));
    assert!(tc.effect_boundaries.contains_key("w::op"));
}

#[test]
fn test_v0710_rlib_draw_overloads_and_shadow_restore() {
    use izel_parser::ast;
    use izel_span::Span;
    use std::collections::HashMap;

    let parse = |src: &str| {
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        izel_ast_lower::Lowerer::new(src).lower_module(&cst)
    };

    let mod_ast = parse(
        r#"
#[effect_boundary(io)]
forge ov(x: i32) -> i32 { give x }
#[effect_boundary(io)]
forge ov(x: str) -> str { give x }
"#,
    );
    let mut main_ast = parse("forge ov(x: bool) -> bool { give x }\n");
    main_ast.items.push(ast::Item::Draw(ast::Draw {
        path: vec!["pkg".to_string(), "mod_ov".to_string()],
        is_wildcard: false,
        span: Span::dummy(),
    }));
    let mut mods = HashMap::new();
    mods.insert("pkg/mod_ov".to_string(), mod_ast.clone());
    let mut tc = TypeChecker::new();
    tc.check_project(&main_ast, mods);
    assert!(tc.overload_env.contains_key("pkg::mod_ov::ov"));
    assert!(tc.overload_env.contains_key("mod_ov::ov"));
    assert!(!tc.effect_boundaries.contains_key("ov"));

    // Also exercise prev_env == Some && prev_overloads == None via check_project with pre-inserted env only
    let mut tc2 = TypeChecker::new();
    tc2.env.clear();
    let mut mods2 = HashMap::new();
    mods2.insert("solo".to_string(), mod_ast);
    let solo_main = ast::Module {
        items: vec![ast::Item::Draw(ast::Draw {
            path: vec!["solo".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        })],
    };
    tc2.check_project(&solo_main, mods2.clone());
    assert!(tc2.overload_env.contains_key("solo::ov"));

    let mut tc3 = TypeChecker::new();
    let ov_scheme = tc.env[0].get("ov").unwrap().clone();
    tc3.env[0].insert("ov".to_string(), ov_scheme);
    tc3.check_project(&solo_main, mods2);
    assert!(!tc3.overload_env.contains_key("ov"));
}

#[test]
fn test_v0840_rlib_mut_ptr_impl_weave_merge_and_alloc_method() {
    use izel_parser::ast;
    use izel_span::Span;
    use izel_typeck::TypeChecker;
    use std::collections::HashMap;

    let src = r#"
shape Boxed { v: i64 }
impl *~Boxed {
    forge alloc(self: *~Boxed, n: i64) -> i64 { n }
}
forge use_ptr(p: *~Boxed) -> i64 {
    p.alloc(42)
}
"#;
    let tokens = lex_all(src);
    let mut parser = Parser::new(tokens, src.to_string());
    let cst = parser.parse_source_file();
    let lowerer = Lowerer::new(src);
    let module = lowerer.lower_module(&cst);
    let mut tc = TypeChecker::new();
    tc.check_project(&module, HashMap::new());
    assert!(tc.diagnostics.is_empty(), "diags: {:?}", tc.diagnostics);

    let sp = Span::dummy();
    let main_mod = ast::Module {
        items: vec![
            ast::Item::Weave(ast::Weave {
                name: "SharedW".to_string(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Shape(ast::Shape {
                name: "LocalS".to_string(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                fields: vec![],
                invariants: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Impl(ast::Impl {
                weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                target: ast::Type::Path(vec!["LocalS".to_string()], vec![]),
                items: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Draw(ast::Draw {
                path: vec!["sub".to_string()],
                is_wildcard: false,
                span: sp,
            }),
        ],
    };
    let sub_mod = ast::Module {
        items: vec![
            ast::Item::Shape(ast::Shape {
                name: "DrawnS".to_string(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                fields: vec![],
                invariants: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Impl(ast::Impl {
                weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                target: ast::Type::Path(vec!["DrawnS".to_string()], vec![]),
                items: vec![],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Impl(ast::Impl {
                weave: Some(ast::Type::Path(vec!["SharedW".to_string()], vec![])),
                target: ast::Type::Path(vec!["LocalS".to_string()], vec![]),
                items: vec![],
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut mods = HashMap::new();
    mods.insert("sub".to_string(), sub_mod);
    let mut tc2 = TypeChecker::new();
    tc2.check_project(&main_mod, mods);
    assert_eq!(tc2.trait_impls.get("SharedW").unwrap().len(), 2);
}

#[test]
fn test_v0910_apply_selected_call_generic_arg_mismatch_rlib() {
    let src_pair = "forge take_ptr(p: ptr) {}\nforge pair<T>(a: T, b: T) -> T { give a }\nforge use_pair(b: *u8) -> i32 { take_ptr(b); given true { 1 }; given true { 1 } else { 2 }; let _g = given true { 1 }; let _gv = given true {}; hold v = given true { 1 } else { \"hi\" }; give pair(1, \"hi\") }\n";
    let mut lx = izel_lexer::Lexer::new(src_pair, izel_span::SourceId(0));
    let mut toks = Vec::new();
    loop {
        let t = lx.next_token();
        let eof = t.kind == izel_lexer::TokenKind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    let cst = izel_parser::Parser::new(toks, src_pair.to_string()).parse_source_file();
    let module = izel_ast_lower::Lowerer::new(src_pair).lower_module(&cst);
    let mut tc_pair = TypeChecker::new();
    tc_pair.check_ast(&module);
    assert!(
        tc_pair
            .diagnostics
            .iter()
            .any(|d| d.message.contains("Argument type mismatch")),
        "expected Argument type mismatch, got: {:?}",
        tc_pair.diagnostics
    );
}
