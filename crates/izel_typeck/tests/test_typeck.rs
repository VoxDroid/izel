use izel_lexer::{Lexer, TokenKind};
use izel_parser::ast;
use izel_span::{SourceId, Span};
use izel_typeck::type_system::{Effect, EffectSet, Lifetime, PrimType, Type};
use izel_typeck::TypeChecker;

fn parse_module(source: &str) -> ast::Module {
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

    let mut parser = izel_parser::Parser::new(tokens, source.to_string());
    parser.source = source.to_string();
    let cst = parser.parse_source_file();
    let lowerer = izel_ast_lower::Lowerer::new(source);
    lowerer.lower_module(&cst)
}

fn assert_has_diagnostic(checker: &TypeChecker, needle: &str) {
    let messages: Vec<String> = checker
        .diagnostics
        .iter()
        .map(|d| d.message.clone())
        .collect();
    assert!(
        messages.iter().any(|m| m.contains(needle)),
        "expected diagnostic containing '{needle}', got: {messages:?}"
    );
}

fn assert_no_diagnostic(checker: &TypeChecker, needle: &str) {
    let messages: Vec<String> = checker
        .diagnostics
        .iter()
        .map(|d| d.message.clone())
        .collect();
    assert!(
        messages.iter().all(|m| !m.contains(needle)),
        "did not expect diagnostic containing '{needle}', got: {messages:?}"
    );
}

#[test]
fn with_builtins_registers_core_primitive_types_and_ptr() {
    let mut checker = TypeChecker::with_builtins();

    assert_eq!(checker.resolve_name("i32"), Some(Type::Prim(PrimType::I32)));
    assert_eq!(
        checker.resolve_name("bool"),
        Some(Type::Prim(PrimType::Bool))
    );

    let ptr = checker
        .resolve_name("ptr")
        .expect("ptr built-in should exist");
    assert_eq!(
        ptr,
        Type::Pointer(
            Box::new(Type::Prim(PrimType::Void)),
            false,
            Lifetime::Static
        )
    );
}

#[test]
fn nested_scopes_shadow_and_restore_bindings() {
    let mut checker = TypeChecker::with_builtins();
    checker.define("value".to_string(), Type::Prim(PrimType::I32));
    assert_eq!(
        checker.resolve_name("value"),
        Some(Type::Prim(PrimType::I32))
    );

    checker.push_scope();
    checker.define("value".to_string(), Type::Prim(PrimType::Bool));
    assert_eq!(
        checker.resolve_name("value"),
        Some(Type::Prim(PrimType::Bool))
    );

    checker.pop_scope();
    assert_eq!(
        checker.resolve_name("value"),
        Some(Type::Prim(PrimType::I32))
    );
}

#[test]
fn checking_empty_module_emits_no_diagnostics() {
    let mut checker = TypeChecker::with_builtins();
    let module = ast::Module { items: vec![] };

    checker.check_ast(&module);
    assert!(checker.diagnostics.is_empty());
}

