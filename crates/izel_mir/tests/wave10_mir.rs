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

#[test]
fn test_v100_track_a_raii_soundness_and_coverage() {
    use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_mir::Instruction;
    use izel_parser::ast::{Literal, Pattern};
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
    let str_ty = Type::Prim(PrimType::Str);
    let i32_ty = Type::Prim(PrimType::I32);
    let void_ty = Type::Prim(PrimType::Void);
    let ptr_ty = Type::Pointer(
        Box::new(Type::Prim(PrimType::U8)),
        false,
        izel_typeck::type_system::Lifetime::Static,
    );

    let count_calls = |body: &izel_mir::MirBody, name: &str| -> usize {
        body.blocks
            .node_weights()
            .flat_map(|bb| bb.instructions.iter())
            .filter(|i| matches!(i, Instruction::Call(_, n, _) if n == name))
            .count()
    };

    // 1. Self-assignment (s = s) must not emit old_df(s), and s is still dropped once at scope exit.
    {
        let mut lowerer = MirLowerer::new();
        let s_def = DefId(91001);
        let forge = HirForge {
            name: "self_assign".to_string(),
            name_span: sp,
            def_id: DefId(91010),
            attributes: vec![],
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "s".to_string(),
                        def_id: s_def,
                        ty: str_ty.clone(),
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
                            str_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Assign {
                        def_id: s_def,
                        expr: HirExpr::Ident("s".to_string(), s_def, str_ty.clone(), sp),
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
        assert_eq!(count_calls(&body, "__izel_auto_free"), 1);
    }

    // 2. Per-parameter consuming calls: strmap_set / write_ptr do NOT untrack arg 0;
    //    json_free_str DOES untrack arg 0; vec_push_grow(v, 10) avoids old_df(v).
    {
        let mut lowerer = MirLowerer::new();
        let m_def = DefId(91101);
        let p_def = DefId(91102);
        let j_def = DefId(91103);
        let v_def = DefId(91104);
        let forge = HirForge {
            name: "per_param_consume".to_string(),
            name_span: sp,
            def_id: DefId(91110),
            attributes: vec![],
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "m".to_string(),
                        def_id: m_def,
                        ty: ptr_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "strmap_new".to_string(),
                                DefId(2),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(4))],
                            vec![],
                            ptr_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "strmap_set".to_string(),
                            DefId(3),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Ident("m".to_string(), m_def, ptr_ty.clone(), sp),
                            HirExpr::Literal(Literal::Str("k".to_string())),
                            HirExpr::Literal(Literal::Int(1)),
                        ],
                        vec![],
                        void_ty.clone(),
                    )),
                    HirStmt::Let {
                        name: "p".to_string(),
                        def_id: p_def,
                        ty: ptr_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "map_new".to_string(),
                                DefId(4),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(4))],
                            vec![],
                            ptr_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "write_ptr".to_string(),
                            DefId(5),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Ident("p".to_string(), p_def, ptr_ty.clone(), sp),
                            HirExpr::Literal(Literal::Int(0)),
                            HirExpr::Literal(Literal::Int(0)),
                        ],
                        vec![],
                        void_ty.clone(),
                    )),
                    HirStmt::Let {
                        name: "j".to_string(),
                        def_id: j_def,
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "env_get_or".to_string(),
                                DefId(6),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Str("FOO".to_string())),
                                HirExpr::Literal(Literal::Str("bar".to_string())),
                            ],
                            vec![],
                            str_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "json_free_str".to_string(),
                            DefId(7),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident("j".to_string(), j_def, str_ty.clone(), sp)],
                        vec![],
                        void_ty.clone(),
                    )),
                    HirStmt::Let {
                        name: "v".to_string(),
                        def_id: v_def,
                        ty: ptr_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_new".to_string(),
                                DefId(8),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(2))],
                            vec![],
                            ptr_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Assign {
                        def_id: v_def,
                        expr: HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_push_grow".to_string(),
                                DefId(9),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Ident("v".to_string(), v_def, ptr_ty.clone(), sp),
                                HirExpr::Literal(Literal::Int(10)),
                            ],
                            vec![],
                            ptr_ty.clone(),
                        ),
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
        // m still dropped via strmap_free
        assert_eq!(count_calls(&body, "strmap_free"), 1);
        // p and v each dropped once via __izel_auto_free; j was untracked by json_free_str
        assert_eq!(count_calls(&body, "__izel_auto_free"), 2);
    }

    // 3. Nominal <Shape>_drop passed to non-drop observer is still dropped at scope exit;
    //    passed to its own drop hook is untracked and not double-dropped.
    {
        let mut lowerer = MirLowerer::new();
        let guard_def = DefId(91200);
        lowerer.register_drop_hook(guard_def, "Guard_drop".to_string());
        let g1 = DefId(91201);
        let g2 = DefId(91202);
        let forge = HirForge {
            name: "nominal_drop_observer".to_string(),
            name_span: sp,
            def_id: DefId(91210),
            attributes: vec![],
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "g1".to_string(),
                        def_id: g1,
                        ty: Type::Adt(guard_def),
                        init: Some(HirExpr::Literal(Literal::Int(1))),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "observe_guard".to_string(),
                            DefId(10),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "g1".to_string(),
                            g1,
                            Type::Adt(guard_def),
                            sp,
                        )],
                        vec![],
                        void_ty.clone(),
                    )),
                    HirStmt::Let {
                        name: "g2".to_string(),
                        def_id: g2,
                        ty: Type::Adt(guard_def),
                        init: Some(HirExpr::Literal(Literal::Int(2))),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "Guard_drop".to_string(),
                            DefId(11),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "g2".to_string(),
                            g2,
                            Type::Adt(guard_def),
                            sp,
                        )],
                        vec![],
                        void_ty.clone(),
                    )),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        };
        let body = lowerer.lower_forge(&forge);
        // 1 explicit call for g2 + 1 automatic drop at scope exit for g1 = 2 total
        assert_eq!(count_calls(&body, "Guard_drop"), 2);
    }

    // 4. Branch-isolated drop tracking: given cond { free(s) } must not untrack s in outer scope.
    {
        let mut lowerer = MirLowerer::new();
        let s_def = DefId(91301);
        let forge = HirForge {
            name: "branch_isolated_drop".to_string(),
            name_span: sp,
            def_id: DefId(91310),
            attributes: vec![],
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "s".to_string(),
                        def_id: s_def,
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "net_tcp_read".to_string(),
                                DefId(12),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Literal(Literal::Int(1)),
                                HirExpr::Literal(Literal::Int(64)),
                                HirExpr::Literal(Literal::Int(100)),
                            ],
                            vec![],
                            str_ty.clone(),
                        )),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                        then_block: HirBlock {
                            stmts: vec![HirStmt::Expr(HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "free".to_string(),
                                    DefId(13),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Ident("s".to_string(), s_def, str_ty.clone(), sp)],
                                vec![],
                                void_ty.clone(),
                            ))],
                            expr: None,
                            span: sp,
                        },
                        else_expr: None,
                        ty: void_ty.clone(),
                    }),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        };
        let body = lowerer.lower_forge(&forge);
        assert_eq!(count_calls(&body, "free"), 1);
        assert_eq!(count_calls(&body, "__izel_auto_free"), 0);
    }

    // 5. Nested temporary call drops + compound expressions in resolve_drop_fn_for_binding.
    {
        let mut lowerer = MirLowerer::new();
        let make_concat = |a: &str, b: &str| {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "concat".to_string(),
                    DefId(1),
                    Type::Error,
                    sp,
                )),
                vec![
                    HirExpr::Literal(Literal::Str(a.to_string())),
                    HirExpr::Literal(Literal::Str(b.to_string())),
                ],
                vec![],
                str_ty.clone(),
            )
        };
        let forge = HirForge {
            name: "nested_temp_and_compounds".to_string(),
            name_span: sp,
            def_id: DefId(91410),
            attributes: vec![],
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    // json_obj_wrap(json_kv_str("a", "b")) -> drops temp json_kv_str and outer wrapped
                    HirStmt::Let {
                        name: "wrapped".to_string(),
                        def_id: DefId(91401),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "json_obj_wrap".to_string(),
                                DefId(20),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "json_kv_str".to_string(),
                                    DefId(21),
                                    Type::Error,
                                    sp,
                                )),
                                vec![
                                    HirExpr::Literal(Literal::Str("a".to_string())),
                                    HirExpr::Literal(Literal::Str("b".to_string())),
                                ],
                                vec![],
                                str_ty.clone(),
                            )],
                            vec![],
                            str_ty.clone(),
                        )),
                        span: sp,
                    },
                    // vec_push_grow(vec_new(2), 10) -> preserves arg 0 (no premature free)
                    HirStmt::Let {
                        name: "v".to_string(),
                        def_id: DefId(91402),
                        ty: ptr_ty.clone(),
                        init: Some(HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_push_grow".to_string(),
                                DefId(22),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Call(
                                    Box::new(HirExpr::Ident(
                                        "vec_new".to_string(),
                                        DefId(23),
                                        Type::Error,
                                        sp,
                                    )),
                                    vec![HirExpr::Literal(Literal::Int(2))],
                                    vec![],
                                    ptr_ty.clone(),
                                ),
                                HirExpr::Literal(Literal::Int(10)),
                            ],
                            vec![],
                            ptr_ty.clone(),
                        )),
                        span: sp,
                    },
                    // Block
                    HirStmt::Let {
                        name: "b".to_string(),
                        def_id: DefId(91403),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Block {
                            block: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(make_concat("b1", "b2"))),
                                span: sp,
                            },
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    // Zone
                    HirStmt::Let {
                        name: "z".to_string(),
                        def_id: DefId(91404),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Zone {
                            name: "z".to_string(),
                            body: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(make_concat("z1", "z2"))),
                                span: sp,
                            },
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    // Given (then + else)
                    HirStmt::Let {
                        name: "g".to_string(),
                        def_id: DefId(91405),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Given {
                            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                            then_block: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(make_concat("t1", "t2"))),
                                span: sp,
                            },
                            else_expr: Some(Box::new(make_concat("e1", "e2"))),
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    // Branch
                    HirStmt::Let {
                        name: "br".to_string(),
                        def_id: DefId(91406),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Branch {
                            target: Box::new(HirExpr::Literal(Literal::Int(0))),
                            arms: vec![HirArm {
                                pattern: Pattern::Wildcard,
                                bindings: vec![],
                                guard: None,
                                body: make_concat("r1", "r2"),
                            }],
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    // free(vec_new(2)) -> consumed arg 0 temp is NOT double-dropped
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "free".to_string(),
                            DefId(24),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_new".to_string(),
                                DefId(25),
                                Type::Error,
                                sp,
                            )),
                            vec![HirExpr::Literal(Literal::Int(2))],
                            vec![],
                            ptr_ty.clone(),
                        )],
                        vec![],
                        void_ty.clone(),
                    )),
                    // unused i32 ensures no panic on non-allocating expr
                    HirStmt::Let {
                        name: "n".to_string(),
                        def_id: DefId(91407),
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Literal(Literal::Int(0))),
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
        // wrapped temp + wrapped + v + b + z + g + br = 7 auto-frees
        assert_eq!(count_calls(&body, "__izel_auto_free"), 7);
    }

    // 7. Compound binding fallthrough branches + nested Call arg returning Void / non-Ident callee.
    {
        let mut lowerer = MirLowerer::new();
        let make_c = || {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "concat".to_string(),
                    DefId(20),
                    Type::Error,
                    sp,
                )),
                vec![
                    HirExpr::Literal(Literal::Str("a".to_string())),
                    HirExpr::Literal(Literal::Str("b".to_string())),
                ],
                vec![],
                str_ty.clone(),
            )
        };
        let f_cov = HirForge {
            name: "track_a_cov_fallthrough".to_string(),
            def_id: DefId(91500),
            params: vec![],
            ret_type: i32_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "blk_none".to_string(),
                        def_id: DefId(91501),
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Block {
                            block: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(HirExpr::Literal(Literal::Int(1)))),
                                span: sp,
                            },
                            ty: i32_ty.clone(),
                        }),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "given_else_alloc".to_string(),
                        def_id: DefId(91502),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Given {
                            cond: Box::new(HirExpr::Literal(Literal::Bool(false))),
                            then_block: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(HirExpr::Literal(Literal::Str(
                                    "a".to_string(),
                                )))),
                                span: sp,
                            },
                            else_expr: Some(Box::new(make_c())),
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "given_none".to_string(),
                        def_id: DefId(91504),
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Given {
                            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                            then_block: HirBlock {
                                stmts: vec![],
                                expr: Some(Box::new(HirExpr::Literal(Literal::Int(1)))),
                                span: sp,
                            },
                            else_expr: Some(Box::new(HirExpr::Literal(Literal::Int(2)))),
                            ty: i32_ty.clone(),
                        }),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "branch_second".to_string(),
                        def_id: DefId(91505),
                        ty: str_ty.clone(),
                        init: Some(HirExpr::Branch {
                            target: Box::new(HirExpr::Literal(Literal::Int(1))),
                            arms: vec![
                                HirArm {
                                    pattern: Pattern::Literal(Literal::Int(0)),
                                    bindings: vec![],
                                    guard: None,
                                    body: HirExpr::Literal(Literal::Str("x".to_string())),
                                },
                                HirArm {
                                    pattern: Pattern::Wildcard,
                                    bindings: vec![],
                                    guard: None,
                                    body: make_c(),
                                },
                            ],
                            ty: str_ty.clone(),
                        }),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "sink".to_string(),
                            DefId(91507),
                            void_ty.clone(),
                            sp,
                        )),
                        vec![
                            HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "json_kv_str".to_string(),
                                    DefId(91508),
                                    void_ty.clone(),
                                    sp,
                                )),
                                vec![],
                                vec![],
                                void_ty.clone(),
                            ),
                            HirExpr::Call(
                                Box::new(HirExpr::Literal(Literal::Int(0))),
                                vec![],
                                vec![],
                                i32_ty.clone(),
                            ),
                        ],
                        vec![],
                        void_ty.clone(),
                    )),
                ],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let b_cov = lowerer.lower_forge(&f_cov);
        let mut l2 = MirLowerer::new();
        let f_cov2 = HirForge {
            name: "track_a_cov_none_branches".to_string(),
            def_id: DefId(91520),
            params: vec![],
            ret_type: i32_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "g_empty".to_string(),
                        def_id: DefId(91521),
                        ty: void_ty.clone(),
                        init: Some(HirExpr::Given {
                            cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                            then_block: HirBlock {
                                stmts: vec![],
                                expr: None,
                                span: sp,
                            },
                            else_expr: None,
                            ty: void_ty.clone(),
                        }),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "br_none".to_string(),
                        def_id: DefId(91522),
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Branch {
                            target: Box::new(HirExpr::Literal(Literal::Int(0))),
                            arms: vec![HirArm {
                                pattern: Pattern::Wildcard,
                                bindings: vec![],
                                guard: None,
                                body: HirExpr::Literal(Literal::Int(42)),
                            }],
                            ty: i32_ty.clone(),
                        }),
                        span: sp,
                    },
                ],
                expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let _ = l2.lower_forge(&f_cov2);
        assert_eq!(count_calls(&b_cov, "__izel_auto_free"), 0);
    }

    // 6. Close remaining 5 branches (L525 F, L537 F, L1084 F, L1151 F, L1176 idx!=0)
    {
        let mut lowerer = MirLowerer::new();
        let res_adt = DefId(91601);
        let other_adt = DefId(91602);
        lowerer.register_drop_hook(res_adt, "Res_drop".to_string());
        let a_def = DefId(91610);
        let b_def = DefId(91611);
        let o_def = DefId(91612);
        let f_edge = HirForge {
            name: "track_a_five_edges".to_string(),
            def_id: DefId(91620),
            params: vec![],
            ret_type: void_ty.clone(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "a".to_string(),
                        def_id: a_def,
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Literal(Literal::Int(1))),
                        span: sp,
                    },
                    HirStmt::Let {
                        name: "b".to_string(),
                        def_id: b_def,
                        ty: i32_ty.clone(),
                        init: Some(HirExpr::Literal(Literal::Int(2))),
                        span: sp,
                    },
                    // L525 F: assign Ident with src_def_id != def_id
                    HirStmt::Assign {
                        def_id: a_def,
                        expr: HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                        span: sp,
                    },
                    // L537 F: assign vec_push_grow(b, 1) where arg0 != a_def
                    HirStmt::Assign {
                        def_id: a_def,
                        expr: HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "vec_push_grow".to_string(),
                                DefId(91690),
                                Type::Error,
                                sp,
                            )),
                            vec![
                                HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                                HirExpr::Literal(Literal::Int(1)),
                            ],
                            vec![],
                            i32_ty.clone(),
                        ),
                        span: sp,
                    },
                    // L1084 F: call with non-allocating Call argument
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "sink".to_string(),
                            DefId(91691),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Call(
                            Box::new(HirExpr::Ident(
                                "plain_fn".to_string(),
                                DefId(91692),
                                Type::Error,
                                sp,
                            )),
                            vec![],
                            vec![],
                            i32_ty.clone(),
                        )],
                        vec![],
                        void_ty.clone(),
                    )),
                    // L1151 F: call registered drop hook Res_drop with mismatched Adt(other_adt)
                    HirStmt::Let {
                        name: "o".to_string(),
                        def_id: o_def,
                        ty: Type::Adt(other_adt),
                        init: Some(HirExpr::Literal(Literal::Int(0))),
                        span: sp,
                    },
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "Res_drop".to_string(),
                            DefId(91693),
                            Type::Error,
                            sp,
                        )),
                        vec![HirExpr::Ident(
                            "o".to_string(),
                            o_def,
                            Type::Adt(other_adt),
                            sp,
                        )],
                        vec![],
                        void_ty.clone(),
                    )),
                    // L1176 idx != 0: vec_push_grow(b, vec_new()) with temp alloc at idx 1
                    HirStmt::Expr(HirExpr::Call(
                        Box::new(HirExpr::Ident(
                            "vec_push_grow".to_string(),
                            DefId(91690),
                            Type::Error,
                            sp,
                        )),
                        vec![
                            HirExpr::Ident("b".to_string(), b_def, i32_ty.clone(), sp),
                            HirExpr::Call(
                                Box::new(HirExpr::Ident(
                                    "vec_new".to_string(),
                                    DefId(91694),
                                    Type::Error,
                                    sp,
                                )),
                                vec![HirExpr::Literal(Literal::Int(2))],
                                vec![],
                                ptr_ty.clone(),
                            ),
                        ],
                        vec![],
                        ptr_ty.clone(),
                    )),
                ],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            attributes: vec![],
            name_span: sp,
            span: sp,
        };
        let b_edge = lowerer.lower_forge(&f_edge);
        assert!(count_calls(&b_edge, "__izel_auto_free") >= 1);
    }
}

