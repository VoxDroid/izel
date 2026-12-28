use izel_mir::optim::{
    ConstFold, Dce, Escape, Gvn, Inline, Licm, PipelineFusion, SelfRecInline, Sroa, Tco,
};
use izel_mir::{
    BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
    Rvalue, Terminator,
};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn wave7_rlib_mir_and_optim_coverage() {
    let i64_ty = Type::Prim(PrimType::I64);
    let mk_local = |name: &str| LocalData {
        ty: i64_ty.clone(),
        name: name.into(),
    };

    let mut body = MirBody::new();
    body.arg_count = 1;
    for n in ["n", "a", "b", "c", "r"] {
        body.locals.push(mk_local(n));
    }
    let e = body.entry;
    let loop_b = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Call(Some(Local(4)), "rec".into(), vec![Operand::Copy(Local(0))]),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(4))))),
    });
    body.blocks[e].terminator = Some(Terminator::Goto(loop_b));
    body.blocks.add_edge(e, loop_b, ControlFlow::Unconditional);

    ConstFold::run(&mut body);
    Dce::run(&mut body);
    Licm::run(&mut body);
    Gvn::run(&mut body);
    Sroa::run(&mut body);
    Escape::run(&mut body);
    PipelineFusion::run(&mut body);
    let _ = Inline::run_changed(&mut body);
    let _ = Tco::run_for_name(&mut body, "rec");
    let _ = SelfRecInline::run_for_name(&mut body, "rec");
    let mut bodies = vec![("rec".to_string(), body)];
    let _ = Inline::run_module(&mut bodies);
}

