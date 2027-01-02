use izel_mir::optim::{Dce, Licm, PipelineFusion, SelfRecInline};
use izel_mir::BinOp;
use izel_mir::{
    BasicBlock, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn wave10_mir_rlib_optim_branches() {
    {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        let b0 = body.entry;
        let b_dead = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_live = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        body.blocks[b0].terminator = Some(Terminator::Goto(b_live));
        body.blocks[b_dead].terminator = Some(Terminator::Goto(b_live));
        body.blocks.add_edge(b0, b_live, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_dead, b_live, ControlFlow::Unconditional);
        assert!(Dce::run_changed(&mut body));
    }

    {
        let mut body = MirBody::new();
        for _ in 0..3 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        body.blocks[body.entry].instructions = vec![
            Instruction::Call(Some(Local(1)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(2)),
                "filter".into(),
                vec![Operand::Copy(Local(0)), Operand::Copy(Local(1))],
            ),
        ];
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
        assert!(!PipelineFusion::run_changed(&mut body));
    }

    {
        let mut body = MirBody::new();
        for _ in 0..4 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        let b0 = body.entry;
        let b_hdr = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(9))),
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Constant(izel_mir::Constant::Int(10)),
                        Operand::Constant(izel_mir::Constant::Int(2)),
                    ),
                ),
            ],
            terminator: None,
        });
        let b_exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        body.blocks[b0].terminator = Some(Terminator::Goto(b_hdr));
        body.blocks[b_hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b_hdr)],
            b_exit,
        ));
        body.blocks.add_edge(b0, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_hdr, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_hdr, b_exit, ControlFlow::Conditional(false));
        let _ = Licm::run_changed(&mut body);
    }

    {
        let mut big = MirBody::new();
        big.arg_count = 1;
        big.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        for _ in 0..38 {
            big.blocks[big.entry].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
            ));
        }
        big.blocks[big.entry].terminator = Some(Terminator::Return(None));
        assert!(!SelfRecInline::run_for_name(&mut big, "f"));

        let mut sr = MirBody::new();
        sr.arg_count = 1;
        sr.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        sr.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        sr.blocks[sr.entry].instructions = vec![Instruction::Call(
            Some(Local(1)),
            "f".into(),
            vec![Operand::Copy(Local(0)), Operand::Copy(Local(0))],
        )];
        sr.blocks[sr.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!SelfRecInline::run_for_name(&mut sr, "f"));
    }

    // Licm::run_changed rlib split closure (L742, L769, L774): loop with mut ref + assign to mut_ref_taken local
    {
        let mut body = MirBody::new();
        for _ in 0..4 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        let b_entry = body.entry;
        let b_hdr = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_body = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(7))),
                ),
            ],
            terminator: Some(Terminator::Goto(b_hdr)),
        });
        let b_exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        body.blocks[b_entry].terminator = Some(Terminator::Goto(b_hdr));
        body.blocks[b_hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b_body)],
            b_exit,
        ));
        body.blocks
            .add_edge(b_entry, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_body, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_body, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_exit, ControlFlow::Conditional(false));
        let _ = Licm::run_changed(&mut body);
    }
}