#[test]
fn test_v100_raii_scope_drops_and_peek_drop_fn_coverage() {
    use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::{BinaryOp, Literal, Pattern};
    use izel_resolve::DefId;
    use izel_span::Span;

    let sp = Span::dummy();
    let ptr_ty = Type::Prim(PrimType::I64);
    let i32_ty = Type::Prim(PrimType::I32);
    let bool_ty = Type::Prim(PrimType::Bool);
    let str_concat_call = || {
        HirExpr::Call(
            Box::new(HirExpr::Ident(
                "str_concat".to_string(),
                DefId(92001),
                Type::Error,
                sp,
            )),
            vec![],
            vec![],
            ptr_ty.clone(),
        )
    };
    let non_alloc_call = HirExpr::Call(
        Box::new(HirExpr::Ident(
            "plain_fn".to_string(),
            DefId(92002),
            Type::Error,
            sp,
        )),
        vec![],
        vec![],
        i32_ty.clone(),
    );
    let indirect_call = HirExpr::Call(
        Box::new(HirExpr::Literal(Literal::Int(0))),
        vec![],
        vec![],
        i32_ty.clone(),
    );
    let block_returning_alloc = HirExpr::Block {
        block: HirBlock {
            stmts: vec![],
            expr: Some(Box::new(str_concat_call())),
            span: sp,
        },
        ty: ptr_ty.clone(),
    };
    let rhs_block_with_local_and_ret = HirExpr::Block {
        block: HirBlock {
            stmts: vec![
                HirStmt::Let {
                    name: "tmp_s".to_string(),
                    def_id: DefId(92010),
                    ty: ptr_ty.clone(),
                    init: Some(str_concat_call()),
                    span: sp,
                },
                HirStmt::Expr(HirExpr::Return(Some(Box::new(HirExpr::Literal(
                    Literal::Int(1),
                ))))),
            ],
            expr: None,
            span: sp,
        },
        ty: bool_ty.clone(),
    };
    let rhs_block_with_local = HirExpr::Block {
        block: HirBlock {
            stmts: vec![HirStmt::Let {
                name: "tmp_s2".to_string(),
                def_id: DefId(92011),
                ty: ptr_ty.clone(),
                init: Some(str_concat_call()),
                span: sp,
            }],
            expr: Some(Box::new(HirExpr::Literal(Literal::Bool(true)))),
            span: sp,
        },
        ty: bool_ty.clone(),
    };
    let branch_with_local_drop = HirExpr::Branch {
        target: Box::new(HirExpr::Literal(Literal::Int(1))),
        arms: vec![
            HirArm {
                pattern: Pattern::Literal(Literal::Int(0)),
                bindings: vec![],
                guard: None,
                body: HirExpr::Block {
                    block: HirBlock {
                        stmts: vec![HirStmt::Let {
                            name: "arm_s".to_string(),
                            def_id: DefId(92012),
                            ty: ptr_ty.clone(),
                            init: Some(str_concat_call()),
                            span: sp,
                        }],
                        expr: Some(Box::new(HirExpr::Ident(
                            "arm_s".to_string(),
                            DefId(92012),
                            ptr_ty.clone(),
                            sp,
                        ))),
                        span: sp,
                    },
                    ty: ptr_ty.clone(),
                },
            },
            HirArm {
                pattern: Pattern::Wildcard,
                bindings: vec![],
                guard: None,
                body: HirExpr::Block {
                    block: HirBlock {
                        stmts: vec![HirStmt::Let {
                            name: "arm_s2".to_string(),
                            def_id: DefId(92013),
                            ty: ptr_ty.clone(),
                            init: Some(str_concat_call()),
                            span: sp,
                        }],
                        expr: Some(Box::new(HirExpr::Literal(Literal::Int(7)))),
                        span: sp,
                    },
                    ty: ptr_ty.clone(),
                },
            },
        ],
        ty: ptr_ty.clone(),
    };
    let f = HirForge {
        name: "raii_cov".to_string(),
        def_id: DefId(92000),
        params: vec![],
        ret_type: i32_ty.clone(),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Expr(HirExpr::Given {
                    cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
                    then_block: HirBlock {
                        stmts: vec![],
                        expr: Some(Box::new(str_concat_call())),
                        span: sp,
                    },
                    else_expr: Some(Box::new(HirExpr::Literal(Literal::Int(0)))),
                    ty: ptr_ty.clone(),
                }),
                HirStmt::Expr(non_alloc_call),
                HirStmt::Expr(indirect_call),
                HirStmt::Expr(block_returning_alloc),
                HirStmt::Expr(HirExpr::Binary(
                    BinaryOp::And,
                    Box::new(HirExpr::Literal(Literal::Bool(true))),
                    Box::new(rhs_block_with_local),
                    bool_ty.clone(),
                )),
                HirStmt::Expr(branch_with_local_drop),
                HirStmt::Expr(HirExpr::Block {
                    block: HirBlock {
                        stmts: vec![HirStmt::Expr(HirExpr::Return(Some(Box::new(
                            HirExpr::Literal(Literal::Int(0)),
                        ))))],
                        expr: Some(Box::new(str_concat_call())),
                        span: sp,
                    },
                    ty: ptr_ty.clone(),
                }),
                HirStmt::Expr(HirExpr::Binary(
                    BinaryOp::Or,
                    Box::new(HirExpr::Literal(Literal::Bool(false))),
                    Box::new(rhs_block_with_local_and_ret),
                    bool_ty.clone(),
                )),
            ],
            expr: None,
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        attributes: vec![],
        name_span: sp,
        span: sp,
    };
    let mut lowerer = MirLowerer::new();
    let body = lowerer.lower_forge(&f);
    let mut free_calls = 0usize;
    for blk in body.blocks.node_weights() {
        for inst in &blk.instructions {
            if let izel_mir::Instruction::Call(_, name, _) = inst {
                if name == "__izel_auto_free" {
                    free_calls += 1;
                }
            }
        }
    }
    assert!(
        free_calls >= 3,
        "expected >=3 auto-free calls, got {free_calls}"
    );
}