#[test]
fn wave8_rlib_mir_optim_closure() {
    let mk_local = |name: &str| LocalData {
        name: name.into(),
        ty: Type::Prim(PrimType::I64),
    };

    // 1. ConstFold: UnaryOp::Neg(Int), UnaryOp::Not(Bool), Phi self-ref & phi_defs_in_block (L216-223, L425-426)
    {
        let mut b = MirBody::new();
        b.arg_count = 1;
        for n in ["a", "neg", "notb", "p1", "p2", "p3", "mutv"] {
            b.locals.push(mk_local(n));
        }
        let e = b.entry;
        let b1 = b.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(
                    Local(1),
                    Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Constant(Constant::Int(5))),
                ),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Unary(izel_mir::UnOp::Not, Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                // p1 defined as phi in this block
                Instruction::Phi(Local(3), vec![(e, Local(0)), (e, Local(0))]),
                // p2 references p1 (in phi_defs_in_block -> L425 F)
                Instruction::Phi(Local(4), vec![(e, Local(3)), (e, Local(3))]),
                // p3 has self-ref + non-dominating/mutated Local(6) -> L426 F
                Instruction::Phi(Local(5), vec![(e, Local(6)), (e, Local(5))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(5))))),
        });
        b.blocks[e].terminator = Some(Terminator::Goto(b1));
        b.blocks.add_edge(e, b1, ControlFlow::Unconditional);
        ConstFold::run(&mut b);

        // Also dead successor with non-Phi instruction (L547 F)
        let mut bd = MirBody::new();
        for n in ["c", "x", "y"] {
            bd.locals.push(mk_local(n));
        }
        let de = bd.entry;
        let dead = bd.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(9)))),
                Instruction::Phi(Local(2), vec![(de, Local(1))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        let live = bd.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        });
        bd.blocks[de].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(1)),
            vec![(1, live)],
            dead,
        ));
        bd.blocks.add_edge(de, live, ControlFlow::Conditional(true));
        bd.blocks
            .add_edge(de, dead, ControlFlow::Conditional(false));
        ConstFold::run(&mut bd);
        Dce::run(&mut bd);
    }

    // 2. PipelineFusion: Assign, Phi, Assert, StorageLive + all negative & positive guards (L587-654)
    {
        let mut b = MirBody::new();
        b.arg_count = 1;
        for n in ["xs", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8"] {
            b.locals.push(mk_local(n));
        }
        let e = b.entry;
        b.blocks[e].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Phi(Local(2), vec![(e, Local(1))]),
            Instruction::Assert(Operand::Copy(Local(2)), "ok".into()),
            Instruction::StorageLive(Local(2)),
            // (a) first_fn not combinator (L628 F)
            Instruction::Call(
                Some(Local(3)),
                "other".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(4)),
                "collect".into(),
                vec![Operand::Copy(Local(3))],
            ),
            // (b) first_fn combinator, second_fn not sink/combinator (L629 F)
            Instruction::Call(Some(Local(5)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(6)),
                "not_sink".into(),
                vec![Operand::Copy(Local(5))],
            ),
            // (c) tmp used twice (L630 F)
            Instruction::Call(Some(Local(7)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(8)),
                "collect".into(),
                vec![Operand::Copy(Local(7))],
            ),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(7)))),
            // (d) tmp used in second_args[1] too (L631 F + L632 T/F)
            Instruction::Call(
                Some(Local(3)),
                "filter".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(4)),
                "map".into(),
                vec![
                    Operand::Copy(Local(3)),
                    Operand::Constant(Constant::Int(1)),
                    Operand::Copy(Local(3)),
                ],
            ),
            // (e) second_args[0] != tmp (L636 F)
            Instruction::Call(Some(Local(5)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(6)),
                "collect".into(),
                vec![Operand::Copy(Local(0))],
            ),
            // (f) happy path fusion (L650 T)
            Instruction::Call(Some(Local(8)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(4)),
                "collect".into(),
                vec![Operand::Copy(Local(8))],
            ),
        ];
        b.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        PipelineFusion::run(&mut b);
    }

    // 3. LICM: preheader not Goto(header), mut_ref_taken, rvalue_may_trap (div by 0 & -1) (L459, L731, L742-743, L769, L774)
    {
        let mut b = MirBody::new();
        b.arg_count = 1;
        for n in ["x", "r", "m", "d0", "dm1", "inv"] {
            b.locals.push(mk_local(n));
        }
        let pre = b.entry;
        let hdr = b.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Ref(Local(2), true)),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
                Instruction::Assign(
                    Local(4),
                    Rvalue::Binary(
                        BinOp::Rem,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(-1)),
                    ),
                ),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
            ],
            terminator: None,
        });
        let exit = b.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(5))))),
        });
        b.blocks[pre].terminator = Some(Terminator::Goto(hdr));
        b.blocks[hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, exit)],
            hdr,
        ));
        b.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
        b.blocks.add_edge(hdr, hdr, ControlFlow::Conditional(false));
        b.blocks.add_edge(hdr, exit, ControlFlow::Conditional(true));
        Licm::run(&mut b);

        // Preheader with SwitchInt instead of Goto(hdr) (L731 F)
        b.blocks[pre].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr)],
            exit,
        ));
        Licm::run(&mut b);
    }

    // 4. GVN (prev == dst_local L885 F), SROA (sb != db L1009 F, terminator None L1065 F), Escape (active StorageLive L1139 F)
    {
        let mut b = MirBody::new();
        b.arg_count = 1;
        for n in ["x", "a", "b"] {
            b.locals.push(mk_local(n));
        }
        let e = b.entry;
        let b2 = b.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Copy(Local(1))),
            )],
            terminator: None,
        });
        b.blocks[e].instructions = vec![
            Instruction::StorageLive(Local(1)),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::StorageDead(Local(1)),
        ];
        b.blocks[e].terminator = Some(Terminator::Goto(b2));
        b.blocks.add_edge(e, b2, ControlFlow::Unconditional);
        Gvn::run(&mut b);
        Sroa::run(&mut b);
        Escape::run(&mut b);
    }

    // 5. Inline (L1226 F >6 instrs, L1249 F self-call, L1327 F void call), TCO (L1386-1387 ZoneEnter), SelfRecInline (L1484/1498/1518/1533)
    {
        let mut big = MirBody::new();
        big.locals.push(mk_local("r"));
        for _ in 0..8 {
            big.blocks[big.entry].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            ));
        }
        big.blocks[big.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let mut small_void = MirBody::new();
        small_void.blocks[small_void.entry].terminator = Some(Terminator::Return(None));

        let mut caller = MirBody::new();
        caller.locals.push(mk_local("r"));
        caller.blocks[caller.entry].instructions = vec![
            Instruction::Call(None, "caller".into(), vec![]),
            Instruction::Call(None, "small_void".into(), vec![]),
            Instruction::Call(Some(Local(0)), "big".into(), vec![]),
        ];
        caller.blocks[caller.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let mut bodies = vec![
            ("big".to_string(), big),
            ("small_void".to_string(), small_void),
            ("caller".to_string(), caller),
        ];
        let _ = Inline::run_module(&mut bodies);

        // TCO with ZoneEnter (L1386-1387)
        let mut bz = MirBody::new();
        bz.arg_count = 1;
        bz.locals.push(mk_local("n"));
        bz.blocks[bz.entry].instructions = vec![Instruction::ZoneEnter("z".into())];
        bz.blocks[bz.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(!Tco::run_for_name(&mut bz, "zfn"));

        // SelfRecInline: arg_count == 0 (L1484 T), 0 self calls (L1518 T), 4 self calls (L1518 T)
        let mut s0 = MirBody::new();
        assert!(!SelfRecInline::run_for_name(&mut s0, "f"));

        let mut s_none = MirBody::new();
        s_none.arg_count = 1;
        s_none.locals.push(mk_local("a"));
        s_none.blocks[s_none.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(!SelfRecInline::run_for_name(&mut s_none, "f"));

        let mut s4 = MirBody::new();
        s4.arg_count = 1;
        s4.locals.push(mk_local("a"));
        s4.locals.push(mk_local("r"));
        for _ in 0..4 {
            s4.blocks[s4.entry].instructions.push(Instruction::Call(
                Some(Local(1)),
                "f".into(),
                vec![Operand::Copy(Local(0))],
            ));
        }
        s4.blocks[s4.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!SelfRecInline::run_for_name(&mut s4, "f"));
    }
}

#[test]
fn v039_rlib_expr_span_lo_all_variants() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::{BinaryOp, Literal, UnaryOp};
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::new(BytePos(42), BytePos(43), SourceId(0));
    let id = || HirExpr::Ident("x".into(), DefId(1), Type::Prim(PrimType::I64), sp);
    let lit = || HirExpr::Literal(Literal::Int(1));
    let empty_blk = || HirBlock {
        stmts: vec![],
        expr: None,
        span: sp,
    };

    let stmts = vec![
        HirStmt::Expr(id()),
        HirStmt::Expr(HirExpr::Call(
            Box::new(id()),
            vec![],
            vec![],
            Type::Prim(PrimType::I64),
        )),
        HirStmt::Expr(HirExpr::Binary(
            BinaryOp::Add,
            Box::new(id()),
            Box::new(lit()),
            Type::Prim(PrimType::I64),
        )),
        HirStmt::Expr(HirExpr::Binary(
            BinaryOp::Add,
            Box::new(lit()),
            Box::new(id()),
            Type::Prim(PrimType::I64),
        )),
        HirStmt::Expr(HirExpr::Unary(
            UnaryOp::Neg,
            Box::new(id()),
            Type::Prim(PrimType::I64),
        )),
        HirStmt::Expr(HirExpr::Raw(Box::new(id()), Type::Prim(PrimType::I64))),
        HirStmt::Expr(HirExpr::Tide(Box::new(id()), Type::Prim(PrimType::I64))),
        HirStmt::Expr(HirExpr::Cast(Box::new(id()), Type::Prim(PrimType::F64))),
        HirStmt::Expr(HirExpr::Cascade {
            expr: Box::new(id()),
            context: None,
            ty: Type::Prim(PrimType::I64),
        }),
        HirStmt::Expr(HirExpr::Given {
            cond: Box::new(id()),
            then_block: empty_blk(),
            else_expr: None,
            ty: Type::Prim(PrimType::Void),
        }),
        HirStmt::Expr(HirExpr::While {
            cond: Box::new(id()),
            body: empty_blk(),
        }),
        HirStmt::Expr(HirExpr::Branch {
            target: Box::new(id()),
            arms: vec![],
            ty: Type::Prim(PrimType::Void),
        }),
        HirStmt::Expr(HirExpr::Each {
            var: "i".into(),
            iter: Box::new(id()),
            body: empty_blk(),
        }),
        HirStmt::Expr(lit()),
        HirStmt::Expr(HirExpr::Return(Some(Box::new(id())))),
    ];
    let forge = HirForge {
        name: "span_test".into(),
        name_span: sp,
        def_id: DefId(99),
        params: vec![izel_hir::HirParam {
            name: "x".into(),
            def_id: DefId(1),
            ty: Type::Prim(PrimType::I64),
            default_value: None,
            is_variadic: false,
            span: sp,
        }],
        ret_type: Type::Prim(PrimType::I64),
        body: Some(HirBlock {
            stmts,
            expr: None,
            span: sp,
        }),
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        span: sp,
    };
    let mut lowerer = MirLowerer::new();
    let mir = lowerer.lower_forge(&forge);
    assert!(!mir.instr_spans.is_empty());
}

#[test]
fn v0500_rlib_licm_outer_uses_phi_assert_and_other() {
    use izel_mir::optim::Licm;
    use izel_mir::{
        BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, MirBody, Operand, Rvalue,
        Terminator,
    };

    let mut body = MirBody::new();
    body.arg_count = 1;
    let pre = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(2), Rvalue::Ref(Local(3), true)),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
        ],
        terminator: None,
    });
    let cond_blk = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(7)),
            ),
        )],
        terminator: None,
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Phi(Local(9), vec![(header, Local(1))]),
            Instruction::Assert(Operand::Copy(Local(9)), "check".to_string()),
            Instruction::StorageLive(Local(9)),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks[header].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, cond_blk)],
        exit,
    ));
    body.blocks[cond_blk].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);
    body.blocks
        .add_edge(header, cond_blk, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(header, exit, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(cond_blk, header, ControlFlow::Unconditional);
    Licm::run(&mut body);
    assert!(body.blocks[pre].instructions.is_empty());
}

#[test]
fn test_v0840_rlib_phi_same_exact_const_bytes() {
    use izel_mir::optim::ConstFold;
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals.push(LocalData {
        name: "cond".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    for name in ["c1", "c2", "out"] {
        body.locals.push(LocalData {
            name: name.into(),
            ty: Type::Prim(PrimType::Str),
        });
    }
    let b0 = body.entry;
    let b1 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
        )],
        terminator: None,
    });
    let b2 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
        )],
        terminator: None,
    });
    let b3 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Phi(
            Local(3),
            vec![(b1, Local(1)), (b2, Local(2))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });
    body.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, b1)],
        b2,
    ));
    body.blocks[b1].terminator = Some(Terminator::Goto(b3));
    body.blocks[b2].terminator = Some(Terminator::Goto(b3));
    body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(b0, b2, ControlFlow::Conditional(false));
    body.blocks.add_edge(b1, b3, ControlFlow::Unconditional);
    body.blocks.add_edge(b2, b3, ControlFlow::Unconditional);

    ConstFold::run(&mut body);
    assert!(matches!(
        body.blocks[b3].instructions.first(),
        Some(Instruction::Assign(
            l,
            Rvalue::Use(Operand::Constant(Constant::Bytes(b)))
        )) if *l == Local(3) && b.as_slice() == [0x80, 0xff]
    ));
}

