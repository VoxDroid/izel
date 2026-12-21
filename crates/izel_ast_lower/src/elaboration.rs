use izel_parser::ast;

pub fn elaborate_dual(dual: &mut ast::Dual) -> Option<ast::Item> {
    let mut shape = None;
    let mut encode_fn = None;
    let mut decode_fn = None;

    for item in &dual.items {
        match item {
            ast::Item::Shape(s) => shape = Some(s.clone()),
            ast::Item::Forge(f) => {
                if f.name == "encode" {
                    encode_fn = Some(f.clone());
                }
                if f.name == "decode" {
                    decode_fn = Some(f.clone());
                }
            }
            _ => {}
        }
    }

    if let (Some(s), None, None) = (&shape, &encode_fn, &decode_fn) {
        let encode = derive_encode_from_shape(s);
        let decode = derive_decode_from_shape(s);
        dual.items.push(ast::Item::Forge(encode.clone()));
        dual.items.push(ast::Item::Forge(decode.clone()));
        encode_fn = Some(encode);
        decode_fn = Some(decode);
    } else if let (Some(encode), None) = (&encode_fn, &decode_fn) {
        let decode = if let Some(s) = &shape {
            derive_decode_from_shape(s)
        } else {
            derive_decode_from_encode(&dual.name, encode)
        };
        dual.items.push(ast::Item::Forge(decode.clone()));
        decode_fn = Some(decode);
    } else if let (None, Some(decode)) = (&encode_fn, &decode_fn) {
        let encode = if let Some(s) = &shape {
            derive_encode_from_shape(s)
        } else {
            derive_encode_from_decode(&dual.name, decode)
        };
        dual.items.push(ast::Item::Forge(encode.clone()));
        encode_fn = Some(encode);
    }

    match (&encode_fn, &decode_fn) {
        (Some(encode), Some(decode))
            if !encode.effects.is_empty() || !decode.effects.is_empty() =>
        {
            return Some(generate_roundtrip_test(&dual.name, encode, decode));
        }
        _ => {}
    }

    None
}

fn derive_encode_from_shape(shape: &ast::Shape) -> ast::Forge {
    let mut body_stmts = Vec::new();
    let span = shape.span;

    // let raw = JsonObject::new()
    body_stmts.push(ast::Stmt::Let {
        pat: ast::Pattern::Ident("raw".to_string(), false, span),
        ty: Some(ast::Type::Prim("JsonValue".to_string())),
        init: Some(ast::Expr::Call(
            Box::new(ast::Expr::Ident("JsonObject::new".to_string(), span)),
            vec![],
        )),
        span,
    });

    for field in &shape.fields {
        // raw.set("field", self.field.encode())
        body_stmts.push(ast::Stmt::Expr(ast::Expr::Call(
            Box::new(ast::Expr::Member(
                Box::new(ast::Expr::Ident("raw".to_string(), span)),
                "set".to_string(),
                span,
            )),
            vec![
                ast::Arg {
                    label: None,
                    value: ast::Expr::Literal(ast::Literal::Str(field.name.clone())),
                    span,
                },
                ast::Arg {
                    label: None,
                    value: ast::Expr::Call(
                        Box::new(ast::Expr::Member(
                            Box::new(ast::Expr::Member(
                                Box::new(ast::Expr::Ident("self".to_string(), span)),
                                field.name.clone(),
                                span,
                            )),
                            "encode".to_string(),
                            span,
                        )),
                        vec![],
                    ),
                    span,
                },
            ],
        )));
    }

    ast::Forge {
        name: "encode".to_string(),
        name_span: span,
        visibility: shape.visibility.clone(),
        is_flow: false,
        generic_params: shape.generic_params.clone(),
        params: vec![ast::Param {
            name: "self".into(),
            ty: ast::Type::Pointer(Box::new(ast::Type::SelfType), false),
            default_value: None,
            is_variadic: false,
            span,
        }],
        ret_type: ast::Type::Prim("JsonValue".to_string()),
        effects: vec![],
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: body_stmts,
            expr: Some(Box::new(ast::Expr::Ident("raw".to_string(), span))),
            span,
        }),
        span,
    }
}

