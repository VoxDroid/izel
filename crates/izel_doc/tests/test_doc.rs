use izel_doc::DocGenerator;
use izel_parser::ast;
use izel_span::Span;

fn dummy_span() -> Span {
    Span::dummy()
}

fn attr(name: &str, args: Vec<ast::Expr>) -> ast::Attribute {
    ast::Attribute {
        name: name.to_string(),
        args,
        span: dummy_span(),
    }
}

fn forge(name: &str, attributes: Vec<ast::Attribute>) -> ast::Forge {
    ast::Forge {
        name: name.to_string(),
        name_span: dummy_span(),
        visibility: ast::Visibility::Open,
        is_flow: false,
        generic_params: vec![],
        params: vec![],
        ret_type: ast::Type::Prim("void".to_string()),
        effects: vec![],
        attributes,
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: vec![],
            expr: None,
            span: dummy_span(),
        }),
        span: dummy_span(),
    }
}

fn shape(name: &str) -> ast::Shape {
    ast::Shape {
        name: name.to_string(),
        visibility: ast::Visibility::Open,
        generic_params: vec![],
        fields: vec![],
        attributes: vec![],
        invariants: vec![],
        span: dummy_span(),
    }
}

#[test]
fn generate_emits_header_for_empty_module() {
    let mut generator = DocGenerator::new();
    let module = ast::Module { items: vec![] };

    let docs = generator.generate(&module);
    assert!(docs.starts_with("# Module Documentation"));
}

#[test]
fn generate_resets_previous_output_before_rendering() {
    let mut generator = DocGenerator::new();
    generator.output.push_str("stale content");
    let module = ast::Module { items: vec![] };

    let docs = generator.generate(&module);
    assert!(!docs.contains("stale content"));
    assert_eq!(docs, "# Module Documentation\n\n");
}

#[test]
fn generate_includes_forge_doc_attributes() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Forge(forge(
            "greet",
            vec![attr(
                "doc",
                vec![ast::Expr::Literal(ast::Literal::Str(
                    "Greets the target".to_string(),
                ))],
            )],
        ))],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("## Forge: greet"));
    assert!(docs.contains("Greets the target"));
}

#[test]
fn generate_includes_shape_headings() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Shape(shape("Packet"))],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("## Shape: Packet"));
}

#[test]
fn generate_ignores_non_doc_and_non_string_doc_attributes() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Forge(forge(
            "noisy",
            vec![
                attr("doc", vec![ast::Expr::Literal(ast::Literal::Int(42))]),
                attr(
                    "deprecated",
                    vec![ast::Expr::Literal(ast::Literal::Str("legacy".to_string()))],
                ),
            ],
        ))],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("## Forge: noisy"));
    assert!(!docs.contains("legacy"));
}

#[test]
fn generate_renders_draw_import_item() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Draw(ast::Draw {
            path: vec!["std".to_string(), "io".to_string()],
            is_wildcard: false,
            span: dummy_span(),
        })],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("# Module Documentation"));
    assert!(docs.contains("std/io"));
}

#[test]
fn default_generator_starts_empty_and_renders_header() {
    let mut generator = DocGenerator::default();
    assert!(generator.output.is_empty());

    let docs = generator.generate(&ast::Module { items: vec![] });
    assert_eq!(docs, "# Module Documentation\n\n");
}

#[test]
fn generate_ignores_doc_attribute_without_string_argument() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Forge(forge(
            "no_doc_text",
            vec![attr("doc", vec![])],
        ))],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("## Forge: no_doc_text"));
    assert!(!docs.contains("None"));
}