#[test]
fn test_v0870_rlib_branch_lowering_and_typed_switch_fold() {
    use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirStmt};
    use izel_mir::optim::ConstFold;
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };
    use izel_parser::ast::{Literal, Pattern};
    use izel_typeck::type_system::{PrimType, Type};

    let mut lowerer = izel_mir::lower::MirLowerer::new();
    let forge = HirForge {
        name: "branch_test".into(),
        def_id: izel_resolve::DefId(1),
        params: vec![],
        ret_type: Type::Prim(PrimType::I32),
        body: Some(HirBlock {
            stmts: vec![
                HirStmt::Expr(HirExpr::Branch {
                    target: Box::new(HirExpr::Literal(Literal::Int(5))),
                    arms: vec![
                        HirArm {
                            pattern: Pattern::Or(vec![
                                Pattern::Literal(Literal::Int(1)),
                                Pattern::Literal(Literal::Float(2.0)),
                                Pattern::Literal(Literal::Bool(true)),
                                Pattern::Literal(Literal::Str("s".into())),
                                Pattern::Literal(Literal::ByteStr(vec![1])),
                                Pattern::Literal(Literal::Nil),
                            ]),
                            bindings: vec![],
                            guard: Some(HirExpr::Literal(Literal::Bool(true))),
                            body: HirExpr::Return(None),
                        },
                        HirArm {
                            pattern: Pattern::Or(vec![
                                Pattern::Literal(Literal::Int(5)),
                                Pattern::Wildcard,
                            ]),
                            bindings: vec![(
                                "x".into(),
                                izel_resolve::DefId(2),
                                Type::Prim(PrimType::I32),
                            )],
                            guard: Some(HirExpr::Literal(Literal::Bool(false))),
                            body: HirExpr::Literal(Literal::Int(10)),
                        },
                        HirArm {
                            pattern: Pattern::Literal(Literal::Int(5)),
                            bindings: vec![],
                            guard: None,
                            body: HirExpr::Literal(Literal::Int(20)),
                        },
                    ],
                    ty: Type::Error,
                }),
                HirStmt::Expr(HirExpr::Branch {
                    target: Box::new(HirExpr::Literal(Literal::Int(0))),
                    arms: vec![HirArm {
                        pattern: Pattern::Wildcard,
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Return(None),
                    }],
                    ty: Type::Error,
                }),
            ],
            expr: None,
            span: izel_span::Span::dummy(),
        }),
        requires: vec![],
        ensures: vec![],
        name_span: izel_span::Span::dummy(),
        attributes: vec![],
        span: izel_span::Span::dummy(),
    };
    let _body = lowerer.lower_forge(&forge);

    // Typed SwitchInt folding via rlib
    for (ty, val, key, expect_hit) in [
        (Type::Prim(PrimType::I64), -1i128, (-1i128) as u128, true),
        (Type::Prim(PrimType::I64), 7i128, 7u128, true),
        (
            Type::Prim(PrimType::I64),
            -1i128,
            (i64::MIN as i128 - 1) as u128,
            false,
        ),
        (Type::Prim(PrimType::I128), -1i128, (-1i128) as u128, true),
        (Type::Prim(PrimType::U32), 3u128 as i128, 3u128, true),
        (Type::Prim(PrimType::U128), 3u128 as i128, 9u128, false),
    ] {
        let mut b = MirBody::new();
        b.locals.push(LocalData {
            name: "k".into(),
            ty,
        });
        let b0 = b.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(val))),
            )],
            terminator: None,
        });
        b.entry = b0;
        let bh = b.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let bd = b.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b.blocks.add_edge(b0, bh, ControlFlow::Conditional(true));
        b.blocks.add_edge(b0, bd, ControlFlow::Conditional(false));
        b.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(key, bh)],
            bd,
        ));
        assert!(ConstFold::run_changed(&mut b));
        assert!(matches!(
            b.blocks[b0].terminator,
            Some(Terminator::Goto(t)) if t == if expect_hit { bh } else { bd }
        ));
    }

    // Bool / Str / Ref / Phi / Call paths via rlib
    let mut b = MirBody::new();
    b.locals.push(LocalData {
        name: "bf".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    b.locals.push(LocalData {
        name: "sf".into(),
        ty: Type::Prim(PrimType::Str),
    });
    b.locals.push(LocalData {
        name: "rf".into(),
        ty: Type::Prim(PrimType::I32),
    });
    b.locals.push(LocalData {
        name: "pf".into(),
        ty: Type::Prim(PrimType::I32),
    });
    let b0 = b.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Bool(false))),
            ),
            Instruction::Assign(
                Local(1),
                Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
            ),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(3), false)),
            Instruction::Phi(Local(3), vec![]),
            Instruction::Call(Some(Local(3)), "g".into(), vec![]),
        ],
        terminator: None,
    });
    b.entry = b0;
    let bh = b.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    let bd = b.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    b.blocks.add_edge(b0, bh, ControlFlow::Conditional(true));
    b.blocks.add_edge(b0, bd, ControlFlow::Conditional(false));
    b.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Move(Local(0)),
        vec![(1, bh)],
        bd,
    ));
    assert!(ConstFold::run_changed(&mut b));
    b.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
        vec![(0, bh)],
        bd,
    ));
    assert!(!ConstFold::run_changed(&mut b));
}

