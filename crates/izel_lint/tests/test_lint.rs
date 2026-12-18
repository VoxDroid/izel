use izel_diagnostics::warning;
use izel_lint::{default_lint_manager, Lint, LintContext, LintManager, NoOpLint};
use izel_parser::ast;
use izel_span::Span;

struct PositiveLint;

impl Lint<i32> for PositiveLint {
    fn name(&self) -> &str {
        "positive_lint"
    }

    fn check(&self, ast: &i32, context: &mut LintContext) {
        if *ast > 0 {
            context.report(warning("value is positive"));
        }
    }
}

fn mk_forge(name: &str, params: Vec<&str>, body: Option<ast::Block>) -> ast::Forge {
    ast::Forge {
        name: name.to_string(),
        name_span: Span::dummy(),
        visibility: ast::Visibility::Open,
        is_flow: false,
        generic_params: vec![],
        params: params
            .into_iter()
            .map(|p| ast::Param {
                name: p.to_string(),
                ty: ast::Type::Prim("i32".to_string()),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            })
            .collect(),
        ret_type: ast::Type::Prim("void".to_string()),
        effects: vec![],
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        body,
        span: Span::dummy(),
    }
}

#[test]
fn lint_manager_runs_registered_lints() {
    let mut manager = LintManager::<i32>::new();
    manager.add(PositiveLint);

    let diagnostics = manager.run(&7);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].message, "value is positive");
}

#[test]
fn noop_lint_reports_no_diagnostics() {
    let mut manager = LintManager::<i32>::new();
    manager.add(NoOpLint);

    let diagnostics = manager.run(&7);
    assert!(diagnostics.is_empty());
}

#[test]
fn lint_defaults_and_noop_name_are_covered() {
    let mut context = LintContext::default();
    assert!(context.diagnostics.is_empty());
    context.report(warning("x"));
    assert_eq!(context.diagnostics.len(), 1);

    let mut manager = LintManager::<i32>::default();
    manager.add(NoOpLint);
    assert_eq!(<NoOpLint as Lint<i32>>::name(&NoOpLint), "no_op");
    assert!(manager.run(&0).is_empty());
}

#[test]
fn default_lint_manager_checks_all_registered_lints_recursively() {
    let manager = default_lint_manager();
    assert_eq!(manager.lints[0].name(), "snake_case_forge");
    assert_eq!(manager.lints[1].name(), "empty_forge_body");
    assert_eq!(manager.lints[2].name(), "pascal_case_type");
    assert_eq!(manager.lints[3].name(), "duplicate_param");
    assert_eq!(manager.lints[4].name(), "empty_zone");

    let empty_zone = ast::Expr::Zone {
        name: "scratch".to_string(),
        body: ast::Block {
            stmts: vec![],
            expr: None,
            span: Span::dummy(),
        },
    };
    let nested_zone = ast::Expr::Zone {
        name: "outer".to_string(),
        body: ast::Block {
            stmts: vec![
                ast::Stmt::Expr(empty_zone),
                ast::Stmt::Let {
                    pat: ast::Pattern::Wildcard,
                    ty: None,
                    init: None,
                    span: Span::dummy(),
                },
            ],
            expr: None,
            span: Span::dummy(),
        },
    };

    let module = ast::Module {
        items: vec![
            ast::Item::Forge(mk_forge(
                "BadName",
                vec!["x", "x", "_"],
                Some(ast::Block {
                    stmts: vec![],
                    expr: None,
                    span: Span::dummy(),
                }),
            )),
            ast::Item::Forge(mk_forge(
                "good_name",
                vec!["a"],
                Some(ast::Block {
                    stmts: vec![],
                    expr: Some(Box::new(nested_zone)),
                    span: Span::dummy(),
                }),
            )),
            ast::Item::Forge(mk_forge("decl_only", vec![], None)),
            ast::Item::Shape(ast::Shape {
                name: "Point".to_string(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                fields: vec![],
                attributes: vec![],
                invariants: vec![],
                span: Span::dummy(),
            }),
            ast::Item::Ward(ast::Ward {
                name: "net".to_string(),
                visibility: ast::Visibility::Open,
                items: vec![
                    ast::Item::Scroll(ast::Scroll {
                        name: "bad_scroll".to_string(),
                        visibility: ast::Visibility::Open,
                        variants: vec![],
                        attributes: vec![],
                        span: Span::dummy(),
                    }),
                    ast::Item::Weave(ast::Weave {
                        name: "bad_weave".to_string(),
                        visibility: ast::Visibility::Open,
                        parents: vec![],
                        associated_types: vec![],
                        methods: vec![],
                        attributes: vec![],
                        span: Span::dummy(),
                    }),
                ],
                attributes: vec![],
                span: Span::dummy(),
            }),
            ast::Item::Dual(ast::Dual {
                name: "bad_dual".to_string(),
                visibility: ast::Visibility::Open,
                generic_params: vec![],
                items: vec![],
                attributes: vec![],
                span: Span::dummy(),
            }),
        ],
    };

    let diags = manager.run(&module);
    let msgs: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("snake_case")));
    assert!(msgs.iter().any(|m| m.contains("empty body")));
    assert!(msgs.iter().any(|m| m.contains("scroll 'bad_scroll'")));
    assert!(msgs.iter().any(|m| m.contains("weave 'bad_weave'")));
    assert!(msgs.iter().any(|m| m.contains("dual 'bad_dual'")));
    assert!(msgs.iter().any(|m| m.contains("duplicate parameter 'x'")));
    assert!(msgs.iter().any(|m| m.contains("zone 'scratch'")));
}