#[test]
fn generate_documents_shape_fields_scrolls_weaves_duals_and_wards() {
    let mut generator = DocGenerator::new();
    let mut pkt = shape("Packet");
    pkt.attributes.push(attr(
        "doc",
        vec![ast::Expr::Literal(ast::Literal::Str(
            "Network packet".to_string(),
        ))],
    ));
    pkt.fields.push(ast::Field {
        name: "len".to_string(),
        ty: ast::Type::Prim("i32".to_string()),
        visibility: ast::Visibility::Open,
        span: dummy_span(),
    });

    let scroll = ast::Scroll {
        name: "State".to_string(),
        visibility: ast::Visibility::Open,
        variants: vec![ast::Variant {
            name: "Ready".to_string(),
            fields: None,
            span: dummy_span(),
        }],
        attributes: vec![],
        span: dummy_span(),
    };

    let weave = ast::Weave {
        name: "Codec".to_string(),
        visibility: ast::Visibility::Open,
        parents: vec![],
        associated_types: vec![],
        methods: vec![],
        attributes: vec![],
        span: dummy_span(),
    };

    let dual = ast::Dual {
        name: "Wire".to_string(),
        visibility: ast::Visibility::Open,
        generic_params: vec![],
        items: vec![ast::Item::Shape(shape("Inner"))],
        attributes: vec![],
        span: dummy_span(),
    };

    let ward = ast::Ward {
        name: "net".to_string(),
        visibility: ast::Visibility::Open,
        items: vec![ast::Item::Forge(forge("send", vec![]))],
        attributes: vec![],
        span: dummy_span(),
    };

    let module = ast::Module {
        items: vec![
            ast::Item::Shape(pkt),
            ast::Item::Scroll(scroll),
            ast::Item::Weave(weave),
            ast::Item::Dual(dual),
            ast::Item::Ward(ward),
        ],
    };

    let docs = generator.generate(&module);
    assert!(docs.contains("## Shape: Packet"));
    assert!(docs.contains("Network packet"));
    assert!(docs.contains("- `len`"));
    assert!(docs.contains("## Scroll: State"));
    assert!(docs.contains("- `Ready`"));
    assert!(docs.contains("## Weave: Codec"));
    assert!(docs.contains("## Dual: Wire"));
    assert!(docs.contains("## Shape: Inner"));
    assert!(docs.contains("## Ward: net"));
    assert!(docs.contains("## Forge: send"));
}

#[test]
fn generate_ignores_non_doc_attributes_on_shape() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Shape(ast::Shape {
            name: "Tagged".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![],
            attributes: vec![attr("derive", vec![])],
            invariants: vec![],
            span: dummy_span(),
        })],
    };
    let docs = generator.generate(&module);
    assert!(docs.contains("## Shape: Tagged"));
}

#[test]
fn format_type_covers_all_variants_and_html_output() {
    use izel_doc::format_type;

    assert_eq!(format_type(&ast::Type::Prim("i32".into())), "i32");
    assert_eq!(
        format_type(&ast::Type::Path(vec!["std".into(), "Vec".into()], vec![])),
        "std::Vec"
    );
    assert_eq!(
        format_type(&ast::Type::Optional(Box::new(ast::Type::Prim(
            "i64".into()
        )))),
        "?i64"
    );
    assert_eq!(
        format_type(&ast::Type::Cascade(Box::new(ast::Type::Prim("i64".into())))),
        "!i64"
    );
    assert_eq!(
        format_type(&ast::Type::Pointer(
            Box::new(ast::Type::Prim("u8".into())),
            false
        )),
        "*u8"
    );
    assert_eq!(
        format_type(&ast::Type::Pointer(
            Box::new(ast::Type::Prim("u8".into())),
            true
        )),
        "*~u8"
    );
    assert_eq!(
        format_type(&ast::Type::Slice(Box::new(ast::Type::Prim("i32".into())))),
        "[i32]"
    );
    assert_eq!(
        format_type(&ast::Type::Witness(Box::new(ast::GenericArg::Type(
            ast::Type::Prim("NonZero".into())
        )))),
        "Witness<NonZero>"
    );
    assert_eq!(
        format_type(&ast::Type::Path(
            vec!["Vec".into()],
            vec![ast::GenericArg::Type(ast::Type::Prim("i64".into()))],
        )),
        "Vec<i64>"
    );
    assert_eq!(
        format_type(&ast::Type::Path(
            vec!["Array".into()],
            vec![
                ast::GenericArg::Type(ast::Type::Prim("u8".into())),
                ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Int(16))),
            ],
        )),
        "Array<u8, 16>"
    );
    assert_eq!(format_type(&ast::Type::SelfType), "Self");
    assert_eq!(format_type(&ast::Type::Error), "<error>");
    assert_eq!(
        format_type(&ast::Type::Function {
            params: vec![ast::Type::Prim("i32".into())],
            ret: Box::new(ast::Type::Prim("bool".into())),
            effects: vec![],
        }),
        "forge(i32) -> bool"
    );
    assert_eq!(
        format_type(&ast::Type::Function {
            params: vec![ast::Type::Prim("i32".into())],
            ret: Box::new(ast::Type::Prim("bool".into())),
            effects: vec!["IO".into(), "Net".into()],
        }),
        "forge(i32) -> bool ! IO + Net"
    );

    let mut f = forge("write_log", vec![]);
    f.params.push(ast::Param {
        name: "msg".into(),
        ty: ast::Type::Prim("str".into()),
        default_value: None,
        is_variadic: false,
        span: dummy_span(),
    });
    f.effects = vec!["IO".into()];

    let module = ast::Module {
        items: vec![
            ast::Item::Forge(f.clone()),
            ast::Item::Alias(ast::Alias {
                name: "UserId".into(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("u64".into()),
                attributes: vec![],
                span: dummy_span(),
            }),
            ast::Item::Weave(ast::Weave {
                name: "Logger".into(),
                visibility: ast::Visibility::Open,
                parents: vec![],
                associated_types: vec![],
                methods: vec![f],
                attributes: vec![],
                span: dummy_span(),
            }),
        ],
    };

    let mut generator = DocGenerator::new();
    let md = generator.generate(&module);
    assert!(md.contains("forge write_log(msg: str) -> void ! IO"));
    assert!(md.contains("alias UserId = u64"));
    assert!(md.contains("## Weave: Logger"));

    let html = generator.generate_html("Izel API", &module);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("<title>Izel API</title>"));
    assert!(html.contains("forge write_log(msg: str) -&gt; void ! IO"));
}