fn derive_decode_from_shape(shape: &ast::Shape) -> ast::Forge {
    let mut body_stmts = Vec::new();
    let span = shape.span;
    let mut field_init = Vec::new();

    for field in &shape.fields {
        // let field = raw.get("field").decode()
        body_stmts.push(ast::Stmt::Let {
            pat: ast::Pattern::Ident(field.name.clone(), false, span),
            ty: None,
            init: Some(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Call(
                        Box::new(ast::Expr::Member(
                            Box::new(ast::Expr::Ident("raw".to_string(), span)),
                            "get".to_string(),
                            span,
                        )),
                        vec![ast::Arg {
                            label: None,
                            value: ast::Expr::Literal(ast::Literal::Str(field.name.clone())),
                            span,
                        }],
                    )),
                    "decode".to_string(),
                    span,
                )),
                vec![],
            )),
            span,
        });
        field_init.push((
            field.name.clone(),
            ast::Expr::Ident(field.name.clone(), span),
        ));
    }

    ast::Forge {
        name: "decode".to_string(),
        name_span: span,
        visibility: shape.visibility.clone(),
        is_flow: false,
        generic_params: shape.generic_params.clone(),
        params: vec![ast::Param {
            name: "raw".into(),
            ty: ast::Type::Prim("JsonValue".into()),
            default_value: None,
            is_variadic: false,
            span,
        }],
        ret_type: ast::Type::Cascade(Box::new(ast::Type::SelfType)),
        effects: vec![],
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: body_stmts,
            expr: Some(Box::new(ast::Expr::StructLiteral {
                path: ast::Type::SelfType,
                fields: field_init,
            })),
            span,
        }),
        span,
    }
}

fn generate_roundtrip_test(
    shape_name: &str,
    encode: &ast::Forge,
    decode: &ast::Forge,
) -> ast::Item {
    let span = encode.span;
    let mut effects = encode.effects.clone();
    for eff in &decode.effects {
        if !effects.contains(eff) {
            effects.push(eff.clone());
        }
    }

    ast::Item::Forge(ast::Forge {
        name: format!("{}_test", shape_name),
        name_span: span,
        visibility: ast::Visibility::Hidden,
        is_flow: false,
        generic_params: encode.generic_params.clone(),
        params: vec![ast::Param {
            name: "input".to_string(),
            ty: encode
                .params
                .first()
                .map(|p| p.ty.clone())
                .unwrap_or_else(|| ast::Type::Path(vec![shape_name.to_string()], vec![])),
            default_value: None,
            is_variadic: false,
            span,
        }],
        ret_type: ast::Type::Prim("void".into()),
        effects,
        attributes: vec![ast::Attribute {
            name: "test".into(),
            args: vec![],
            span,
        }],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: vec![
                ast::Stmt::Let {
                    pat: ast::Pattern::Ident("encoded".to_string(), false, span),
                    ty: None,
                    init: Some(ast::Expr::Call(
                        Box::new(ast::Expr::Ident("encode".to_string(), span)),
                        vec![ast::Arg {
                            label: None,
                            value: ast::Expr::Ident("input".to_string(), span),
                            span,
                        }],
                    )),
                    span,
                },
                ast::Stmt::Let {
                    pat: ast::Pattern::Ident("decoded".to_string(), false, span),
                    ty: None,
                    init: Some(ast::Expr::Call(
                        Box::new(ast::Expr::Ident("decode".to_string(), span)),
                        vec![ast::Arg {
                            label: None,
                            value: ast::Expr::Ident("encoded".to_string(), span),
                            span,
                        }],
                    )),
                    span,
                },
                ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("assert".to_string(), span)),
                    vec![ast::Arg {
                        label: None,
                        value: ast::Expr::Binary(
                            ast::BinaryOp::Eq,
                            Box::new(ast::Expr::Ident("decoded".to_string(), span)),
                            Box::new(ast::Expr::Ident("input".to_string(), span)),
                        ),
                        span,
                    }],
                )),
            ],
            expr: None,
            span,
        }),
        span,
    })
}

