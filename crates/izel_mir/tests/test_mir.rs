use izel_mir::optim::{ConstFold, Dce, Licm, PipelineFusion, SelfRecInline};
use izel_mir::{BasicBlock, ControlFlow};
use izel_mir::{
    BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator, UnOp,
};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn mir_body_new_creates_entry_block() {
    let body = MirBody::new();

    assert_eq!(body.arg_count, 0);
    assert!(body.locals.is_empty());
    assert!(body.blocks.node_weight(body.entry).is_some());
}

#[test]
fn mir_body_allows_instruction_and_terminator_insertion() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let block = body.blocks.node_weight_mut(body.entry).unwrap();
    block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(7))),
    ));
    block.terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    assert_eq!(block.instructions.len(), 1);
    assert!(matches!(
        block.terminator,
        Some(Terminator::Return(Some(Operand::Copy(Local(0)))))
    ));
}

#[test]
fn dce_removes_unused_assignments_but_keeps_used_dataflow() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "a".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "b".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "unused".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "phi".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let entry = body.entry;
    let block = body.blocks.node_weight_mut(entry).unwrap();
    block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    block.instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Copy(Local(0))),
    ));
    block.instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Use(Operand::Constant(Constant::Int(99))),
    ));
    block
        .instructions
        .push(Instruction::Phi(Local(3), vec![(entry, Local(1))]));
    block.terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));

    Dce::run(&mut body);

    let block = body.blocks.node_weight(entry).unwrap();
    assert_eq!(block.instructions.len(), 3);
    assert!(!block
        .instructions
        .iter()
        .any(|instr| matches!(instr, Instruction::Assign(Local(2), _))));
}

#[test]
fn dce_handles_call_assert_and_switchint_usage() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "arg".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "res".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "unused".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let entry = body.entry;
    let block = body.blocks.node_weight_mut(entry).unwrap();
    block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(5))),
    ));
    block.instructions.push(Instruction::Call(
        Some(Local(1)),
        "id".to_string(),
        vec![Operand::Copy(Local(0))],
    ));
    block.instructions.push(Instruction::Assert(
        Operand::Copy(Local(1)),
        "expected non-zero".to_string(),
    ));
    block.instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Use(Operand::Constant(Constant::Int(42))),
    ));
    block.terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
        vec![(0, entry)],
        entry,
    ));

    Dce::run(&mut body);

    let block = body.blocks.node_weight(entry).unwrap();
    assert!(!block
        .instructions
        .iter()
        .any(|instr| matches!(instr, Instruction::Assign(Local(2), _))));
}

#[test]
fn dce_clears_unreachable_blocks() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "y".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let entry = body.entry;
    let reachable = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    let unreachable = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    body.blocks
        .add_edge(entry, reachable, ControlFlow::Unconditional);
    body.blocks
        .add_edge(reachable, entry, ControlFlow::Unconditional);

    let entry_block = body.blocks.node_weight_mut(entry).unwrap();
    entry_block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(10))),
    ));
    entry_block.terminator = Some(Terminator::Goto(reachable));

    let reachable_block = body.blocks.node_weight_mut(reachable).unwrap();
    reachable_block.instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Copy(Local(0))),
    ));
    reachable_block.terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let dead_block = body.blocks.node_weight_mut(unreachable).unwrap();
    dead_block.instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Constant(Constant::Int(999))),
    ));
    dead_block.terminator = Some(Terminator::Abort);

    Dce::run(&mut body);

    let dead_block = body.blocks.node_weight(unreachable).unwrap();
    assert!(dead_block.instructions.is_empty());
    assert!(dead_block.terminator.is_none());
}

#[test]
fn optimization_pass_helpers_are_callable() {
    let mut body = MirBody::new();
    PipelineFusion::run(&mut body);
    Licm::run(&mut body);

    assert!(body.blocks.node_weight(body.entry).is_some());
}