#[test]
fn self_assign_lint_reports_redundant_assignment() {
    let manager = default_lint_manager();
    let span = Span::dummy();
    let module = ast::Module {
        items: vec![ast::Item::Forge(mk_forge(
            "keep_value",
            vec![],
            Some(ast::Block {
                stmts: vec![ast::Stmt::Assign {
                    target: ast::Expr::Ident("x".to_string(), span),
                    expr: ast::Expr::Ident("x".to_string(), span),
                    span,
                }],
                expr: None,
                span,
            }),
        ))],
    };
    let diags = manager.run(&module);
    assert!(diags
        .iter()
        .any(|d| d.message.contains("redundant self-assignment to 'x'")));
    assert_eq!(izel_lint::SelfAssignLint.name(), "self_assign");
}

#[test]
fn unreachable_after_give_lint_reports_dead_statements() {
    let manager = default_lint_manager();
    let span = Span::dummy();
    let module = ast::Module {
        items: vec![ast::Item::Forge(mk_forge(
            "early_exit",
            vec![],
            Some(ast::Block {
                stmts: vec![
                    ast::Stmt::Expr(ast::Expr::Return(Box::new(ast::Expr::Ident(
                        "x".to_string(),
                        span,
                    )))),
                    ast::Stmt::Expr(ast::Expr::Ident("y".to_string(), span)),
                ],
                expr: None,
                span,
            }),
        ))],
    };
    let diags = manager.run(&module);
    assert!(diags
        .iter()
        .any(|d| d.message.contains("unreachable statement after `give`")));
    assert_eq!(
        izel_lint::UnreachableAfterGiveLint.name(),
        "unreachable_after_give"
    );
}