#[test]
fn test_v100_fix_wave3_zone_exit_and_raii_soundness() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::Literal;
    use izel_resolve::DefId;
    use izel_span::Span;
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::dummy();
    let str_ty = Type::Prim(PrimType::Str);
    let int_ty = Type::Prim(PrimType::I32);
    let void_ty = Type::Prim(PrimType::Void);

    let mk_concat = |a: &str, b: &str| {
        HirExpr::Call(
            Box::new(HirExpr::Ident(
                "concat".into(),
                DefId(10),
                void_ty.clone(),
                sp,
            )),
            vec![
                HirExpr::Literal(Literal::Str(a.into())),
                HirExpr::Literal(Literal::Str(b.into())),
            ],
            vec![],
            str_ty.clone(),
        )
    };
    let mk_free = |name: &str, did: usize| {
        HirExpr::Call(
            Box::new(HirExpr::Ident(
                "free".into(),
                DefId(11),
                void_ty.clone(),
                sp,
            )),
            vec![HirExpr::Ident(name.into(), DefId(did), str_ty.clone(), sp)],
            vec![],
            void_ty.clone(),
        )
    };

    // 1. Discarded block yielding tracked local must drop it and NOT poison next static block
    let blk_yield_tracked = HirExpr::Block {
        block: HirBlock {
            stmts: vec![HirStmt::Let {
                name: "tmp_s".into(),
                def_id: DefId(501),
                ty: str_ty.clone(),
                init: Some(mk_concat("a", "b")),
                span: sp,
            }],
            expr: Some(Box::new(HirExpr::Ident(
                "tmp_s".into(),
                DefId(501),
                str_ty.clone(),
                sp,
            ))),
            span: sp,
        },
        ty: str_ty.clone(),
    };
    let blk_static = HirExpr::Block {
        block: HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Literal(Literal::Str("static".into())))),
            span: sp,
        },
        ty: str_ty.clone(),
    };
    // 2. Given with block arms yielding tracked locals must track drop on result
    let given_block_arms = HirExpr::Given {
        cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
        then_block: HirBlock {
            stmts: vec![HirStmt::Let {
                name: "t1".into(),
                def_id: DefId(502),
                ty: str_ty.clone(),
                init: Some(mk_concat("x", "y")),
                span: sp,
            }],
            expr: Some(Box::new(HirExpr::Ident(
                "t1".into(),
                DefId(502),
                str_ty.clone(),
                sp,
            ))),
            span: sp,
        },
        else_expr: Some(Box::new(HirExpr::Block {
            block: HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "t2".into(),
                    def_id: DefId(503),
                    ty: str_ty.clone(),
                    init: Some(mk_concat("p", "q")),
                    span: sp,
                }],
                expr: Some(Box::new(HirExpr::Ident(
                    "t2".into(),
                    DefId(503),
                    str_ty.clone(),
                    sp,
                ))),
                span: sp,
            },
            ty: str_ty.clone(),
        })),
        ty: str_ty.clone(),
    };
    // 3. Conditional free inside given must NOT double-free outer binding at scope exit
    let cond_free = HirExpr::Given {
        cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
        then_block: HirBlock {
            stmts: vec![HirStmt::Expr(mk_free("outer_s", 504))],
            expr: None,
            span: sp,
        },
        else_expr: None,
        ty: void_ty.clone(),
    };
    // 4. Call with block arg yielding tracked local must drop temp after call
    let call_with_blk_arg = HirExpr::Call(
        Box::new(HirExpr::Ident(
            "println".into(),
            DefId(12),
            void_ty.clone(),
            sp,
        )),
        vec![HirExpr::Block {
            block: HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "arg_s".into(),
                    def_id: DefId(505),
                    ty: str_ty.clone(),
                    init: Some(mk_concat("m", "n")),
                    span: sp,
                }],
                expr: Some(Box::new(HirExpr::Ident(
                    "arg_s".into(),
                    DefId(505),
                    str_ty.clone(),
                    sp,
                ))),
                span: sp,
            },
            ty: str_ty.clone(),
        }],
        vec![],
        void_ty.clone(),
    );
    // 5. Zone with early return must emit ZoneExit once (not dead ZoneExit after terminator)
    let zone_early_ret = HirExpr::Zone {
        name: "scratch".into(),
        body: HirBlock {
            stmts: vec![HirStmt::Expr(HirExpr::Return(Some(Box::new(
                HirExpr::Literal(Literal::Int(0)),
            ))))],
            expr: None,
            span: sp,
        },
        ty: int_ty.clone(),
    };

    let f = HirForge {
        name: "fw3_raii_zone".into(),
        def_id: DefId(999),
        params: vec![],
        ret_type: int_ty.clone(),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Expr(blk_yield_tracked),
                HirStmt::Let {
                    name: "st".into(),
                    def_id: DefId(506),
                    ty: str_ty.clone(),
                    init: Some(blk_static),
                    span: sp,
                },
                HirStmt::Let {
                    name: "g_res".into(),
                    def_id: DefId(507),
                    ty: str_ty.clone(),
                    init: Some(given_block_arms),
                    span: sp,
                },
                HirStmt::Let {
                    name: "outer_s".into(),
                    def_id: DefId(504),
                    ty: str_ty.clone(),
                    init: Some(mk_concat("o", "1")),
                    span: sp,
                },
                HirStmt::Expr(cond_free),
                HirStmt::Expr(call_with_blk_arg),
                HirStmt::Expr(zone_early_ret),
            ],
            expr: None,
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        attributes: vec![],
        name_span: sp,
        span: sp,
    };

    let mut lowerer = MirLowerer::new();
    let body = lowerer.lower_forge(&f);

    let mut auto_frees = 0usize;
    let mut zone_exits = 0usize;
    for blk in body.blocks.node_weights() {
        for inst in &blk.instructions {
            match inst {
                izel_mir::Instruction::Call(_, name, _) if name == "__izel_auto_free" => {
                    auto_frees += 1;
                }
                izel_mir::Instruction::ZoneExit(z) if z == "scratch" => {
                    zone_exits += 1;
                }
                _ => {}
            }
        }
    }
    // blk_yield_tracked (1) + call_with_blk_arg (1) + g_res at early return (1) = 3;
    // st (static) and outer_s (conditionally freed) must NOT be auto-freed!
    assert_eq!(
        auto_frees, 3,
        "expected exactly 3 auto-frees, got {auto_frees}"
    );
    assert_eq!(
        zone_exits, 1,
        "expected exactly 1 ZoneExit on early return, got {zone_exits}"
    );
}