#[test]
fn dce_covers_binary_unary_ref_abort_and_unused_phi_paths() {
    let mut body = MirBody::new();
    for idx in 0..5 {
        body.locals.push(LocalData {
            name: format!("l{idx}"),
            ty: Type::Prim(PrimType::I32),
        });
    }

    let entry = body.entry;
    let block = body.blocks.node_weight_mut(entry).unwrap();
    block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    block.instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(2)),
        ),
    ));
    block.instructions.push(Instruction::StorageLive(Local(0)));
    block.instructions.push(Instruction::StorageDead(Local(0)));
    block.instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(1))),
    ));
    block
        .instructions
        .push(Instruction::Assign(Local(3), Rvalue::Ref(Local(2), false)));
    block
        .instructions
        .push(Instruction::Phi(Local(4), vec![(entry, Local(2))]));
    block.terminator = Some(Terminator::Abort);

    Dce::run(&mut body);

    let block = body.blocks.node_weight(entry).unwrap();
    assert!(matches!(block.terminator, Some(Terminator::Abort)));
    assert!(block
        .instructions
        .iter()
        .any(|instr| matches!(instr, Instruction::StorageLive(Local(0)))));
    assert!(!block
        .instructions
        .iter()
        .any(|instr| matches!(instr, Instruction::Phi(Local(4), _))));
}

#[test]
fn pipeline_fusion_combines_consecutive_iterator_calls() {
    let mut body = MirBody::new();
    for idx in 0..4 {
        body.locals.push(LocalData {
            name: format!("v{idx}"),
            ty: Type::Prim(PrimType::I32),
        });
    }

    let entry = body.entry;
    let block = body.blocks.node_weight_mut(entry).unwrap();
    block.instructions.push(Instruction::Call(
        Some(Local(1)),
        "map".to_string(),
        vec![Operand::Copy(Local(0)), Operand::Constant(Constant::Int(1))],
    ));
    block.instructions.push(Instruction::Call(
        Some(Local(2)),
        "filter".to_string(),
        vec![Operand::Move(Local(1)), Operand::Constant(Constant::Int(2))],
    ));
    block.instructions.push(Instruction::Call(
        Some(Local(3)),
        "collect".to_string(),
        vec![Operand::Copy(Local(2))],
    ));
    block.terminator = Some(Terminator::Return(Some(Operand::Move(Local(3)))));

    PipelineFusion::run(&mut body);

    let block = body.blocks.node_weight(entry).unwrap();
    assert_eq!(block.instructions.len(), 1);
    assert!(matches!(
        &block.instructions[0],
        Instruction::Call(Some(Local(3)), name, args)
            if name == "map_filter_collect" && args.len() == 3
    ));
}

#[test]
fn licm_hoists_loop_invariant_assignments_to_preheader() {
    let mut body = MirBody::new();
    for idx in 0..4 {
        body.locals.push(LocalData {
            name: format!("l{idx}"),
            ty: Type::Prim(PrimType::I32),
        });
    }

    let entry = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let loop_body = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });

    body.blocks
        .add_edge(entry, header, ControlFlow::Unconditional);
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(10))),
    ));
    body.blocks[entry].terminator = Some(Terminator::Goto(header));

    body.blocks
        .add_edge(header, loop_body, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(header, exit, ControlFlow::Conditional(false));
    body.blocks[header].terminator = Some(Terminator::SwitchInt(
        Operand::Constant(Constant::Bool(true)),
        vec![(1, loop_body)],
        exit,
    ));

    body.blocks
        .add_edge(loop_body, header, ControlFlow::Unconditional);
    // Invariant assignment: depends only on Local(0) defined outside the loop.
    body.blocks[loop_body]
        .instructions
        .push(Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(5)),
            ),
        ));
    // Variant assignment: depends on Local(2) which is defined inside the loop.
    body.blocks[loop_body]
        .instructions
        .push(Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(2)),
                Operand::Constant(Constant::Int(1)),
            ),
        ));
    body.blocks[loop_body].terminator = Some(Terminator::Goto(header));
    body.blocks[exit].terminator = Some(Terminator::Return(None));

    Licm::run(&mut body);

    assert!(body.blocks[entry]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(1), _))));
    assert!(!body.blocks[loop_body]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(1), _))));
    assert!(body.blocks[loop_body]
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(Local(2), _))));
}