#[test]
fn test_v0530_const_generic_arg_formatting() {
    let ty = ast::Type::Path(
        vec!["Matrix".into()],
        vec![
            ast::GenericArg::Type(ast::Type::Prim("f64".into())),
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Int(4))),
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Bool(true))),
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Str("row".into()))),
            ast::GenericArg::Expr(ast::Expr::Ident("N".into(), dummy_span())),
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Nil)),
            ast::GenericArg::Expr(ast::Expr::Unary(
                ast::UnaryOp::BitNot,
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            )),
            ast::GenericArg::Expr(ast::Expr::Break),
        ],
    );
    assert_eq!(
        izel_doc::format_type(&ty),
        r#"Matrix<f64, 4, true, "row", N, nil, ~1, _>"#
    );

    let ty2 = ast::Type::Path(
        vec!["M".to_string()],
        vec![
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Float(1.5))),
            ast::GenericArg::Expr(ast::Expr::Literal(ast::Literal::Nil)),
            ast::GenericArg::Expr(ast::Expr::Unary(
                ast::UnaryOp::Neg,
                Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
            )),
            ast::GenericArg::Expr(ast::Expr::Unary(
                ast::UnaryOp::Not,
                Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
            )),
        ],
    );
    assert_eq!(izel_doc::format_type(&ty2), "M<1.5, nil, -3, not true>");
}