#[test]
fn check_project_collects_drawn_module_signatures() {
    let main = parse_module(
        r#"
draw std/io;
forge main() -> i32 {
    helper()
}
"#,
    );

    let imported = parse_module(
        r#"
forge helper() -> i32 {
    7
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    let mut others = std::collections::HashMap::new();
    others.insert("std/io".to_string(), imported);

    checker.check_project(&main, others);

    assert!(
        checker.resolve_name("helper").is_some(),
        "drawn module symbol should be imported into the current scope"
    );
    assert!(checker.handled_modules.contains("std/io"));
    assert!(
        checker.diagnostics.is_empty(),
        "draw/import flow should remain diagnostic-free: {:?}",
        checker.diagnostics
    );
}

#[test]
fn branch_effects_merge_when_forge_declares_union_of_arm_effects() {
    let module = parse_module(
        r#"
forge io_call() -> void !io {}
forge net_call() -> void !net {}

forge choose(flag: bool) -> void !io !net {
    branch flag {
        true => io_call(),
        false => net_call(),
    }
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert!(
        checker.diagnostics.is_empty(),
        "branch arm effects should merge into declared forge effects: {:?}",
        checker.diagnostics
    );
}

#[test]
fn pure_effect_expectation_rejects_io_effect_set() {
    let mut checker = TypeChecker::new();
    let actual = EffectSet::Concrete(vec![Effect::IO]);
    let declared_pure = EffectSet::Concrete(vec![Effect::Pure]);

    assert!(
        !checker.unify_effects(&actual, &declared_pure),
        "effect unification should reject io where pure is required"
    );
}

#[test]
fn dual_missing_decode_is_reported() {
    let encode = ast::Forge {
        name: "encode".to_string(),
        name_span: Span::dummy(),
        visibility: ast::Visibility::Open,
        is_flow: false,
        generic_params: vec![],
        params: vec![],
        ret_type: ast::Type::Prim("i32".to_string()),
        effects: vec![],
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body: None,
        span: Span::dummy(),
    };

    let module = ast::Module {
        items: vec![ast::Item::Dual(ast::Dual {
            name: "Codec".to_string(),
            visibility: ast::Visibility::Open,
            generic_params: vec![],
            items: vec![ast::Item::Forge(encode)],
            attributes: vec![],
            span: Span::dummy(),
        })],
    };

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(
        &checker,
        "must define or elaborate both encode and decode forges",
    );
}

#[test]
fn shape_derive_diagnostics_cover_empty_invalid_and_unsupported_targets() {
    let module = parse_module(
        r#"
@derive()
shape Empty {}

@derive(1)
shape Invalid {}

@derive(NotReal)
shape Unsupported {}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "requires at least one derive target");
    assert_has_diagnostic(&checker, "invalid derive target");
    assert_has_diagnostic(&checker, "unsupported built-in derive");
}

#[test]
fn forge_attribute_macro_diagnostics_cover_invalid_forms() {
    let module = parse_module(
        r#"
@test(1)
forge bad_test() {}

@bench(1)
forge bad_bench() {}

@test
@bench
forge both() {}

@inline(always, never)
forge too_many_inline_args() {}

@inline(maybe)
forge bad_inline_mode() {}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "invalid #[test] usage");
    assert_has_diagnostic(&checker, "invalid #[bench] usage");
    assert_has_diagnostic(&checker, "cannot use #[test] and #[bench] together");
    assert_has_diagnostic(&checker, "invalid #[inline] usage");
    assert_has_diagnostic(&checker, "invalid #[inline] mode");
}

#[test]
fn non_forge_attribute_macro_on_shape_is_rejected() {
    let module = parse_module(
        r#"
@test
shape InvalidUse {}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(
        &checker,
        "attribute macro #[test] can only be applied to forge declarations",
    );
}

#[test]
fn bridge_validation_reports_abi_and_item_rules() {
    let module = parse_module(
        r#"
bridge "Rust" {
    forge ext() {}
    static value: i32 = 1
    shape NotAllowed {}
}

bridge {
    forge missing_abi()
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "bridge ABI 'Rust' is not supported");
    assert_has_diagnostic(&checker, "must be a declaration without a body");
    assert_has_diagnostic(&checker, "cannot define an initializer");
    assert_has_diagnostic(
        &checker,
        "bridge blocks may only contain forge and static declarations",
    );
    assert_has_diagnostic(&checker, "requires an explicit ABI string");
}

#[test]
fn asm_validation_reports_non_raw_and_missing_template() {
    let module = parse_module(
        r#"
forge main() {
    asm!()
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "asm! is only allowed inside raw blocks");
    assert_has_diagnostic(
        &checker,
        "asm! requires at least a template string argument",
    );
}

#[test]
fn asm_validation_reports_non_string_template_inside_raw() {
    let module = parse_module(
        r#"
forge main() {
    raw { asm!(1) }
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(
        &checker,
        "asm! first argument must be a string literal template",
    );
}

#[test]
fn echo_validation_reports_non_const_and_non_ident_pattern_cases() {
    let module = parse_module(
        r#"
forge side() -> void !io {}

echo {
    let x
    let _ = 1
    let y = side()
    side()
    y
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "echo let binding requires an initializer");
    assert_has_diagnostic(
        &checker,
        "echo let bindings currently require identifier patterns",
    );
    assert_has_diagnostic(&checker, "echo initializer is not compile-time evaluable");
    assert_has_diagnostic(&checker, "echo statement is not compile-time evaluable");
    assert_has_diagnostic(
        &checker,
        "echo trailing expression is not compile-time evaluable",
    );
}

#[test]
fn echo_validation_reports_purity_for_effectful_calls() {
    let mut checker = TypeChecker::with_builtins();
    checker.define(
        "log".to_string(),
        Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: EffectSet::Concrete(vec![Effect::IO]),
        },
    );

    let module = ast::Module {
        items: vec![ast::Item::Echo(ast::Echo {
            body: ast::Block {
                stmts: vec![ast::Stmt::Expr(ast::Expr::Call(
                    Box::new(ast::Expr::Ident("log".to_string(), Span::dummy())),
                    vec![],
                ))],
                expr: None,
                span: Span::dummy(),
            },
            attributes: vec![],
            span: Span::dummy(),
        })],
    };

    checker.check_ast(&module);
    assert_has_diagnostic(
        &checker,
        "echo block must be pure and cannot use runtime effects",
    );
}

#[test]
fn check_forge_reports_ensures_violation_for_const_return() {
    let module = parse_module(
        r#"
@ensures(result > 0)
forge bad_ensures() -> i32 {
    0
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "postcondition violation");
}

#[test]
fn error_attribute_is_rejected_on_all_non_scroll_item_kinds() {
    let module = parse_module(
        r#"
@error
weave W {}

@error
ward Bag {}

@error
static x: i32 = 1

@error
forge f() {}

@error
shape S {}

@error
dual shape D {}

@error
type A = i32

@error
echo { 1 }

@error
bridge "C" {}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "found on weave");
    assert_has_diagnostic(&checker, "found on ward 'Bag'");
    assert_has_diagnostic(&checker, "found on static 'x'");
    assert_has_diagnostic(&checker, "found on forge 'f'");
    assert_has_diagnostic(&checker, "found on shape 'S'");
    assert_has_diagnostic(&checker, "found on dual 'D'");
    assert_has_diagnostic(&checker, "found on alias 'A'");
}

#[test]
fn error_attribute_on_echo_and_bridge_is_rejected() {
    let error_attr = ast::Attribute {
        name: "error".to_string(),
        args: vec![],
        span: Span::dummy(),
    };

    let module = ast::Module {
        items: vec![
            ast::Item::Echo(ast::Echo {
                body: ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(1)))),
                    span: Span::dummy(),
                },
                attributes: vec![error_attr.clone()],
                span: Span::dummy(),
            }),
            ast::Item::Bridge(ast::Bridge {
                abi: Some("C".to_string()),
                items: vec![],
                attributes: vec![error_attr],
                span: Span::dummy(),
            }),
        ],
    };

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "found on echo block");
    assert_has_diagnostic(&checker, "found on bridge block");
}

#[test]
fn effect_boundary_invalid_arg_is_reported_and_valid_effect_still_masks() {
    let module = parse_module(
        r#"
@effect_boundary(io, 1)
forge wrapped() -> void !io {}

forge caller() -> void {
    wrapped()
}
"#,
    );

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    assert_has_diagnostic(&checker, "invalid #[effect_boundary] argument");
    assert_no_diagnostic(&checker, "Function has effects");
}

#[test]
fn impl_duplicate_and_orphan_paths_are_exercised() {
    let weave_item = ast::Item::Weave(ast::Weave {
        name: "LocalWeave".to_string(),
        visibility: ast::Visibility::Open,
        parents: vec![],
        associated_types: vec![],
        methods: vec![],
        attributes: vec![],
        span: Span::dummy(),
    });

    let local_impl = ast::Item::Impl(ast::Impl {
        target: ast::Type::Prim("i32".to_string()),
        weave: Some(ast::Type::Prim("LocalWeave".to_string())),
        items: vec![],
        attributes: vec![],
        span: Span::dummy(),
    });

    let duplicate_local_impl = ast::Item::Impl(ast::Impl {
        target: ast::Type::Prim("i32".to_string()),
        weave: Some(ast::Type::Prim("LocalWeave".to_string())),
        items: vec![],
        attributes: vec![],
        span: Span::dummy(),
    });

    let module = ast::Module {
        items: vec![weave_item, local_impl, duplicate_local_impl],
    };

    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);

    let local_impl_count = checker
        .trait_impls
        .get("LocalWeave")
        .map(|v| v.len())
        .unwrap_or(0);
    assert_eq!(local_impl_count, 1, "duplicate impl should not be inserted");

    let orphan_module = ast::Module {
        items: vec![ast::Item::Impl(ast::Impl {
            target: ast::Type::Prim("i32".to_string()),
            weave: Some(ast::Type::Prim("ForeignWeave".to_string())),
            items: vec![],
            attributes: vec![],
            span: Span::dummy(),
        })],
    };

    let mut orphan_checker = TypeChecker::with_builtins();
    orphan_checker.check_ast(&orphan_module);
    assert!(!orphan_checker.trait_impls.contains_key("ForeignWeave"));
}

#[test]
fn typeck_covers_assign_primitives_seek_witness_and_struct_paths() {
    let source = r#"
shape Boxed {
    val: u16,
}

@intrinsic("noop_intrinsic")
forge ext_fn(x: f32) -> never / [pure]

echo {
    let ~a = 1
    a = ext_fn(1.0)
    a = 2
    missing = 3
    a
}

forge helper(p: &i32) -> &i32 {
    p
}

forge main() {
    let ~x: i32 = 1
    x = true
    missing_var = 2
    let b = Boxed { val: 5 }
    let s = seek {
        give 1
    } catch err {
        give 2
    }
}
"#;
    let module = parse_module(source);
    let mut checker = TypeChecker::with_builtins();
    checker.check_ast(&module);
    assert_has_diagnostic(&checker, "echo assignment is not compile-time evaluable");
    assert_has_diagnostic(
        &checker,
        "echo assignment target must reference an existing binding",
    );
    assert_has_diagnostic(&checker, "Type mismatch in assignment");
    assert_has_diagnostic(&checker, "Unknown assignment target 'missing_var'");

    let extra_module = ast::Module {
        items: vec![
            ast::Item::Echo(ast::Echo {
                body: ast::Block {
                    stmts: vec![ast::Stmt::Assign {
                        target: ast::Expr::Literal(ast::Literal::Int(1)),
                        expr: ast::Expr::Literal(ast::Literal::Int(2)),
                        span: Span::dummy(),
                    }],
                    expr: Some(Box::new(ast::Expr::Literal(ast::Literal::Int(0)))),
                    span: Span::dummy(),
                },
                attributes: vec![],
                span: Span::dummy(),
            }),
            ast::Item::Forge(ast::Forge {
                name: "f_non_ident".to_string(),
                name_span: Span::dummy(),
                visibility: ast::Visibility::Open,
                is_flow: false,
                generic_params: vec![],
                params: vec![],
                ret_type: ast::Type::Prim("void".to_string()),
                effects: vec![],
                requires: vec![],
                ensures: vec![],
                body: Some(ast::Block {
                    stmts: vec![
                        ast::Stmt::Let {
                            pat: ast::Pattern::Ident("v".to_string(), false, Span::dummy()),
                            ty: Some(ast::Type::Prim("i32".to_string())),
                            init: Some(ast::Expr::Literal(ast::Literal::Int(1))),
                            span: Span::dummy(),
                        },
                        ast::Stmt::Assign {
                            target: ast::Expr::Literal(ast::Literal::Int(1)),
                            expr: ast::Expr::Path(vec!["v".to_string()], vec![]),
                            span: Span::dummy(),
                        },
                    ],
                    expr: None,
                    span: Span::dummy(),
                }),
                attributes: vec![],
                span: Span::dummy(),
            }),
        ],
    };
    checker.check_ast(&extra_module);
    assert_has_diagnostic(&checker, "echo assignment target must be an identifier");
    assert_has_diagnostic(&checker, "Assignment target must be an identifier");
}

#[test]
fn typecheck_rem_operator_and_const_echo() {
    let module = parse_module(
        "echo R: i32 = 10 % 3
forge main() -> i32 { let x: i32 = 10 % 3
 give x }",
    );
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(
        tc.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        tc.diagnostics
    );
    let div_zero = parse_module(
        "echo BAD: i32 = 10 % 0
",
    );
    let mut tc2 = TypeChecker::with_builtins();
    tc2.check_project(&div_zero, std::collections::HashMap::new());

    // Cover non-integer primitive on LHS with integer literal on RHS
    let non_int_lhs = parse_module("forge mix() -> f64 { let f: f64 = 1.5\n give f + 1 }");
    let mut tc3 = TypeChecker::with_builtins();
    tc3.check_project(&non_int_lhs, std::collections::HashMap::new());
}

#[test]
fn shape_field_access_resolves_concrete_field_types_and_distinct_adts() {
    let source = r#"
shape AgingBucket {
    current_0_30: i32,
    days_31_60: i32,
}

shape OtherRecord {
    ratio: f64,
}

forge total_ar(b: AgingBucket, r: &OtherRecord) -> i32 {
    let total = b.current_0_30 + b.days_31_60
    let _ratio: f64 = r.ratio
    give total
}
"#;
    let module = parse_module(source);
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(
        tc.diagnostics.is_empty(),
        "expected shape field arithmetic to typecheck cleanly, got: {:?}",
        tc.diagnostics
    );

    let aging_ty = tc.resolve_name("AgingBucket").unwrap();
    let other_ty = tc.resolve_name("OtherRecord").unwrap();
    assert_ne!(
        aging_ty, other_ty,
        "distinct shapes must receive distinct ADT DefIds"
    );
}

#[test]
fn test_v0630_ward_qualified_member_resolution_integration() {
    let source = r#"
ward geometry {
    static UNIT: i32 = 1

    shape Point {
        x: i32,
        y: i32,
    }

    forge make_point(x: i32, y: i32) -> Point {
        give Point { x: x, y: y }
    }
}

forge main() -> i32 {
    let p = geometry::make_point(geometry::UNIT, 2)
    give p.x + p.y
}
"#;
    let module = parse_module(source);
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(
        tc.diagnostics.is_empty(),
        "expected ward::member qualified forge & static resolution to typecheck cleanly, got: {:?}",
        tc.diagnostics
    );
}

#[test]
fn test_v0640_nested_ward_overloads_integration() {
    let source = r#"
ward math {
    ward ops {
        static BIAS: i32 = 5
        forge combine(a: i32) -> i32 {
            give a + BIAS
        }
        forge combine(a: i32, b: i32) -> i32 {
            give a + b + BIAS
        }
    }
}

forge main() -> i32 {
    give math::ops::combine(1) + math::ops::combine(2, 3) + math::ops::BIAS
}
"#;
    let module = parse_module(source);
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(
        tc.diagnostics.is_empty(),
        "expected nested ward::subward overloads to typecheck cleanly, got: {:?}",
        tc.diagnostics
    );
}

#[test]
fn test_v0650_ward_forge_effect_boundary_integration() {
    let source = r#"
ward io_mod {
    #[effect_boundary(io)]
    forge safe_op() -> i32 {
        give 1
    }
}

forge main() -> i32 {
    give io_mod::safe_op()
}
"#;
    let module = parse_module(source);
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(
        tc.diagnostics.is_empty(),
        "expected ward effect_boundary forge to typecheck cleanly, got: {:?}",
        tc.diagnostics
    );
    assert!(
        tc.effect_boundaries.contains_key("io_mod::safe_op"),
        "expected qualified effect_boundary entry, got: {:?}",
        tc.effect_boundaries
    );
}

#[test]
fn test_v0660_ward_effect_boundary_no_cross_ward_leak_integration() {
    let source = r#"
ward a {
    #[effect_boundary(io)]
    forge safe_op() -> i32 {
        give 1
    }
}
ward b {
    forge safe_op() -> i32 {
        give 2
    }
}
forge main() -> i32 {
    give a::safe_op() + b::safe_op()
}
"#;
    let module = parse_module(source);
    let mut tc = TypeChecker::with_builtins();
    tc.check_project(&module, std::collections::HashMap::new());
    assert!(tc.diagnostics.is_empty(), "{:?}", tc.diagnostics);
    assert!(tc.effect_boundaries.contains_key("a::safe_op"));
    assert!(!tc.effect_boundaries.contains_key("b::safe_op"));
    assert!(!tc.effect_boundaries.contains_key("safe_op"));

    let src2 = r#"
#[effect_boundary(net)]
forge shared_op(x: i32) -> i32 {
    give x
}
ward a {
    #[effect_boundary(io)]
    forge shared_op() -> i32 {
        give 1
    }
}
forge main() -> i32 {
    give shared_op(0) + a::shared_op()
}
"#;
    let module2 = parse_module(src2);
    let mut tc2 = TypeChecker::with_builtins();
    tc2.check_project(&module2, std::collections::HashMap::new());
    assert!(tc2.diagnostics.is_empty(), "{:?}", tc2.diagnostics);
    assert!(tc2.effect_boundaries.contains_key("a::shared_op"));
    assert!(tc2.effect_boundaries.contains_key("shared_op"));
}

#[test]
fn test_v0780_rlib_colliding_leaf_draw_preserves_first_binding() {
    let mod_a = parse_module("forge tag() -> i64 { give 1 }\n");
    let mod_b = parse_module("forge tag() -> bool { give true }\n");
    let path_a = std::path::PathBuf::from("/virtual/rlib_dir_a/helper.iz");
    let path_b = std::path::PathBuf::from("/virtual/rlib_dir_b/helper.iz");
    let span_a = Span::new(izel_span::BytePos(1), izel_span::BytePos(10), SourceId(1));
    let span_b = Span::new(izel_span::BytePos(1), izel_span::BytePos(10), SourceId(2));
    let main_mod = ast::Module {
        items: vec![
            ast::Item::Draw(ast::Draw {
                path: vec!["dir_a".to_string(), "helper".to_string()],
                is_wildcard: false,
                span: span_a,
            }),
            ast::Item::Draw(ast::Draw {
                path: vec!["dir_b".to_string(), "helper".to_string()],
                is_wildcard: false,
                span: span_b,
            }),
        ],
    };
    let mut tc = TypeChecker::with_builtins();
    tc.ast_modules_by_path.insert(path_a.clone(), mod_a);
    tc.ast_modules_by_path.insert(path_b.clone(), mod_b);
    {
        let mut map = tc.draw_target_paths.write().unwrap();
        map.insert(span_a, path_a);
        map.insert(span_b, path_b);
    }
    tc.check_project(&main_mod, std::collections::HashMap::new());
    assert!(tc.diagnostics.is_empty(), "diags: {:?}", tc.diagnostics);
}

#[test]
fn test_v0790_alias_redraw_and_non_forge_isolation() {
    let mod_a = parse_module(
        "shape Point { x: i64 }
dual Pair { forge left() -> i64 { give 1 } }
scroll Status { Ok }
weave Show { forge show(); }
",
    );
    let mod_b = parse_module(
        "shape Point { y: bool }
",
    );
    let canon_a = std::path::PathBuf::from("/virtual/dir_a/types.iz");
    let canon_b = std::path::PathBuf::from("/virtual/dir_b/types.iz");
    let span1 = Span::new(izel_span::BytePos(1), izel_span::BytePos(15), SourceId(0));
    let span2 = Span::new(izel_span::BytePos(16), izel_span::BytePos(30), SourceId(0));
    let span3 = Span::new(izel_span::BytePos(31), izel_span::BytePos(46), SourceId(0));
    let main_mod = ast::Module {
        items: vec![
            ast::Item::Draw(ast::Draw {
                path: vec!["dir_a".to_string(), "types".to_string()],
                is_wildcard: false,
                span: span1,
            }),
            ast::Item::Draw(ast::Draw {
                path: vec!["types".to_string()],
                is_wildcard: false,
                span: span2,
            }),
            ast::Item::Draw(ast::Draw {
                path: vec!["dir_b".to_string(), "types".to_string()],
                is_wildcard: false,
                span: span3,
            }),
        ],
    };
    let mut tc = TypeChecker::with_builtins();
    tc.ast_modules_by_path.insert(canon_a.clone(), mod_a);
    tc.ast_modules_by_path.insert(canon_b.clone(), mod_b);
    {
        let mut map = tc.draw_target_paths.write().unwrap();
        map.insert(span1, canon_a.clone());
        map.insert(span2, canon_a);
        map.insert(span3, canon_b);
    }
    tc.check_project(&main_mod, std::collections::HashMap::new());
    assert!(tc.resolve_scheme("dir_a::types::Point").is_some());
    assert!(tc.resolve_scheme("types::Point").is_some());
    assert!(tc.resolve_scheme("dir_b::types::Point").is_some());
    assert!(tc.resolve_scheme("types::Pair").is_some());
    assert!(tc.resolve_scheme("types::Status").is_some());
    assert!(tc.resolve_scheme("types::Show").is_some());
    let mut empty_tc = TypeChecker::new();
    empty_tc.env.clear();
    empty_tc.ast_modules.insert(
        "empty_mod".to_string(),
        parse_module("shape EmptyS { v: i64 }"),
    );
    empty_tc.check_ast(&ast::Module {
        items: vec![ast::Item::Draw(ast::Draw {
            path: vec!["empty_mod".to_string()],
            is_wildcard: false,
            span: Span::dummy(),
        })],
    });
}

#[test]
fn test_v0800_colliding_draw_preserves_shape_and_weave_side_tables() {
    let mod_other = parse_module(
        r#"
@packed
shape Boxed { a: i64 }
weave Show {
    forge show(self) -> i64
}
"#,
    );
    let mut main_mod = parse_module(
        r#"
@align(16)
@derive(Debug)
shape Boxed {
    x: i64
}
weave Show {
    forge local_show(self) -> i64
}
draw mod_other
"#,
    );
    if let ast::Item::Shape(sh) = &mut main_mod.items[0] {
        sh.invariants
            .push(ast::Expr::Literal(ast::Literal::Bool(true)));
    }
    let mut mods = std::collections::HashMap::new();
    mods.insert("mod_other".to_string(), mod_other);
    let mut tc = TypeChecker::new();
    tc.check_project(&main_mod, mods);
    assert_eq!(
        tc.shape_layouts.get("Boxed").map(|l| (l.packed, l.align)),
        Some((false, Some(16))),
        "local @align(16) layout must not be clobbered by colliding draw"
    );
    assert!(
        tc.derived_weaves
            .get("Boxed")
            .is_some_and(|d| d.contains("Debug")),
        "local @derive(Debug) must not be clobbered by colliding draw"
    );
    assert_eq!(
        tc.shape_invariants.get("Boxed").map(|v| v.len()),
        Some(1),
        "local shape invariants must not be clobbered by colliding draw"
    );
    assert_eq!(
        tc.weaves.get("Show").map(|w| w
            .methods
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()),
        Some(vec!["local_show"]),
        "local weave definition must not be clobbered by colliding draw"
    );
}

#[test]
fn test_v0810_rlib_colliding_draw_metadata_isolation_and_error_scroll() {
    let mut mod_other = parse_module(
        r#"
@packed
@derive(Debug)
shape PlainBox { a: i64 }
@packed
shape PlainLayoutClash { a: i64 }
@packed
shape DrawnOnlyBox { a: i64 }
weave PlainWeave { forge m(self) -> i64 }
weave DrawnOnlyWeave { forge m(self) -> i64 }
@error
scroll PlainErr { X }
scroll LocalErr { Y }
@error
scroll DrawnOnlyErr { Z }
"#,
    );
    for item in &mut mod_other.items {
        if let ast::Item::Shape(sh) = item {
            sh.invariants
                .push(ast::Expr::Literal(ast::Literal::Bool(true)));
        }
    }
    let main_mod = parse_module(
        r#"
shape PlainBox { x: i64 }
scroll PlainLayoutClash { K }
scroll PlainErr { A }
@error
scroll LocalErr { B }
shape PlainWeave { y: i64 }
draw mod_other
"#,
    );
    let mut mods = std::collections::HashMap::new();
    mods.insert("mod_other".to_string(), mod_other);
    let mut tc = TypeChecker::new();
    tc.check_project(&main_mod, mods);
    assert!(!tc.shape_layouts.get("PlainBox").unwrap().packed);
    assert!(!tc.shape_layouts.contains_key("PlainLayoutClash"));
    assert!(tc.shape_layouts.get("DrawnOnlyBox").unwrap().packed);
    assert!(!tc.derived_weaves.contains_key("PlainBox"));
    assert!(!tc.shape_invariants.contains_key("PlainBox"));
    assert!(!tc.weaves.contains_key("PlainWeave"));
    assert!(tc.weaves.contains_key("DrawnOnlyWeave"));
    assert!(!tc.custom_error_types.contains("PlainErr"));
    assert!(tc.custom_error_types.contains("LocalErr"));
    assert!(tc.custom_error_types.contains("DrawnOnlyErr"));
}

#[test]
fn test_v0820_rlib_colliding_draw_isolates_impl_method_env() {
    let mod_other = parse_module(
        r#"
shape Foo { a: i64 }
impl Foo {
    forge leaked_m(self) -> i64 { give 2 }
}
shape Bar { a: i64 }
impl Bar {
    forge drawn_m(self) -> i64 { give 3 }
}
shape Baz { a: i64 }
impl Baz {
    forge baz_m(self) -> i64 { give 4 }
}
impl i64 {
    forge prim_m(self) -> i64 { give 5 }
}
impl [i64] {
    forge slice_m(self) -> i64 { give 6 }
}
impl pkg::PathTarget {
    forge path_m(self) -> i64 { give 7 }
}
"#,
    );
    let main_mod = parse_module(
        r#"
shape Foo { x: i64 }
shape Bar { x: i64 }
impl Bar {
    forge local_m(self) -> i64 { give 1 }
}
draw mod_other
"#,
    );
    let mut mods = std::collections::HashMap::new();
    mods.insert("mod_other".to_string(), mod_other);
    let mut tc = TypeChecker::new();
    tc.check_project(&main_mod, mods);
    assert!(!tc.method_env.contains_key("Foo"));
    let bar_methods = tc.method_env.get("Bar").unwrap();
    assert!(bar_methods.contains_key("local_m"));
    assert!(!bar_methods.contains_key("drawn_m"));
    assert!(tc.method_env.get("Baz").unwrap().contains_key("baz_m"));
    assert!(tc.method_env.get("i64").unwrap().contains_key("prim_m"));
}

#[test]
fn test_v0830_rlib_colliding_draw_isolates_trait_impls_and_slice_methods() {
    let mod_other = parse_module(
        r#"
weave PlainWeave { forge p(self) -> i64 }
weave LocalWeave { forge lw(self) -> i64 }
weave DrawnOnlyWeave { forge dw(self) -> i64 }
shape Target { x: i64 }
impl PlainWeave for Target {
    forge p(self) -> i64 { 1 }
}
impl LocalWeave for Target {
    forge lw(self) -> i64 { 2 }
}
impl DrawnOnlyWeave for Target {
    forge dw(self) -> i64 { 3 }
}
impl [i64] {
    forge drawn_slice_m(self) -> i64 { 4 }
}
impl (i64, i64) {
    forge tuple_m(self) -> i64 { 5 }
}
"#,
    );
    let main_mod = parse_module(
        r#"
weave PlainWeave { forge p(self) -> i64 }
weave LocalWeave { forge lw(self) -> i64 }
shape LocalShape { y: i64 }
impl LocalWeave for LocalShape {
    forge lw(self) -> i64 { 10 }
}
impl [i64] {
    forge local_slice_m(self) -> i64 { 20 }
}
draw mod_other
"#,
    );
    let mut mods = std::collections::HashMap::new();
    mods.insert("mod_other".to_string(), mod_other);
    let mut tc = TypeChecker::new();
    tc.check_project(&main_mod, mods);
    assert!(!tc.trait_impls.contains_key("PlainWeave"));
    assert_eq!(tc.trait_impls.get("LocalWeave").unwrap().len(), 1);
    assert_eq!(tc.trait_impls.get("DrawnOnlyWeave").unwrap().len(), 1);
    let slice_methods = tc.method_env.get("[i64]").unwrap();
    assert!(slice_methods.contains_key("local_slice_m"));
    assert!(!slice_methods.contains_key("drawn_slice_m"));
}

#[test]
fn test_v0870_rlib_binary_op_validation() {
    let mut tc = TypeChecker::new();
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::And,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::BitXor,
        Box::new(ast::Expr::Literal(ast::Literal::Str("a".into()))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("b".into()))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::BitAnd,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("b".into()))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Pipeline,
        Box::new(ast::Expr::Literal(ast::Literal::Int(1))),
        Box::new(ast::Expr::Literal(ast::Literal::Int(2))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Sub,
        Box::new(ast::Expr::Literal(ast::Literal::Str("a".into()))),
        Box::new(ast::Expr::Literal(ast::Literal::Str("b".into()))),
    ));
    let _ = tc.infer_expr(&ast::Expr::Binary(
        ast::BinaryOp::Add,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
    ));
    assert!(tc.diagnostics.len() >= 6);

    // Right operand invalid while left operand is valid (covers inner_rt invalid branch)
    {
        use izel_parser::ast::{BinaryOp, Expr, Literal};
        let sp = izel_span::Span::dummy();
        let before = tc.diagnostics.len();
        let bad_rhs_add = Expr::Binary(
            BinaryOp::Add,
            Box::new(Expr::Literal(Literal::Int(1))),
            Box::new(Expr::Literal(Literal::Bool(true))),
        );
        let _ = tc.infer_expr(&bad_rhs_add);
        assert!(tc.diagnostics.len() > before);

        // Non-primitive (Error) operands on bitwise op (covers non-Prim branch in BitAnd..Shr)
        let non_prim_bit = Expr::Binary(
            BinaryOp::BitAnd,
            Box::new(Expr::Ident("missing_v0870_lhs".to_string(), sp)),
            Box::new(Expr::Ident("missing_v0870_rhs".to_string(), sp)),
        );
        let _ = tc.infer_expr(&non_prim_bit);
    }
}