#[test]
fn tco_rewrites_recursive_self_tail_call_to_header_loop() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirParam};
    use izel_mir::lower::MirLowerer;
    use izel_resolve::DefId;
    use izel_span::Span;

    let span = Span::dummy();
    let i32_ty = Type::Prim(PrimType::I32);
    let n_def = DefId(100);
    let acc_def = DefId(101);

    let forge = HirForge {
        name: "countdown".to_string(),
        name_span: span,
        def_id: DefId(1),
        params: vec![
            HirParam {
                name: "n".to_string(),
                def_id: n_def,
                ty: i32_ty.clone(),
                default_value: None,
                is_variadic: false,
                span,
            },
            HirParam {
                name: "acc".to_string(),
                def_id: acc_def,
                ty: i32_ty.clone(),
                default_value: None,
                is_variadic: false,
                span,
            },
        ],
        ret_type: i32_ty.clone(),
        attributes: vec![],
        body: Some(HirBlock {
            stmts: vec![],
            expr: Some(Box::new(HirExpr::Return(Some(Box::new(HirExpr::Call(
                Box::new(HirExpr::Ident(
                    "countdown".to_string(),
                    DefId(1),
                    i32_ty.clone(),
                    span,
                )),
                vec![
                    HirExpr::Ident("n".to_string(), n_def, i32_ty.clone(), span),
                    HirExpr::Ident("acc".to_string(), acc_def, i32_ty, span),
                ],
                vec![],
                Type::Prim(PrimType::I32),
            )))))),
            span,
        }),
        requires: vec![],
        ensures: vec![],
        span,
    };

    let mut lowerer = MirLowerer::new();
    let mir = lowerer.lower_forge(&forge);

    // Self-tail-call must be rewritten to Goto(entry) with zero Call instructions (O(1) stack).
    let mut has_goto_entry = false;
    let mut has_recursive_call = false;
    for node in mir.blocks.node_indices() {
        for instr in &mir.blocks[node].instructions {
            if matches!(instr, Instruction::Call(_, name, _) if name == "countdown") {
                has_recursive_call = true;
            }
        }
        if matches!(mir.blocks[node].terminator, Some(Terminator::Goto(_))) {
            has_goto_entry = true;
        }
    }
    assert!(has_goto_entry, "tail call should jump back to entry header");
    assert!(
        !has_recursive_call,
        "tail call should not emit a stack call"
    );
}

#[test]
fn const_fold_evaluates_integer_and_boolean_constants() {
    let mut body = MirBody::new();
    for idx in 0..4 {
        body.locals.push(LocalData {
            name: format!("c{idx}"),
            ty: Type::Prim(PrimType::I32),
        });
    }

    let entry = body.entry;
    let block = body.blocks.node_weight_mut(entry).unwrap();
    block.instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(2)),
            Operand::Constant(Constant::Int(3)),
        ),
    ));
    block.instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::Div,
            Operand::Constant(Constant::Int(10)),
            Operand::Constant(Constant::Int(2)),
        ),
    ));
    block.instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(7))),
    ));
    block.instructions.push(Instruction::Assign(
        Local(3),
        Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Bool(false))),
    ));

    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            Local(0),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Constant(Constant::Int(6)),
                Operand::Constant(Constant::Int(0)),
            ),
        ));
    ConstFold::run(&mut body);

    let instrs = &body.blocks[entry].instructions;
    assert!(matches!(
        instrs[0],
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(5))))
    ));
    assert!(matches!(
        instrs[1],
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(5))))
    ));
    assert!(matches!(
        instrs[2],
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(-7))))
    ));
    assert!(matches!(
        instrs[3],
        Instruction::Assign(
            Local(3),
            Rvalue::Use(Operand::Constant(Constant::Bool(true)))
        )
    ));
}