#[test]
fn test_v0560_format_const_binary_exprs_integration() {
    let ops = [
        (ast::BinaryOp::Add, "+"),
        (ast::BinaryOp::Sub, "-"),
        (ast::BinaryOp::Mul, "*"),
        (ast::BinaryOp::Div, "/"),
        (ast::BinaryOp::Rem, "%"),
        (ast::BinaryOp::Eq, "=="),
        (ast::BinaryOp::Ne, "!="),
        (ast::BinaryOp::Lt, "<"),
        (ast::BinaryOp::Gt, ">"),
        (ast::BinaryOp::Le, "<="),
        (ast::BinaryOp::Ge, ">="),
        (ast::BinaryOp::And, "and"),
        (ast::BinaryOp::Or, "or"),
        (ast::BinaryOp::BitAnd, "&"),
        (ast::BinaryOp::BitOr, "|"),
        (ast::BinaryOp::BitXor, "^"),
        (ast::BinaryOp::Shl, "<<"),
        (ast::BinaryOp::Shr, ">>"),
        (ast::BinaryOp::Pipeline, "|>"),
    ];
    for (op, sym) in ops {
        let ty = ast::Type::Path(
            vec!["Buf".into()],
            vec![ast::GenericArg::Expr(ast::Expr::Binary(
                op,
                Box::new(ast::Expr::Ident("N".into(), dummy_span())),
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
            ))],
        );
        assert_eq!(izel_doc::format_type(&ty), format!("Buf<N {sym} 1>"));
    }
    let nested = ast::Type::Path(
        vec!["Buf".into()],
        vec![
            ast::GenericArg::Expr(ast::Expr::Binary(
                ast::BinaryOp::Mul,
                Box::new(ast::Expr::Binary(
                    ast::BinaryOp::Add,
                    Box::new(ast::Expr::Ident("N".into(), dummy_span())),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                )),
                Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
            )),
            ast::GenericArg::Expr(ast::Expr::Binary(
                ast::BinaryOp::Sub,
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                Box::new(ast::Expr::Binary(
                    ast::BinaryOp::Sub,
                    Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
                )),
            )),
            ast::GenericArg::Expr(ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                Box::new(ast::Expr::Binary(
                    ast::BinaryOp::Mul,
                    Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(3))),
                )),
            )),
        ],
    );
    assert_eq!(
        izel_doc::format_type(&nested),
        "Buf<(N + 1) * 2, 1 - (2 - 3), 1 + 2 * 3>"
    );
}

#[test]
fn test_v0580_nested_unary_const_expr_integration() {
    let cases = [
        (ast::UnaryOp::Neg, ast::UnaryOp::Neg, "Arr<-(-x)>"),
        (ast::UnaryOp::Not, ast::UnaryOp::Not, "Arr<not (not x)>"),
        (ast::UnaryOp::BitNot, ast::UnaryOp::BitNot, "Arr<~(~x)>"),
        (ast::UnaryOp::Neg, ast::UnaryOp::Not, "Arr<-not x>"),
    ];
    for (outer, inner, expected) in cases {
        let expr = ast::Expr::Unary(
            outer,
            Box::new(ast::Expr::Unary(
                inner,
                Box::new(ast::Expr::Ident("x".to_string(), dummy_span())),
            )),
        );
        let ty = ast::Type::Path(vec!["Arr".to_string()], vec![ast::GenericArg::Expr(expr)]);
        assert_eq!(izel_doc::format_type(&ty), expected);
    }
}

#[test]
fn test_v0650_cast_const_expr_integration() {
    let cast_expr = || {
        ast::Expr::Cast(
            Box::new(ast::Expr::Ident("x".to_string(), dummy_span())),
            ast::Type::Path(vec!["i64".to_string()], vec![]),
        )
    };
    let cases = [
        (cast_expr(), "Arr<x as i64>"),
        (
            ast::Expr::Unary(ast::UnaryOp::Neg, Box::new(cast_expr())),
            "Arr<-(x as i64)>",
        ),
        (
            ast::Expr::Binary(
                ast::BinaryOp::Add,
                Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
                Box::new(cast_expr()),
            ),
            "Arr<1 + x as i64>",
        ),
        (
            ast::Expr::Binary(
                ast::BinaryOp::Mul,
                Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
                Box::new(cast_expr()),
            ),
            "Arr<2 * x as i64>",
        ),
    ];
    for (expr, expected) in cases {
        let ty = ast::Type::Path(vec!["Arr".to_string()], vec![ast::GenericArg::Expr(expr)]);
        assert_eq!(izel_doc::format_type(&ty), expected);
    }
}