#[test]
fn v0960_mir_cast_array_repeat_and_optim() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::optim::{ConstFold, Dce, Gvn, Licm};
    use izel_mir::{Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator};
    use izel_parser::ast::Literal;
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    let mut add_l = |ty: Type, name: &str| {
        let id = Local(body.locals.len());
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    };
    let l0 = add_l(Type::Prim(PrimType::I64), "x");
    let l1 = add_l(Type::Prim(PrimType::I32), "c");
    let l2 = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "a");
    let l3 = add_l(Type::Prim(PrimType::I32), "dead_cast");
    let l4 = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "dead_arr");
    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            l0,
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            l1,
            Rvalue::Cast(Operand::Copy(l0), Type::Prim(PrimType::I64)),
        ));
    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            l2,
            Rvalue::Array(vec![Operand::Copy(l1), Operand::Constant(Constant::Int(2))]),
        ));
    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            l3,
            Rvalue::Cast(Operand::Copy(l0), Type::Prim(PrimType::I64)),
        ));
    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            l4,
            Rvalue::Array(vec![Operand::Copy(l1)]),
        ));
    body.blocks[body.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(l2))));
    ConstFold::run(&mut body);
    Dce::run(&mut body);
    let _ = Licm::run_changed(&mut body);
    let _ = Gvn::run_changed(&mut body);
    assert!(body.blocks[body.entry]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(_, Rvalue::Array(_)))));

    let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
    let i32_ty = Type::Prim(PrimType::I32);
    let slice_ty = Type::Slice(Box::new(i32_ty.clone()));
    let forge = HirForge {
        name: "v0960_lower".to_string(),
        name_span: sp,
        def_id: DefId(0),
        params: vec![],
        ret_type: i32_ty.clone(),
        attributes: vec![],
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Let {
                    def_id: DefId(1),
                    name: "y".to_string(),
                    ty: i32_ty.clone(),
                    init: Some(HirExpr::Cast(
                        Box::new(HirExpr::Literal(Literal::Int(10))),
                        i32_ty.clone(),
                    )),
                    span: sp,
                },
                HirStmt::Expr(HirExpr::Array(
                    vec![
                        HirExpr::Literal(Literal::Int(1)),
                        HirExpr::Literal(Literal::Int(2)),
                    ],
                    slice_ty.clone(),
                )),
                HirStmt::Expr(HirExpr::ArrayRepeat(
                    Box::new(HirExpr::Literal(Literal::Int(5))),
                    Box::new(HirExpr::Literal(Literal::Int(2))),
                    slice_ty.clone(),
                )),
                HirStmt::Expr(HirExpr::ArrayRepeat(
                    Box::new(HirExpr::Literal(Literal::Int(5))),
                    Box::new(HirExpr::Ident(
                        "y".to_string(),
                        DefId(1),
                        i32_ty.clone(),
                        sp,
                    )),
                    slice_ty.clone(),
                )),
                HirStmt::Expr(HirExpr::Each {
                    var: "it".to_string(),
                    iter: Box::new(HirExpr::Array(
                        vec![HirExpr::Literal(Literal::Int(1))],
                        slice_ty.clone(),
                    )),
                    body: HirBlock {
                        stmts: vec![],
                        expr: None,
                        span: sp,
                    },
                }),
            ],
            expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        span: sp,
    };
    let lowered = izel_mir::lower::MirLowerer::new().lower_forge(&forge);
    assert!(!lowered.locals.is_empty());
}

#[test]
fn v0960_rlib_self_rec_inline_cast_and_array() {
    use izel_mir::optim::SelfRecInline;
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };
    use izel_typeck::type_system::{PrimType, Type};

    let mut rec = MirBody::new();
    rec.arg_count = 1;
    for (name, ty) in [
        ("n", Type::Prim(PrimType::I64)),
        ("c", Type::Prim(PrimType::I32)),
        ("arr", Type::Slice(Box::new(Type::Prim(PrimType::I32)))),
        ("res", Type::Prim(PrimType::I64)),
    ] {
        rec.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let b0 = rec.entry;
    let b_base = rec.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(1),
                Rvalue::Cast(Operand::Copy(Local(0)), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(Local(2), Rvalue::Array(vec![Operand::Copy(Local(1))])),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            0,
        ))))),
    });
    let b_rec = rec.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Call(
            Some(Local(3)),
            "self_fn".to_string(),
            vec![Operand::Constant(Constant::Int(0))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });
    rec.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(0, b_base)],
        b_rec,
    ));
    rec.blocks
        .add_edge(b0, b_base, ControlFlow::Conditional(true));
    rec.blocks
        .add_edge(b0, b_rec, ControlFlow::Conditional(false));
    let _ = SelfRecInline::run_for_name(&mut rec, "self_fn");
}