#[test]
fn const_fold_covers_all_integer_binary_ops_and_licm_without_preheader() {
    let mut body = MirBody::new();
    let ops = [
        BinOp::Sub,
        BinOp::Mul,
        BinOp::Eq,
        BinOp::Ne,
        BinOp::Lt,
        BinOp::Le,
        BinOp::Gt,
        BinOp::Ge,
    ];
    for (idx, op) in ops.into_iter().enumerate() {
        body.locals.push(LocalData {
            name: format!("t{}", idx),
            ty: Type::Prim(PrimType::I32),
        });
        body.blocks[body.entry]
            .instructions
            .push(Instruction::Assign(
                Local(idx),
                Rvalue::Binary(
                    op,
                    Operand::Constant(Constant::Int(6)),
                    Operand::Constant(Constant::Int(3)),
                ),
            ));
    }

    // Loop directly on entry block (no preheader) so LICM exercises `preheader = None`.
    let loop_body = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(0),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        )],
        terminator: Some(Terminator::Goto(body.entry)),
    });
    body.blocks
        .add_edge(body.entry, loop_body, ControlFlow::Unconditional);
    body.blocks
        .add_edge(loop_body, body.entry, ControlFlow::Unconditional);
    body.blocks[body.entry].terminator = Some(Terminator::Goto(loop_body));

    body.blocks[body.entry]
        .instructions
        .push(Instruction::Assign(
            Local(0),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Constant(Constant::Int(6)),
                Operand::Constant(Constant::Int(0)),
            ),
        ));
    ConstFold::run(&mut body);
    Licm::run(&mut body);

    assert!(matches!(
        body.blocks[body.entry].instructions[0],
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(3))))
    ));
    assert!(matches!(
        body.blocks[body.entry].instructions[1],
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(18))))
    ));
    assert!(matches!(
        body.blocks[body.entry].instructions[2],
        Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Bool(false)))
        )
    ));
}

#[test]
fn dce_and_licm_cover_missing_terminator_and_forward_edge() {
    let mut body = MirBody::new();
    let bb1 = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    body.blocks
        .add_edge(body.entry, bb1, ControlFlow::Unconditional);
    izel_mir::optim::Dce::run(&mut body);
    izel_mir::optim::Licm::run(&mut body);
}

#[test]
fn mir_lowers_and_folds_rem_operator() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirParam, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_mir::optim::ConstFold;
    use izel_mir::{BinOp, Constant, Instruction, Local, MirBody, Operand, Rvalue};
    use izel_parser::ast::{BinaryOp, Literal};
    use izel_resolve::DefId;
    use izel_span::Span;
    use izel_typeck::type_system::{PrimType, Type};

    let rem_expr = HirExpr::Binary(
        BinaryOp::Rem,
        Box::new(HirExpr::Ident(
            "x".to_string(),
            DefId(2),
            Type::Prim(PrimType::I32),
            Span::dummy(),
        )),
        Box::new(HirExpr::Literal(Literal::Int(5))),
        Type::Prim(PrimType::I32),
    );
    let forge = HirForge {
        name: "rem_fn".to_string(),
        name_span: Span::dummy(),
        def_id: DefId(1),
        params: vec![HirParam {
            name: "x".to_string(),
            def_id: DefId(2),
            ty: Type::Prim(PrimType::I32),
            default_value: None,
            is_variadic: false,
            span: Span::dummy(),
        }],
        ret_type: Type::Prim(PrimType::I32),
        body: Some(HirBlock {
            stmts: vec![HirStmt::Let {
                name: "r".to_string(),
                def_id: DefId(3),
                ty: Type::Prim(PrimType::I32),
                init: Some(rem_expr),
                span: Span::dummy(),
            }],
            expr: None,
            span: Span::dummy(),
        }),
        attributes: vec![],
        requires: vec![],
        ensures: vec![],
        span: Span::dummy(),
    };
    let mut lowerer = MirLowerer::new();
    let lowered = lowerer.lower_forge(&forge);
    assert!(lowered.blocks.node_weights().any(|b| b
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::Assign(_, Rvalue::Binary(BinOp::Rem, _, _))))));

    let mut body = MirBody::new();
    let entry = body.entry;
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Binary(
            BinOp::Rem,
            Operand::Constant(Constant::Int(17)),
            Operand::Constant(Constant::Int(5)),
        ),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::Rem,
            Operand::Constant(Constant::Int(17)),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    ConstFold::run(&mut body);
    assert!(matches!(
        body.blocks[entry].instructions[0],
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(2))))
    ));
}