#[test]
fn test_v100_fix_wave3_given_mismatch_and_expr_drop() {
    use izel_hir::*;
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::Literal;
    use izel_resolve::DefId;
    use izel_span::Span;
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::dummy();
    let str_ty = Type::Prim(PrimType::Str);

    let mk_call = |name: &str, args: Vec<HirExpr>| {
        HirExpr::Call(
            Box::new(HirExpr::Ident(name.into(), DefId(0), Type::Error, sp)),
            args,
            vec![],
            str_ty.clone(),
        )
    };
    let mk_concat = |a: &str, b: &str| {
        mk_call(
            "concat",
            vec![
                HirExpr::Literal(Literal::Str(a.into())),
                HirExpr::Literal(Literal::Str(b.into())),
            ],
        )
    };
    let mk_zone_new = || mk_call("zone_new", vec![HirExpr::Literal(Literal::Int(64))]);

    // Case 1: Given with mismatched drop fns (__izel_auto_free vs zone_free)
    let given_mismatch = HirExpr::Given {
        cond: Box::new(HirExpr::Literal(Literal::Bool(true))),
        then_block: HirBlock {
            stmts: vec![],
            expr: Some(Box::new(mk_concat("a", "b"))),
            span: sp,
        },
        else_expr: Some(Box::new(mk_zone_new())),
        ty: str_ty.clone(),
    };

    // Case 2: Discarded expression statement Given with matching drop fns
    let given_same_stmt = HirExpr::Given {
        cond: Box::new(HirExpr::Literal(Literal::Bool(false))),
        then_block: HirBlock {
            stmts: vec![],
            expr: Some(Box::new(mk_concat("x", "y"))),
            span: sp,
        },
        else_expr: Some(Box::new(mk_concat("z", "w"))),
        ty: str_ty.clone(),
    };

    let f = HirForge {
        name: "given_cov_fw3".into(),
        def_id: DefId(910),
        params: vec![],
        ret_type: Type::Prim(PrimType::Void),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Let {
                    name: "mismatched".into(),
                    def_id: DefId(911),
                    ty: str_ty,
                    init: Some(given_mismatch),
                    span: sp,
                },
                HirStmt::Expr(given_same_stmt),
            ],
            expr: None,
            span: sp,
        }),
        requires: vec![],
        ensures: vec![],
        attributes: vec![],
        name_span: sp,
        span: sp,
    };

    let mut lowerer = MirLowerer::new();
    let body = lowerer.lower_forge(&f);
    let auto_frees: usize = body
        .blocks
        .node_weights()
        .flat_map(|b| b.instructions.iter())
        .filter(|i| matches!(i, izel_mir::Instruction::Call(_, n, _) if n == "__izel_auto_free"))
        .count();
    assert_eq!(auto_frees, 1, "expected 1 auto-free, got {auto_frees}");
}