#[test]
fn test_v01130_rlib_licm_mut_ref_operand_and_transitive_hoist() {
    use izel_mir::optim::Licm;
    use izel_mir::{
        BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
        Rvalue, Terminator,
    };
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals = vec![
        LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I64),
        },
        LocalData {
            name: "r".into(),
            ty: Type::Prim(PrimType::I64),
        },
        LocalData {
            name: "a".into(),
            ty: Type::Prim(PrimType::I64),
        },
        LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::I64),
        },
        LocalData {
            name: "c".into(),
            ty: Type::Prim(PrimType::I64),
        },
    ];
    let pre = body.entry;
    let hdr = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(2)),
                    Operand::Constant(Constant::Int(3)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
        ],
        terminator: Some(Terminator::Goto(body.entry)),
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });
    body.blocks[pre]
        .instructions
        .push(Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)));
    body.blocks[pre].terminator = Some(Terminator::Goto(hdr));
    body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(0, exit)],
        hdr,
    ));
    body.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
    body.blocks
        .add_edge(hdr, hdr, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(hdr, exit, ControlFlow::Conditional(true));

    assert!(Licm::run_changed(&mut body));
    assert!(body.blocks[pre]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(2), _))));
    assert!(body.blocks[pre]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(3), _))));
    assert!(body.blocks[hdr]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(4), _))));
}

#[test]
fn test_v100_rlib_raii_drop_resolution_all_branches() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::Literal;
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
    let mut lowerer = MirLowerer::new();
    let guard_def = DefId(88001);
    let plain_adt = DefId(88002);
    lowerer.register_drop_hook(guard_def, "Guard_drop".to_string());

    let a_def = DefId(88010);
    let b_def = DefId(88011);
    let c_def = DefId(88012);
    let d_def = DefId(88013);
    let g_def = DefId(88014);
    let h_def = DefId(88015);
    let forge = HirForge {
        name: "rlib_raii_drop_resolution".to_string(),
        name_span: sp,
        def_id: DefId(88020),
        attributes: vec![],
        params: vec![],
        ret_type: Type::Prim(PrimType::Void),
        body: Some(HirBlock {
            stmts: vec![
                // Tracked call allocation -> auto_drop_fn_for_call = Some
                HirStmt::Let {
                    name: "a".to_string(),
                    def_id: a_def,
                    ty: Type::Prim(PrimType::Str),
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "concat".to_string(),
                            DefId(1),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Literal(Literal::Str("x".to_string())),
                            HirExpr::Literal(Literal::Str("y".to_string())),
                        ],
                        vec![],
                        Type::Prim(PrimType::Str),
                    )),
                    span: sp,
                },
                // Move from tracked ident -> untrack_drop = Some
                HirStmt::Let {
                    name: "b".to_string(),
                    def_id: b_def,
                    ty: Type::Prim(PrimType::Str),
                    init: Some(HirExpr::Ident(
                        "a".to_string(),
                        a_def,
                        Type::Prim(PrimType::Str),
                        sp,
                    )),
                    span: sp,
                },
                // Untracked int binding + move -> untrack_drop = None
                HirStmt::Let {
                    name: "c".to_string(),
                    def_id: c_def,
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Literal(Literal::Int(1))),
                    span: sp,
                },
                HirStmt::Let {
                    name: "d".to_string(),
                    def_id: d_def,
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Ident(
                        "c".to_string(),
                        c_def,
                        Type::Prim(PrimType::I32),
                        sp,
                    )),
                    span: sp,
                },
                // ADT with registered drop hook -> drop_hooks.get = Some
                HirStmt::Let {
                    name: "g".to_string(),
                    def_id: g_def,
                    ty: Type::Adt(guard_def),
                    init: Some(HirExpr::Literal(Literal::Int(7))),
                    span: sp,
                },
                // ADT without drop hook -> drop_hooks.get = None
                HirStmt::Let {
                    name: "h".to_string(),
                    def_id: h_def,
                    ty: Type::Adt(plain_adt),
                    init: Some(HirExpr::Literal(Literal::Int(8))),
                    span: sp,
                },
                // Unbound ident -> vars.get = None
                HirStmt::Let {
                    name: "ub".to_string(),
                    def_id: DefId(88016),
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Ident(
                        "unbound".to_string(),
                        DefId(88999),
                        Type::Prim(PrimType::I32),
                        sp,
                    )),
                    span: sp,
                },
                // Non-allocating ident call -> auto_drop_fn_for_call = None
                HirStmt::Let {
                    name: "na".to_string(),
                    def_id: DefId(88017),
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "plain_fn".to_string(),
                            DefId(88998),
                            Type::Error,
                            sp,
                        )),
                        vec![],
                        vec![],
                        Type::Prim(PrimType::I32),
                    )),
                    span: sp,
                },
                // Non-ident call -> callee != Ident
                HirStmt::Let {
                    name: "ni".to_string(),
                    def_id: DefId(88018),
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Literal(Literal::Int(0))),
                        vec![],
                        vec![],
                        Type::Prim(PrimType::I32),
                    )),
                    span: sp,
                },
            ],
            expr: None,
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        span: sp,
    };
    let body = lowerer.lower_forge(&forge);
    assert!(!body.locals.is_empty());
}