fn derive_decode_from_encode(dual_name: &str, encode: &ast::Forge) -> ast::Forge {
    let span = encode.span;
    let target_ty = encode
        .params
        .first()
        .map(|p| p.ty.clone())
        .unwrap_or_else(|| ast::Type::Prim(dual_name.to_string()));
    ast::Forge {
        name: "decode".to_string(),
        name_span: span,
        visibility: encode.visibility.clone(),
        is_flow: false,
        generic_params: encode.generic_params.clone(),
        params: vec![ast::Param {
            name: "raw".into(),
            ty: encode.ret_type.clone(),
            default_value: None,
            is_variadic: false,
            span,
        }],
        ret_type: ast::Type::Cascade(Box::new(target_ty)),
        effects: encode.effects.clone(),
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Ident("raw".to_string(), span)),
                    "decode".to_string(),
                    span,
                )),
                vec![],
            ))),
            span,
        }),
        span,
    }
}

fn derive_encode_from_decode(dual_name: &str, decode: &ast::Forge) -> ast::Forge {
    let span = decode.span;
    let input_ty = match &decode.ret_type {
        ast::Type::Cascade(inner) | ast::Type::Optional(inner) => (**inner).clone(),
        other => other.clone(),
    };
    let wire_ty = decode
        .params
        .first()
        .map(|p| p.ty.clone())
        .unwrap_or_else(|| ast::Type::Prim(format!("{}Wire", dual_name)));
    ast::Forge {
        name: "encode".to_string(),
        name_span: span,
        visibility: decode.visibility.clone(),
        is_flow: false,
        generic_params: decode.generic_params.clone(),
        params: vec![ast::Param {
            name: "value".into(),
            ty: input_ty,
            default_value: None,
            is_variadic: false,
            span,
        }],
        ret_type: wire_ty,
        effects: decode.effects.clone(),
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body: Some(ast::Block {
            stmts: vec![],
            expr: Some(Box::new(ast::Expr::Call(
                Box::new(ast::Expr::Member(
                    Box::new(ast::Expr::Ident("value".to_string(), span)),
                    "encode".to_string(),
                    span,
                )),
                vec![],
            ))),
            span,
        }),
        span,
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_span::Span;

    fn span() -> Span {
        Span::dummy()
    }

    fn mk_forge(name: &str, effects: &[&str]) -> ast::Forge {
        ast::Forge {
            name: name.to_string(),
            name_span: span(),
            visibility: ast::Visibility::Hidden,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::SelfType,
            effects: effects.iter().map(|eff| (*eff).to_string()).collect(),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: span(),
        }
    }

    fn mk_shape(name: &str) -> ast::Shape {
        ast::Shape {
            name: name.to_string(),
            visibility: ast::Visibility::Hidden,
            generic_params: vec![],
            fields: vec![ast::Field {
                name: "v".to_string(),
                visibility: ast::Visibility::Hidden,
                ty: ast::Type::Prim("i32".to_string()),
                span: span(),
            }],
            attributes: vec![],
            invariants: vec![],
            span: span(),
        }
    }

    fn mk_dual(name: &str, items: Vec<ast::Item>) -> ast::Dual {
        ast::Dual {
            name: name.to_string(),
            visibility: ast::Visibility::Hidden,
            generic_params: vec![],
            items,
            attributes: vec![],
            span: span(),
        }
    }

    fn find_forge<'a>(items: &'a [ast::Item], name: &str) -> Option<&'a ast::Forge> {
        items.iter().find_map(|item| match item {
            ast::Item::Forge(forge) if forge.name == name => Some(forge),
            _ => None,
        })
    }

    #[test]
    fn elaborate_dual_encode_only_generates_decode_and_ignores_non_forge_items() {
        let mut dual = mk_dual(
            "Codec",
            vec![
                ast::Item::Scroll(ast::Scroll {
                    name: "Kind".to_string(),
                    visibility: ast::Visibility::Hidden,
                    variants: vec![],
                    attributes: vec![],
                    span: span(),
                }),
                ast::Item::Forge(mk_forge("encode", &[])),
            ],
        );

        let generated = elaborate_dual(&mut dual);

        assert!(generated.is_none());
        assert!(find_forge(&dual.items, "encode").is_some());
        assert!(find_forge(&dual.items, "decode").is_some());
    }

    #[test]
    fn elaborate_dual_decode_only_generates_encode_and_roundtrip_test_when_effectful() {
        let mut dual = mk_dual("Codec", vec![ast::Item::Forge(mk_forge("decode", &["io"]))]);

        let generated = elaborate_dual(&mut dual);

        assert!(find_forge(&dual.items, "encode").is_some());
        assert!(find_forge(&dual.items, "decode").is_some());

        assert!(matches!(
            generated,
            Some(ast::Item::Forge(ref roundtrip))
                if roundtrip.name == "Codec_test"
                    && roundtrip.effects.iter().any(|eff| eff == "io")
                    && roundtrip.attributes.iter().any(|attr| attr.name == "test")
        ));
    }

    #[test]
    fn elaborate_dual_shape_only_generates_encode_and_decode_without_roundtrip() {
        let mut dual = mk_dual("Point", vec![ast::Item::Shape(mk_shape("Point"))]);

        let generated = elaborate_dual(&mut dual);

        assert!(generated.is_none());
        assert_eq!(dual.items.len(), 3);
        assert!(find_forge(&dual.items, "encode").is_some());
        assert!(find_forge(&dual.items, "decode").is_some());
    }

    #[test]
    fn elaborate_dual_nested_shape_generates_symmetric_json_codec_and_roundtrip() {
        let span = izel_span::Span::dummy();
        let nested_shape = ast::Shape {
            name: "AstNode".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            fields: vec![
                ast::Field {
                    name: "kind".to_string(),
                    ty: ast::Type::Prim("str".to_string()),
                    visibility: ast::Visibility::Open,
                    span,
                },
                ast::Field {
                    name: "child".to_string(),
                    ty: ast::Type::Path(vec!["AstNode".to_string()], vec![]),
                    visibility: ast::Visibility::Open,
                    span,
                },
            ],
            attributes: vec![],
            invariants: vec![],
            span,
        };

        let mut dual = mk_dual("AstNode", vec![ast::Item::Shape(nested_shape)]);
        let generated = elaborate_dual(&mut dual);
        assert!(generated.is_none());

        let encode = find_forge(&dual.items, "encode").expect("derived encode");
        let decode = find_forge(&dual.items, "decode").expect("derived decode");
        assert!(matches!(encode.ret_type, ast::Type::Prim(ref t) if t == "JsonValue"));
        assert!(matches!(decode.ret_type, ast::Type::Cascade(_)));

        let encode_body = encode.body.as_ref().expect("encode body");
        let decode_body = decode.body.as_ref().expect("decode body");
        // 1 let raw + 2 raw.set(...) calls = 3 stmts
        assert_eq!(encode_body.stmts.len(), 3);
        // 2 field decodes
        assert_eq!(decode_body.stmts.len(), 2);

        // Effectful encode + decode generates #[test] round-trip verification.
        let mut eff_encode = encode.clone();
        eff_encode.effects.push("io".to_string());
        let mut eff_decode = decode.clone();
        eff_decode.effects.push("io".to_string());
        eff_decode.effects.push("alloc".to_string());
        let mut eff_dual = mk_dual(
            "AstNode",
            vec![ast::Item::Forge(eff_encode), ast::Item::Forge(eff_decode)],
        );
        let roundtrip_item =
            elaborate_dual(&mut eff_dual).expect("effectful dual should emit round-trip test");
        assert!(matches!(
            roundtrip_item,
            ast::Item::Forge(ref f) if f.name == "AstNode_test"
        ));
    }

    #[test]
    fn elaborate_dual_preserves_decode_param_and_cascade_return_types() {
        let mut dec = mk_forge("decode", &[]);
        dec.params.push(ast::Param {
            name: "raw".to_string(),
            ty: ast::Type::Prim("str".to_string()),
            default_value: None,
            is_variadic: false,
            span: span(),
        });
        dec.ret_type = ast::Type::Cascade(Box::new(ast::Type::Prim("Point".to_string())));
        let mut dual = mk_dual("Point", vec![ast::Item::Forge(dec)]);
        assert!(elaborate_dual(&mut dual).is_none());
        let enc = find_forge(&dual.items, "encode").expect("derived encode");
        assert!(matches!(enc.ret_type, ast::Type::Prim(ref s) if s == "str"));
        assert_eq!(enc.params.len(), 1);
        assert!(matches!(enc.params[0].ty, ast::Type::Prim(ref s) if s == "Point"));

        // Also cover Optional(T) unwrap in derive_encode_from_decode
        let mut dec_opt = mk_forge("decode", &[]);
        dec_opt.ret_type = ast::Type::Optional(Box::new(ast::Type::Prim("Item".to_string())));
        let mut dual_opt = mk_dual("Item", vec![ast::Item::Forge(dec_opt)]);
        assert!(elaborate_dual(&mut dual_opt).is_none());
        let enc_opt = find_forge(&dual_opt.items, "encode").expect("derived encode opt");
        assert!(matches!(enc_opt.params[0].ty, ast::Type::Prim(ref s) if s == "Item"));

        // Also cover encode.params.first() == Some(...) in derive_decode_from_encode
        let mut enc_p = mk_forge("encode", &[]);
        enc_p.params.push(ast::Param {
            name: "val".to_string(),
            ty: ast::Type::Prim("Item".to_string()),
            default_value: None,
            is_variadic: false,
            span: span(),
        });
        enc_p.ret_type = ast::Type::Prim("str".to_string());
        let mut dual_enc = mk_dual("Item", vec![ast::Item::Forge(enc_p)]);
        assert!(elaborate_dual(&mut dual_enc).is_none());
        let dec_p = find_forge(&dual_enc.items, "decode").expect("derived decode");
        assert!(matches!(dec_p.params[0].ty, ast::Type::Prim(ref s) if s == "str"));

        // Pure encode + effectful decode covers RHS of (!encode.effects.is_empty() || !decode.effects.is_empty())
        let mut mixed_dual = mk_dual(
            "Mixed",
            vec![
                ast::Item::Forge(mk_forge("encode", &[])),
                ast::Item::Forge(mk_forge("decode", &["io"])),
            ],
        );
        assert!(elaborate_dual(&mut mixed_dual).is_some());
    }

    #[test]
    fn generate_roundtrip_test_falls_back_to_shape_name_when_encode_has_no_params() {
        let span = izel_span::Span::dummy();
        let empty_encode = ast::Forge {
            name: "encode".to_string(),
            name_span: span,
            visibility: ast::Visibility::Open,
            is_flow: false,
            generic_params: vec![],
            params: vec![],
            ret_type: ast::Type::Prim("str".to_string()),
            effects: vec![],
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            body: None,
            span,
        };
        let item = generate_roundtrip_test("EmptyDual", &empty_encode, &empty_encode);
        assert!(
            matches!(item, ast::Item::Forge(ref f) if f.params.len() == 1 && matches!(&f.params[0].ty, ast::Type::Path(seg, args) if seg == &vec!["EmptyDual".to_string()] && args.is_empty()))
        );
    }
}