#[test]
fn test_v0740_doc_generics_scroll_payloads_contracts_and_html_integration() {
    let sp = izel_span::Span::dummy();
    let module = ast::Module {
        items: vec![
            ast::Item::Forge(ast::Forge {
                name: "id".to_string(),
                name_span: sp,
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![
                    ast::GenericParam {
                        name: "T".to_string(),
                        bounds: vec!["Display".to_string()],
                        span: sp,
                    },
                    ast::GenericParam {
                        name: "U".to_string(),
                        bounds: vec![],
                        span: sp,
                    },
                ],
                params: vec![ast::Param {
                    name: "x".to_string(),
                    ty: ast::Type::Path(vec!["T".to_string()], vec![]),
                    default_value: None,
                    is_variadic: false,
                    span: sp,
                }],
                ret_type: ast::Type::Path(vec!["T".to_string()], vec![]),
                effects: vec![],
                attributes: vec![ast::Attribute {
                    name: "doc".to_string(),
                    args: vec![ast::Expr::Literal(ast::Literal::Str(
                        "- item\n### Details\n### More `inline` and stray ` backtick".to_string(),
                    ))],
                    span: sp,
                }],
                requires: vec![ast::Expr::Ident("x".to_string(), sp)],
                ensures: vec![ast::Expr::Ident("x".to_string(), sp)],
                body: None,
                span: sp,
            }),
            ast::Item::Scroll(ast::Scroll {
                name: "Msg".to_string(),
                visibility: ast::Visibility::Open,
                variants: vec![ast::Variant {
                    name: "Data".to_string(),
                    fields: Some(vec![ast::Field {
                        name: "len".to_string(),
                        visibility: ast::Visibility::Open,
                        ty: ast::Type::Path(vec!["i64".to_string()], vec![]),
                        span: sp,
                    }]),
                    span: sp,
                }],
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut gen = DocGenerator::new();
    let html = gen.generate_html("Mod", &module);
    assert!(html.contains("<h3>Details</h3>"));
    assert!(html.contains("<code>inline</code>"));
    assert!(html.contains("id&lt;T: Display, U&gt;"));
    assert!(html.contains("Data(len: i64)"));
}

#[test]
fn test_v0820_rlib_doc_renders_impl_blocks() {
    let sp = Span::dummy();
    let module = ast::Module {
        items: vec![ast::Item::Impl(ast::Impl {
            target: ast::Type::Path(vec!["Counter".to_string()], vec![]),
            weave: None,
            items: vec![ast::Item::Forge(ast::Forge {
                name: "inc".to_string(),
                name_span: sp,
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Path(vec!["i64".to_string()], vec![]),
                effects: vec![],
                attributes: vec![],
                requires: vec![],
                ensures: vec![],
                body: None,
                span: sp,
            })],
            attributes: vec![ast::Attribute {
                name: "doc".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str(
                    "Counter impl".to_string(),
                ))],
                span: sp,
            }],
            span: sp,
        })],
    };
    let mut gen = DocGenerator::new();
    let md = gen.generate(&module);
    assert!(md.contains("## Impl: Counter"));
    assert!(md.contains("Counter impl"));
    assert!(md.contains("## Forge: inc"));

    let weave_file = ast::Module {
        items: vec![ast::Item::Impl(ast::Impl {
            attributes: vec![],
            weave: Some(ast::Type::Path(vec!["Display".to_string()], vec![])),
            target: ast::Type::Path(vec!["Counter".to_string()], vec![]),
            items: vec![],
            span: sp,
        })],
    };
    let mut gen_weave = DocGenerator::new();
    let md_weave = gen_weave.generate(&weave_file);
    assert!(md_weave.contains("## Impl: Display for Counter"));
}

#[test]
fn test_v0840_rlib_doc_static_bridge_and_bytestr() {
    use izel_doc::DocGenerator;
    use izel_parser::ast;
    use izel_span::Span;

    let sp = Span::dummy();
    let module = ast::Module {
        items: vec![
            ast::Item::Static(ast::Static {
                name: "LIMIT".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Prim("i64".to_string()),
                value: Some(ast::Expr::Literal(ast::Literal::ByteStr(b"ok".to_vec()))),
                is_mut: false,
                attributes: vec![ast::Attribute {
                    name: "doc".to_string(),
                    args: vec![ast::Expr::Literal(ast::Literal::Str(
                        "Max limit".to_string(),
                    ))],
                    span: sp,
                }],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "COUNTER".to_string(),
                visibility: ast::Visibility::Open,
                ty: ast::Type::Path(
                    vec!["Tag".to_string()],
                    vec![ast::GenericArg::Expr(ast::Expr::Literal(
                        ast::Literal::ByteStr(vec![
                            0x80, 0xff, b'h', b'i', b'\\', b'"', b'\n', b'\r', b'\t',
                        ]),
                    ))],
                ),
                value: None,
                is_mut: true,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Bridge(ast::Bridge {
                abi: Some("C".to_string()),
                items: vec![ast::Item::Forge(ast::Forge {
                    name: "puts".to_string(),
                    name_span: sp,
                    visibility: ast::Visibility::Open,
                    is_flow: false,
                    generic_params: vec![],
                    params: vec![],
                    ret_type: ast::Type::Prim("i32".to_string()),
                    effects: vec![],
                    requires: vec![],
                    ensures: vec![],
                    body: None,
                    attributes: vec![],
                    span: sp,
                })],
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Bridge(ast::Bridge {
                abi: None,
                items: vec![],
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut gen = DocGenerator::new();
    let md = gen.generate(&module);
    assert!(md.contains("## Static: LIMIT: i64"));
    assert!(md.contains("## Static: ~COUNTER: Tag<b\"\\x80\\xffhi\\\\\\\"\\n\\r\\t\">"));
    assert!(md.contains("## Bridge (C)"));
    assert!(md.contains(
        "## Bridge
"
    ));
}

#[test]
fn test_v0930_rlib_doc_renders_echo_macro_and_wildcard_draw() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![
            ast::Item::Echo(ast::Echo {
                attributes: vec![attr(
                    "doc",
                    vec![ast::Expr::Literal(ast::Literal::Str(
                        "Compile-time echo".to_string(),
                    ))],
                )],
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: dummy_span(),
                },
                span: dummy_span(),
            }),
            ast::Item::Macro(ast::MacroDecl {
                attributes: vec![],
                name: "dbg_all".to_string(),
                params: vec![
                    ast::MacroParam {
                        name: "prefix".to_string(),
                        is_variadic: false,
                        span: dummy_span(),
                    },
                    ast::MacroParam {
                        name: "items".to_string(),
                        is_variadic: true,
                        span: dummy_span(),
                    },
                ],
                body: ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: dummy_span(),
                },
                span: dummy_span(),
            }),
            ast::Item::Draw(ast::Draw {
                path: vec!["std".to_string(), "math".to_string()],
                is_wildcard: true,
                span: dummy_span(),
            }),
        ],
    };
    let docs = generator.generate(&module);
    assert!(docs.contains("## Echo Block"));
    assert!(docs.contains("Compile-time echo"));
    assert!(docs.contains("## Macro `dbg_all`(prefix, items...)"));
    assert!(docs.contains("## Import `std/math/*`"));
}

#[test]
fn test_v01030_doc_static_init_and_deref_ref() {
    let mut generator = DocGenerator::new();
    let module = ast::Module {
        items: vec![ast::Item::Static(ast::Static {
            visibility: ast::Visibility::Open,
            attributes: vec![],
            is_mut: true,
            name: "PTR".to_string(),
            ty: ast::Type::Prim("int".to_string()),
            value: Some(ast::Expr::Unary(
                ast::UnaryOp::Deref,
                Box::new(ast::Expr::Unary(
                    ast::UnaryOp::Ref(true),
                    Box::new(ast::Expr::Unary(
                        ast::UnaryOp::Ref(false),
                        Box::new(ast::Expr::Ident("x".to_string(), dummy_span())),
                    )),
                )),
            )),
            span: dummy_span(),
        })],
    };
    let docs = generator.generate(&module);
    assert!(docs.contains("## Static: ~PTR: int = *&~&x"), "got: {docs}");
}

#[test]
fn test_v01060_rlib_doc_const_expr_path_and_arrays() {
    use izel_doc::DocGenerator;
    use izel_parser::ast;
    use izel_span::{BytePos, SourceId, Span};
    let sp = Span::new(BytePos(0), BytePos(1), SourceId(0));
    let module = ast::Module {
        items: vec![
            ast::Item::Static(ast::Static {
                name: "A".into(),
                ty: ast::Type::Prim("int".into()),
                value: Some(ast::Expr::Path(vec!["limits".into(), "MAX".into()], vec![])),
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "B".into(),
                ty: ast::Type::Prim("int".into()),
                value: Some(ast::Expr::Path(
                    vec!["Box".into(), "SIZE".into()],
                    vec![ast::GenericArg::Type(ast::Type::Prim("int".into()))],
                )),
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "C".into(),
                ty: ast::Type::Slice(Box::new(ast::Type::Prim("int".into()))),
                value: Some(ast::Expr::Array(vec![
                    ast::Expr::Literal(ast::Literal::Int(1)),
                    ast::Expr::Literal(ast::Literal::Int(2)),
                ])),
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "D".into(),
                ty: ast::Type::Slice(Box::new(ast::Type::Prim("int".into()))),
                value: Some(ast::Expr::ArrayRepeat(
                    Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(4))),
                )),
                is_mut: false,
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut gen = DocGenerator::new();
    let md = gen.generate(&module);
    assert!(md.contains("limits::MAX"));
    assert!(md.contains("Box::SIZE::<int>"));
    assert!(md.contains("[1, 2]"));
    assert!(md.contains("[0; 4]"));
}

#[test]
fn test_v01070_rlib_doc_const_expr_call_member_index_struct() {
    use izel_doc::DocGenerator;
    use izel_parser::ast;
    use izel_span::{BytePos, SourceId, Span};
    let sp = Span::new(BytePos(0), BytePos(1), SourceId(0));
    let module = ast::Module {
        items: vec![
            ast::Item::Static(ast::Static {
                name: "C1".into(),
                is_mut: false,
                ty: ast::Type::Prim("int".into()),
                value: Some(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("mk".into(), sp)),
                    vec![
                        ast::Arg {
                            label: None,
                            value: ast::Expr::Literal(ast::Literal::Int(1)),
                            span: sp,
                        },
                        ast::Arg {
                            label: Some("k".into()),
                            value: ast::Expr::Literal(ast::Literal::Int(2)),
                            span: sp,
                        },
                    ],
                )),
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "C2".into(),
                is_mut: false,
                ty: ast::Type::Prim("int".into()),
                value: Some(ast::Expr::Index(
                    Box::new(ast::Expr::Member(
                        Box::new(ast::Expr::Ident("cfg".into(), sp)),
                        "tbl".into(),
                        sp,
                    )),
                    Box::new(ast::Expr::Literal(ast::Literal::Int(0))),
                )),
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "C3".into(),
                is_mut: false,
                ty: ast::Type::Path(vec!["Unit".into()], vec![]),
                value: Some(ast::Expr::StructLiteral {
                    path: ast::Type::Path(vec!["Unit".into()], vec![]),
                    fields: vec![],
                }),
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
            ast::Item::Static(ast::Static {
                name: "C4".into(),
                is_mut: false,
                ty: ast::Type::Path(vec!["Pt".into()], vec![]),
                value: Some(ast::Expr::StructLiteral {
                    path: ast::Type::Path(vec!["Pt".into()], vec![]),
                    fields: vec![("x".into(), ast::Expr::Literal(ast::Literal::Int(7)))],
                }),
                visibility: ast::Visibility::Open,
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut generator = DocGenerator::new();
    let docs = generator.generate(&module);
    assert!(docs.contains("mk(1, k: 2)"), "got: {docs}");
    assert!(docs.contains("cfg.tbl[0]"), "got: {docs}");
    assert!(docs.contains("Unit {}"), "got: {docs}");
    assert!(docs.contains("Pt { x: 7 }"), "got: {docs}");
}

#[test]
fn test_v01080_doc_item_metadata_and_const_exprs() {
    let sp = Span::new(
        izel_span::BytePos(0),
        izel_span::BytePos(0),
        izel_span::SourceId(0),
    );
    let module = ast::Module {
        items: vec![
            ast::Item::Forge(ast::Forge {
                name: "stream".into(),
                name_span: sp,
                visibility: ast::Visibility::Open,
                is_flow: true,
                generic_params: vec![],
                params: vec![ast::Param {
                    name: "xs".into(),
                    ty: ast::Type::Path(vec!["i32".into()], vec![]),
                    default_value: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                    is_variadic: true,
                    span: sp,
                }],
                ret_type: ast::Type::Path(vec!["i32".into()], vec![]),
                effects: vec![],
                attributes: vec![],
                requires: vec![
                    ast::Expr::WitnessNew(Box::new(ast::GenericArg::Type(ast::Type::Path(
                        vec!["Ok".into()],
                        vec![],
                    )))),
                    ast::Expr::Raw(Box::new(ast::Expr::Ident("p".into(), sp))),
                    ast::Expr::Tide(Box::new(ast::Expr::Ident("f".into(), sp))),
                    ast::Expr::Cascade {
                        expr: Box::new(ast::Expr::Ident("r".into(), sp)),
                        context: None,
                    },
                    ast::Expr::Cascade {
                        expr: Box::new(ast::Expr::Ident("r".into(), sp)),
                        context: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                    },
                    ast::Expr::Given {
                        cond: Box::new(ast::Expr::Ident("c".into(), sp)),
                        then_block: ast::Block {
                            stmts: vec![],
                            expr: None,
                            span: sp,
                        },
                        else_expr: None,
                    },
                    ast::Expr::Given {
                        cond: Box::new(ast::Expr::Ident("c".into(), sp)),
                        then_block: ast::Block {
                            stmts: vec![],
                            expr: None,
                            span: sp,
                        },
                        else_expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(2)))),
                    },
                ],
                ensures: vec![],
                body: None,
                span: sp,
            }),
            ast::Item::Shape(ast::Shape {
                name: "Pos".into(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                fields: vec![],
                attributes: vec![],
                invariants: vec![ast::Expr::Ident("x".into(), sp)],
                span: sp,
            }),
            ast::Item::Weave(ast::Weave {
                name: "Ord".into(),
                visibility: ast::Visibility::Open,
                parents: vec![ast::Type::Path(vec!["Eq".into()], vec![])],
                associated_types: vec!["Item".into()],
                methods: vec![],
                attributes: vec![],
                span: sp,
            }),
        ],
    };
    let mut gen = DocGenerator::new();
    let html = gen.generate_html("It's Docs", &module);
    assert!(html.contains("It&#39;s Docs"), "got: {html}");
    assert!(
        html.contains("flow forge stream(xs: i32... = 1)"),
        "got: {html}"
    );
    assert!(html.contains("invariant: <code>x</code>"), "got: {html}");
    assert!(html.contains("Weave: Ord : Eq"), "got: {html}");
    assert!(html.contains("type <code>Item</code>"), "got: {html}");

    let prec_mod = ast::Module {
        items: vec![ast::Item::Shape(ast::Shape {
            name: "PrecShape".into(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![],
            attributes: vec![],
            invariants: vec![
                ast::Expr::Unary(
                    ast::UnaryOp::Neg,
                    Box::new(ast::Expr::Raw(Box::new(ast::Expr::Literal(
                        ast::Literal::Int(1),
                    )))),
                ),
                ast::Expr::Unary(
                    ast::UnaryOp::Neg,
                    Box::new(ast::Expr::Tide(Box::new(ast::Expr::Literal(
                        ast::Literal::Int(2),
                    )))),
                ),
                ast::Expr::Unary(
                    ast::UnaryOp::Neg,
                    Box::new(ast::Expr::Cascade {
                        expr: Box::new(ast::Expr::Ident("v".into(), sp)),
                        context: None,
                    }),
                ),
                ast::Expr::Unary(
                    ast::UnaryOp::Neg,
                    Box::new(ast::Expr::Given {
                        cond: Box::new(ast::Expr::Ident("c".into(), sp)),
                        then_block: ast::Block {
                            stmts: vec![],
                            expr: None,
                            span: sp,
                        },
                        else_expr: None,
                    }),
                ),
            ],
            span: sp,
        })],
    };
    let html2 = gen.generate_html("Prec", &prec_mod);
    assert!(html2.contains("-(raw 1)"), "got: {html2}");
    assert!(html2.contains("-(tide 2)"), "got: {html2}");
    assert!(html2.contains("-(v?)"), "got: {html2}");
    assert!(html2.contains("-(given c { ... })"), "got: {html2}");
}