#[test]
fn boolean_comparison_lint_reports_redundant_bool_checks() {
    let manager = default_lint_manager();
    let span = Span::dummy();
    let flag = ast::Expr::Ident("flag".to_string(), span);
    let eq_true = ast::Expr::Binary(
        ast::BinaryOp::Eq,
        Box::new(flag.clone()),
        Box::new(ast::Expr::Literal(ast::Literal::Bool(true))),
    );
    let false_ne = ast::Expr::Binary(
        ast::BinaryOp::Ne,
        Box::new(ast::Expr::Literal(ast::Literal::Bool(false))),
        Box::new(flag.clone()),
    );
    let module = ast::Module {
        items: vec![ast::Item::Forge(mk_forge(
            "check_flags",
            vec![],
            Some(ast::Block {
                stmts: vec![
                    ast::Stmt::Let {
                        pat: ast::Pattern::Ident("a".to_string(), false, span),
                        ty: None,
                        init: Some(eq_true.clone()),
                        span,
                    },
                    ast::Stmt::Let {
                        pat: ast::Pattern::Ident("uninit".to_string(), false, span),
                        ty: None,
                        init: None,
                        span,
                    },
                    ast::Stmt::Assign {
                        target: ast::Expr::Ident("a".to_string(), span),
                        expr: false_ne.clone(),
                        span,
                    },
                    ast::Stmt::Expr(ast::Expr::Given {
                        cond: Box::new(eq_true.clone()),
                        then_block: ast::Block {
                            stmts: vec![],
                            expr: Some(Box::new(ast::Expr::Zone {
                                name: "z".to_string(),
                                body: ast::Block {
                                    stmts: vec![ast::Stmt::Expr(ast::Expr::While {
                                        cond: Box::new(false_ne.clone()),
                                        body: ast::Block {
                                            stmts: vec![],
                                            expr: None,
                                            span,
                                        },
                                    })],
                                    expr: None,
                                    span,
                                },
                            })),
                            span,
                        },
                        else_expr: Some(Box::new(ast::Expr::Return(Box::new(eq_true)))),
                    }),
                ],
                expr: None,
                span,
            }),
        ))],
    };
    let diags = manager.run(&module);
    let bool_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            d.message
                .contains("redundant comparison with boolean literal")
        })
        .collect();
    assert_eq!(bool_diags.len(), 5);
    assert_eq!(
        izel_lint::BooleanComparisonLint.name(),
        "boolean_comparison"
    );
}

#[test]
fn v026_unused_var_dead_import_overspecified_effect_and_multi_edit_fixits() {
    use izel_ast_lower::Lowerer;
    use izel_diagnostics::apply_fixit;
    use izel_lexer::{Lexer, TokenKind};
    use izel_lint::{collect_fixits, default_lint_manager};
    use izel_parser::Parser;
    use izel_span::SourceId;

    let src = "\
draw std/math;
draw std/math;
draw helper_mod;

forge computeVal(x: i32) -> i32 !io {
    let unused_tmp: i32 = 99;
    give x + 1;
}

forge main() -> i32 {
    give computeVal(41);
}
";
    let mut lexer = Lexer::new(src, SourceId(0));
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_token();
        let k = tok.kind;
        tokens.push(tok);
        if k == TokenKind::Eof {
            break;
        }
    }
    let mut parser = Parser::new(tokens, src.to_string());
    let cst = parser.parse_source_file();
    let ast = Lowerer::new(src).lower_module(&cst);

    let diags = default_lint_manager().run(&ast);
    let codes: Vec<&str> = diags.iter().filter_map(|d| d.code.as_deref()).collect();
    assert!(codes.contains(&"W0001"), "expected W0001 in {:?}", codes);
    assert!(codes.contains(&"W0009"), "expected W0009 in {:?}", codes);
    assert!(codes.contains(&"W0010"), "expected W0010 in {:?}", codes);
    assert!(codes.contains(&"W0011"), "expected W0011 in {:?}", codes);

    let fixits = collect_fixits(&ast, src);
    let rename = fixits
        .iter()
        .find(|f| f.code == "W0001")
        .expect("expected W0001 multi-edit fixit");
    assert_eq!(rename.edits.len(), 2, "should rename both declaration and call site");
    let renamed = apply_fixit(src, rename);
    assert!(renamed.contains("forge compute_val("));
    assert!(renamed.contains("give compute_val(41);"));

    let unused_fix = fixits
        .iter()
        .find(|f| f.code == "W0009")
        .expect("expected W0009 fixit");
    let prefixed = apply_fixit(src, unused_fix);
    assert!(prefixed.contains("let _unused_tmp: i32 = 99;"));

    let dead_imp_fix = fixits
        .iter()
        .find(|f| f.code == "W0010")
        .expect("expected W0010 fixit");
    let cleaned = apply_fixit(src, dead_imp_fix);
    assert!(cleaned.len() < src.len());
}