#[test]
fn test_v100_rlib_raii_final_four_branches() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirParam, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::Literal;
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
    let mut lowerer = MirLowerer::new();
    let plain_adt = DefId(89002);
    let h_def = DefId(89010);
    let s_def = DefId(89011);

    // Covers L251 (void forge with tail expr), L1092 (Adt without drop_hook passed to call),
    // and L1094 (consuming call `str_free(s)`).
    let void_with_tail = HirForge {
        name: "void_tail_and_calls".to_string(),
        name_span: sp,
        def_id: DefId(89020),
        attributes: vec![],
        params: vec![],
        ret_type: Type::Prim(PrimType::Void),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Let {
                    name: "h".to_string(),
                    def_id: h_def,
                    ty: Type::Adt(plain_adt),
                    init: Some(HirExpr::Literal(Literal::Int(1))),
                    span: sp,
                },
                HirStmt::Let {
                    name: "s".to_string(),
                    def_id: s_def,
                    ty: Type::Prim(PrimType::Str),
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "concat".to_string(),
                            DefId(1),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Literal(Literal::Str("a".to_string())),
                            HirExpr::Literal(Literal::Str("b".to_string())),
                        ],
                        vec![],
                        Type::Prim(PrimType::Str),
                    )),
                    span: sp,
                },
                // Pass plain_adt (not in drop_hooks) to non-consuming call -> L1092 false
                HirStmt::Expr(HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "use_adt".to_string(),
                        DefId(89090),
                        Type::Error,
                        sp,
                    )),
                    vec![HirExpr::Ident(
                        "h".to_string(),
                        h_def,
                        Type::Adt(plain_adt),
                        sp,
                    )],
                    vec![],
                    Type::Prim(PrimType::Void),
                )),
                // Consuming call `str_free(s)` -> L1094 consuming == true
                HirStmt::Expr(HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "str_free".to_string(),
                        DefId(89091),
                        Type::Error,
                        sp,
                    )),
                    vec![HirExpr::Ident(
                        "s".to_string(),
                        s_def,
                        Type::Prim(PrimType::Str),
                        sp,
                    )],
                    vec![],
                    Type::Prim(PrimType::Void),
                )),
            ],
            expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        span: sp,
    };
    let _ = lowerer.lower_forge(&void_with_tail);

    // Covers L1122 (!self.has_pending_drops() == false during self tail call)
    let rec_def = DefId(89030);
    let p_def = DefId(89031);
    let tmp_def = DefId(89032);
    let rec_with_drop = HirForge {
        name: "rec_with_drop".to_string(),
        name_span: sp,
        def_id: rec_def,
        attributes: vec![],
        params: vec![HirParam {
            name: "n".to_string(),
            def_id: p_def,
            ty: Type::Prim(PrimType::I32),
            default_value: None,
            is_variadic: false,
            span: sp,
        }],
        ret_type: Type::Prim(PrimType::I32),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Let {
                    name: "tmp".to_string(),
                    def_id: tmp_def,
                    ty: Type::Prim(PrimType::Str),
                    init: Some(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "concat".to_string(),
                            DefId(1),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Literal(Literal::Str("x".to_string())),
                            HirExpr::Literal(Literal::Str("y".to_string())),
                        ],
                        vec![],
                        Type::Prim(PrimType::Str),
                    )),
                    span: sp,
                },
                HirStmt::Expr(HirExpr::Return(Some(Box::new(HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "rec_with_drop".to_string(),
                        rec_def,
                        Type::Error,
                        sp,
                    )),
                    vec![HirExpr::Ident(
                        "n".to_string(),
                        p_def,
                        Type::Prim(PrimType::I32),
                        sp,
                    )],
                    vec![],
                    Type::Prim(PrimType::I32),
                ))))),
            ],
            expr: None,
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        span: sp,
    };
    let _ = lowerer.lower_forge(&rec_with_drop);
}