#[test]
fn self_rec_inline_unrolls_pure_recursion_and_skips_ineligible() {
    use izel_typeck::type_system::{PrimType, Type};

    // 1. Ineligible: arg_count == 0
    let mut empty = MirBody::new();
    assert!(!SelfRecInline::run_for_name(&mut empty, "f"));

    // 2. Ineligible: non-self call
    let mut non_self = MirBody::new();
    non_self.arg_count = 1;
    non_self.locals.push(LocalData {
        name: "n".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    non_self.blocks[non_self.entry]
        .instructions
        .push(Instruction::Call(None, "other".to_string(), vec![]));
    assert!(!SelfRecInline::run_for_name(&mut non_self, "f"));

    // 3. Ineligible: 0 self-calls
    let mut no_rec = MirBody::new();
    no_rec.arg_count = 1;
    no_rec.locals.push(LocalData {
        name: "n".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    assert!(!SelfRecInline::run_for_name(&mut no_rec, "f"));

    // 4. Eligible pure self-recursive function covering all instruction & terminator kinds
    let mut body = MirBody::new();
    body.arg_count = 1;
    for name in ["n", "tmp", "res", "neg", "ref_l"] {
        body.locals.push(LocalData {
            name: name.to_string(),
            ty: Type::Prim(PrimType::I32),
        });
    }
    let entry = body.entry;
    let base_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
    });
    let rec_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::StorageLive(Local(1)),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Sub,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(Local(3), Rvalue::Unary(UnOp::Neg, Operand::Move(Local(1)))),
            Instruction::Assign(Local(4), Rvalue::Ref(Local(0), false)),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Call(
                Some(Local(2)),
                "f".to_string(),
                vec![Operand::Copy(Local(1))],
            ),
            Instruction::StorageDead(Local(1)),
        ],
        terminator: Some(Terminator::Goto(base_bb)),
    });
    let void_ret_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    let abort_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Abort),
    });
    let none_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(0, base_bb), (1, void_ret_bb), (2, abort_bb), (3, none_bb)],
        rec_bb,
    ));
    body.blocks
        .add_edge(entry, base_bb, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, rec_bb, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(rec_bb, base_bb, ControlFlow::Unconditional);

    let before_blocks = body.blocks.node_count();
    assert!(SelfRecInline::run_for_name(&mut body, "f"));
    assert!(body.blocks.node_count() > before_blocks);
}