#[test]
fn test_v0880_branch_pattern_match_never_and_or_variants() {
    use izel_hir::{HirArm, HirBlock, HirExpr, HirForge, HirParam};
    use izel_mir::lower::MirLowerer;
    use izel_mir::Terminator;
    use izel_parser::ast::{Literal, Pattern};
    use izel_resolve::DefId;
    use izel_span::Span;
    use izel_typeck::type_system::{PrimType, Type};

    let sp = Span::dummy();
    let forge = HirForge {
        def_id: DefId(1),
        name: "pat_never_or".to_string(),
        name_span: sp,
        params: vec![HirParam {
            name: "x".to_string(),
            def_id: DefId(2),
            ty: Type::Prim(PrimType::I32),
            default_value: None,
            is_variadic: false,
            span: sp,
        }],
        ret_type: Type::Prim(PrimType::I32),
        body: Some(HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Branch {
                target: Box::new(HirExpr::Ident(
                    "x".to_string(),
                    DefId(2),
                    Type::Prim(PrimType::I32),
                    sp,
                )),
                arms: vec![
                    // Unsupported Tuple pattern -> PatternMatch::Never (Goto next_bb)
                    HirArm {
                        pattern: Pattern::Tuple(vec![]),
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Literal(Literal::Int(10)),
                    },
                    // Empty Or pattern -> PatternMatch::Never
                    HirArm {
                        pattern: Pattern::Or(vec![]),
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Literal(Literal::Int(15)),
                    },
                    // Or with Literal + unsupported Tuple -> PatternMatch::Cond (does not collapse!)
                    HirArm {
                        pattern: Pattern::Or(vec![
                            Pattern::Literal(Literal::Int(1)),
                            Pattern::Literal(Literal::Int(3)),
                        ]),
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Literal(Literal::Int(15)),
                    },
                    HirArm {
                        pattern: Pattern::Or(vec![
                            Pattern::Literal(Literal::Int(1)),
                            Pattern::Tuple(vec![]),
                        ]),
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Literal(Literal::Int(20)),
                    },
                    // Or with Literal + Wildcard -> PatternMatch::Always
                    HirArm {
                        pattern: Pattern::Or(vec![
                            Pattern::Literal(Literal::Int(2)),
                            Pattern::Wildcard,
                        ]),
                        bindings: vec![],
                        guard: None,
                        body: HirExpr::Literal(Literal::Int(30)),
                    },
                ],
                ty: Type::Prim(PrimType::I32),
            })),
            span: sp,
        }),
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        span: sp,
    };

    let body = MirLowerer::new().lower_forge(&forge);
    let has_switch = body
        .blocks
        .node_weights()
        .any(|bb| matches!(bb.terminator, Some(Terminator::SwitchInt(_, _, _))));
    let has_goto = body
        .blocks
        .node_weights()
        .any(|bb| matches!(bb.terminator, Some(Terminator::Goto(_))));
    assert!(has_switch, "expected SwitchInt for satisfiable Or arm");
    assert!(has_goto, "expected Goto for unsupported Never arm");
}

#[test]
fn test_v0910_licm_skips_storage_live_local_rlib() {
    use izel_mir::{
        BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
        Rvalue, Terminator,
    };
    let mut body = MirBody::new();
    body.locals = vec![
        LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I32),
        },
        LocalData {
            name: "cond".into(),
            ty: Type::Prim(PrimType::Bool),
        },
    ];
    let pre = body.entry;
    let hdr = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let loop_body = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::StorageLive(Local(0)),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::StorageDead(Local(0)),
        ],
        terminator: Some(Terminator::Goto(hdr)),
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            0,
        ))))),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(hdr));
    body.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
    body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
        vec![(1, loop_body)],
        exit,
    ));
    body.blocks
        .add_edge(hdr, loop_body, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(hdr, exit, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(loop_body, hdr, ControlFlow::Unconditional);

    assert!(!izel_mir::optim::Licm::run_changed(&mut body));
}