#[test]
fn mir_lowers_and_folds_bitwise_and_shift_ops() {
    use izel_typeck::type_system::{PrimType, Type};
    let mut body = MirBody::new();
    for i in 0..5 {
        body.locals.push(LocalData {
            name: format!("b{}", i),
            ty: Type::Prim(PrimType::I32),
        });
    }
    let ops = [
        (Local(0), BinOp::BitAnd, 0b1101, 0b1011, 0b1001),
        (Local(1), BinOp::BitOr, 0b1100, 0b0011, 0b1111),
        (Local(2), BinOp::BitXor, 0b1100, 0b1010, 0b0110),
        (Local(3), BinOp::Shl, 3, 2, 12),
        (Local(4), BinOp::Shr, 16, 2, 4),
    ];
    for &(l, op, a, b, _) in &ops {
        body.blocks[body.entry]
            .instructions
            .push(Instruction::Assign(
                l,
                Rvalue::Binary(
                    op,
                    Operand::Constant(Constant::Int(a)),
                    Operand::Constant(Constant::Int(b)),
                ),
            ));
    }
    ConstFold::run(&mut body);
    for (idx, &(_, _, _, _, expected)) in ops.iter().enumerate() {
        assert!(matches!(
            &body.blocks[body.entry].instructions[idx],
            Instruction::Assign(_, Rvalue::Use(Operand::Constant(Constant::Int(v)))) if *v == expected
        ));
    }

    // Also test MIR lowering of all 5 bitwise/shift ops
    let mut lowerer = izel_mir::lower::MirLowerer::new();
    let span = izel_span::Span::dummy();
    let i32_t = Type::Prim(PrimType::I32);
    let lit = |v: i128| {
        Box::new(izel_hir::HirExpr::Literal(izel_parser::ast::Literal::Int(
            v,
        )))
    };
    let bin = |op, l, r| Box::new(izel_hir::HirExpr::Binary(op, l, r, i32_t.clone()));
    let expr = bin(
        izel_parser::ast::BinaryOp::Shr,
        bin(
            izel_parser::ast::BinaryOp::BitXor,
            bin(
                izel_parser::ast::BinaryOp::BitOr,
                bin(
                    izel_parser::ast::BinaryOp::BitAnd,
                    bin(izel_parser::ast::BinaryOp::Shl, lit(1), lit(4)),
                    lit(31),
                ),
                lit(2),
            ),
            lit(6),
        ),
        lit(1),
    );
    let forge = izel_hir::HirForge {
        def_id: izel_resolve::DefId(700),
        name: "bits".to_string(),
        name_span: span,
        params: vec![],
        ret_type: i32_t,
        body: Some(izel_hir::HirBlock {
            stmts: vec![],
            expr: Some(expr),
            span,
        }),
        requires: vec![],
        ensures: vec![],
        attributes: vec![],
        span,
    };
    let mir = lowerer.lower_forge(&forge);
    assert!(mir.blocks.node_count() >= 2);
}

#[test]
fn licm_does_not_hoist_reassigned_loop_counter_reset() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "i".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "c".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    let counter = Local(0);
    let cond = Local(1);

    let pre = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    let inner = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });

    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);

    // Header resets counter = 0, inner increments counter = counter + 1
    body.blocks[header].instructions.push(Instruction::Assign(
        counter,
        Rvalue::Use(Operand::Constant(Constant::Int(0))),
    ));
    body.blocks[header].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(cond),
        vec![(1, inner)],
        exit,
    ));
    body.blocks
        .add_edge(header, inner, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(header, exit, ControlFlow::Conditional(false));

    body.blocks[inner].instructions.push(Instruction::Assign(
        counter,
        Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(counter),
            Operand::Constant(Constant::Int(1)),
        ),
    ));
    body.blocks[inner].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(inner, header, ControlFlow::Unconditional);
    body.blocks[exit].terminator = Some(Terminator::Return(None));

    let changed = Licm::run_changed(&mut body);
    assert!(
        !changed,
        "reassigned loop counter reset must not be hoisted"
    );
    assert!(body.blocks[pre].instructions.is_empty());
    assert_eq!(body.blocks[header].instructions.len(), 1);
}

#[test]
fn licm_skips_non_dominating_merge_edge() {
    // Reproduces nested-if CFG where an inner block (higher BlockId) jumps to an
    // earlier-allocated merge block (lower BlockId): dst.index() <= src.index()
    // looks like a back-edge, but `merge` does NOT dominate `inner_then`.
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "cond".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    let cond = Local(0);
    let x = Local(1);

    let entry = body.entry; // bb0
    let merge = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: Some(Terminator::Return(Some(Operand::Copy(x)))),
    }); // bb1 (lower id than bb3)
    let else_bb = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: Some(Terminator::Goto(merge)),
    }); // bb2
    let inner_then = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        )],
        terminator: Some(Terminator::Goto(merge)),
    }); // bb3 -> bb1 (1 <= 3, non-dominating!)

    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(cond),
        vec![(1, inner_then)],
        else_bb,
    ));
    body.blocks
        .add_edge(entry, inner_then, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, else_bb, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(else_bb, merge, ControlFlow::Unconditional);
    body.blocks
        .add_edge(inner_then, merge, ControlFlow::Unconditional);

    let changed = Licm::run_changed(&mut body);
    assert!(!changed, "non-dominating merge edge must not trigger LICM");
    assert!(body.blocks[else_bb].instructions.is_empty());
    assert_eq!(body.blocks[inner_then].instructions.len(), 1);
}

#[test]
fn licm_does_not_hoist_write_to_outer_defined_local() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "found".into(),
        ty: Type::Prim(PrimType::I32),
    });
    let pre = body.entry;
    let empty_bb = || BasicBlock {
        instructions: vec![],
        terminator: None,
    };
    let header = body.blocks.add_node(empty_bb());
    let body_bb = body.blocks.add_node(empty_bb());
    let exit = body.blocks.add_node(empty_bb());

    body.blocks[pre].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(0))),
    ));
    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);

    body.blocks[header].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(0, body_bb)],
        exit,
    ));
    body.blocks
        .add_edge(header, body_bb, ControlFlow::Unconditional);
    body.blocks
        .add_edge(header, exit, ControlFlow::Unconditional);

    body.blocks[body_bb].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    body.blocks[body_bb].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(body_bb, header, ControlFlow::Unconditional);

    body.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    let changed = Licm::run_changed(&mut body);
    assert!(!changed, "must not hoist write to outer-defined local");
    assert_eq!(body.blocks[pre].instructions.len(), 1);
    assert_eq!(body.blocks[body_bb].instructions.len(), 1);
}

#[test]
fn mir_lowers_short_circuit_and_or_and_copyable_witness() {
    use izel_hir::{HirBlock, HirExpr, HirForge, HirParam, HirStmt};
    use izel_mir::lower::MirLowerer;
    use izel_parser::ast::{BinaryOp, Literal};
    use izel_resolve::DefId;
    use izel_span::Span;
    use izel_typeck::type_system::{BuiltinWitness, PrimType, Type};

    let witness_ty = Type::Witness(Box::new(Type::Adt(DefId(77))));
    let builtin_witness_ty =
        Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Adt(DefId(78))));

    let forge = HirForge {
        name: "logic_test".to_string(),
        name_span: Span::dummy(),
        def_id: DefId(1),
        params: vec![
            HirParam {
                name: "w1".to_string(),
                def_id: DefId(10),
                ty: witness_ty.clone(),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            },
            HirParam {
                name: "w2".to_string(),
                def_id: DefId(11),
                ty: builtin_witness_ty.clone(),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            },
        ],
        attributes: vec![],
        ret_type: Type::Prim(PrimType::Bool),
        body: Some(HirBlock {
            stmts: vec![
                // Let with Type::Error triggers infer_expr_type for comparison/logical & arithmetic ops
                HirStmt::Let {
                    name: "a".to_string(),
                    def_id: DefId(20),
                    ty: Type::Error,
                    init: Some(HirExpr::Binary(
                        BinaryOp::And,
                        Box::new(HirExpr::Literal(Literal::Bool(true))),
                        Box::new(HirExpr::Literal(Literal::Bool(false))),
                        Type::Error,
                    )),
                    span: Span::dummy(),
                },
                HirStmt::Let {
                    name: "b".to_string(),
                    def_id: DefId(21),
                    ty: Type::Error,
                    init: Some(HirExpr::Binary(
                        BinaryOp::Or,
                        Box::new(HirExpr::Literal(Literal::Bool(false))),
                        Box::new(HirExpr::Literal(Literal::Bool(true))),
                        Type::Error,
                    )),
                    span: Span::dummy(),
                },
                HirStmt::Let {
                    name: "sum".to_string(),
                    def_id: DefId(22),
                    ty: Type::Error,
                    init: Some(HirExpr::Binary(
                        BinaryOp::Add,
                        Box::new(HirExpr::Literal(Literal::Int(2))),
                        Box::new(HirExpr::Literal(Literal::Int(3))),
                        Type::Error,
                    )),
                    span: Span::dummy(),
                },
                // Reusing non-Copy ADT witnesses must produce Operand::Copy
                HirStmt::Expr(HirExpr::Call(
                    Box::new(HirExpr::Ident(
                        "consume".to_string(),
                        DefId(30),
                        Type::Error,
                        Span::dummy(),
                    )),
                    vec![
                        HirExpr::Ident("w1".to_string(), DefId(10), witness_ty, Span::dummy()),
                        HirExpr::Ident(
                            "w2".to_string(),
                            DefId(11),
                            builtin_witness_ty,
                            Span::dummy(),
                        ),
                    ],
                    vec![],
                    Type::Prim(PrimType::Void),
                )),
                // Short-circuit with early-return RHS on both && and ||
                HirStmt::Expr(HirExpr::Binary(
                    BinaryOp::And,
                    Box::new(HirExpr::Literal(Literal::Bool(true))),
                    Box::new(HirExpr::Return(Some(Box::new(HirExpr::Literal(
                        Literal::Bool(false),
                    ))))),
                    Type::Prim(PrimType::Bool),
                )),
                HirStmt::Expr(HirExpr::Binary(
                    BinaryOp::Or,
                    Box::new(HirExpr::Literal(Literal::Bool(false))),
                    Box::new(HirExpr::Return(Some(Box::new(HirExpr::Literal(
                        Literal::Bool(true),
                    ))))),
                    Type::Prim(PrimType::Bool),
                )),
            ],
            expr: Some(Box::new(HirExpr::Ident(
                "b".to_string(),
                DefId(21),
                Type::Prim(PrimType::Bool),
                Span::dummy(),
            ))),
            span: Span::dummy(),
        }),
        requires: vec![],
        ensures: vec![],
        span: Span::dummy(),
    };

    let mut lowerer = MirLowerer::new();
    let mir = lowerer.lower_forge(&forge);

    // Must have emitted SwitchInt terminators for short-circuit && and ||
    let switch_count = mir
        .blocks
        .node_weights()
        .filter(|bb| matches!(bb.terminator, Some(Terminator::SwitchInt(..))))
        .count();
    assert!(
        switch_count >= 4,
        "expected >= 4 SwitchInt terminators for short-circuit && and ||, got {}",
        switch_count
    );

    // Check inferred local types
    let a_local = mir.locals.iter().find(|l| l.name == "a").unwrap();
    assert_eq!(a_local.ty, Type::Prim(PrimType::Bool));
    let sum_local = mir.locals.iter().find(|l| l.name == "sum").unwrap();
    assert_eq!(sum_local.ty, Type::Prim(PrimType::I32));

    // Verify w1 and w2 were copied, not moved
    let has_copy_w1 = mir.blocks.node_weights().any(|bb| {
        bb.instructions.iter().any(|inst| match inst {
            Instruction::Call(_, name, args) if name == "consume" => {
                matches!(args.as_slice(), [Operand::Copy(_), Operand::Copy(_)])
            }
            _ => false,
        })
    });
    assert!(
        has_copy_w1,
        "expected Witness<Adt> params to lower as Operand::Copy"
    );
}

#[test]
fn tco_skips_function_with_zone_enter() {
    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals.push(LocalData {
        name: "n".to_string(),
        ty: Type::Error,
    });
    body.locals.push(LocalData {
        name: "res".to_string(),
        ty: Type::Error,
    });
    let entry = body.entry;
    body.blocks[entry]
        .instructions
        .push(Instruction::ZoneEnter("scratch".to_string()));
    body.blocks[entry].instructions.push(Instruction::Call(
        Some(Local(1)),
        "zone_rec".to_string(),
        vec![Operand::Copy(Local(0))],
    ));
    body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let changed = izel_mir::optim::Tco::run_for_name(&mut body, "zone_rec");
    assert!(
        !changed,
        "TCO must not rewrite functions containing ZoneEnter"
    );
}
