use izel_mir::{
    BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
    Rvalue, Terminator,
};
use izel_opt::passes::{AlgebraicSimplifyPass, CfgSimplifyPass, DsePass, JumpThreadPass, SccpPass};
use izel_opt::Pass;

#[test]
fn wave7_rlib_opt_passes_coverage() {
    // DSE + Algebraic through rlib
    let mut b = MirBody::new();
    b.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "x".into(),
    });
    b.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "y".into(),
    });
    b.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "dead".into(),
    });
    let bb0 = b.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(0)),
                ),
            ),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Mul,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    b.entry = bb0;
    let _ = AlgebraicSimplifyPass.run(&mut b);
    let _ = DsePass.run(&mut b);
    let _ = SccpPass.run(&mut b);
    let _ = CfgSimplifyPass.run(&mut b);
    let _ = JumpThreadPass.run(&mut b);

    // Multi-block SwitchInt + Goto for CfgSimplify, Sccp, JumpThread rlib paths
    let mut m = MirBody::new();
    m.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool),
        name: "c".into(),
    });
    let b0 = m.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        )],
        terminator: None,
    });
    let b1 = m.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let b2 = m.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    m.entry = b0;
    m.blocks[b0].terminator = Some(Terminator::Goto(b1));
    m.blocks[b1].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, b2)],
        b2,
    ));
    m.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
    m.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));
    let _ = JumpThreadPass.run(&mut m);
    let _ = SccpPass.run(&mut m);
    let _ = CfgSimplifyPass.run(&mut m);
}

#[test]
fn wave9_opt_remaining_branches_rlib() {
    use izel_typeck::type_system::{PrimType, Type};

    // 1. DSE: StorageLive(local)
    {
        let mut m = MirBody::new();
        m.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let b0 = m.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::StorageLive(Local(0)),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::StorageDead(Local(0)),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        m.entry = b0;
        let _ = DsePass.run(&mut m);
    }

    // 2. SCCP: L640 F (SwitchInt on constant negative int already a Constant operand)
    //    and L640 T (SwitchInt on Copy of local holding negative int)
    //    and L26 (Lattice::meet Const(1) vs Const(2)) + L594 (Rvalue::Use substitution)
    {
        let mut m = MirBody::new();
        for name in ["c", "neg", "phi_x", "u"] {
            m.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        m.arg_count = 1;
        let b0 = m.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(1)))),
            ],
            terminator: None,
        });
        let b1 = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            )],
            terminator: None,
        });
        let b2 = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Int(2))),
            )],
            terminator: None,
        });
        let b3 = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(
                Local(2),
                vec![(b1, Local(2)), (b2, Local(2))],
            )],
            terminator: None,
        });
        let b4 = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        m.entry = b0;
        m.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b1)],
            b2,
        ));
        // b1: SwitchInt on Copy(Local(1)) where Local(1) = -1 -> L640 T
        m.blocks[b1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, b3)],
            b3,
        ));
        // b2: SwitchInt on Constant(-1) directly -> L640 F
        m.blocks[b2].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(-1)),
            vec![(1, b3)],
            b3,
        ));
        m.blocks[b3].terminator = Some(Terminator::Goto(b4));
        m.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        m.blocks.add_edge(b0, b2, ControlFlow::Conditional(false));
        m.blocks.add_edge(b1, b3, ControlFlow::Conditional(true));
        m.blocks.add_edge(b2, b3, ControlFlow::Conditional(true));
        m.blocks.add_edge(b3, b4, ControlFlow::Unconditional);
        let _ = SccpPass.run(&mut m);
    }

    // 3. CFG Simplify: block merge a -> b where b ends in SwitchInt with duplicate targets AND otherwise == target
    //    Hits L36 F, L251 T/F, L255 F
    {
        let mut m = MirBody::new();
        m.locals.push(LocalData {
            name: "p".into(),
            ty: Type::Prim(PrimType::I64),
        });
        m.arg_count = 1;
        let a = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::StorageLive(Local(0))],
            terminator: None,
        });
        let c = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        m.entry = a;
        m.blocks[a].terminator = Some(Terminator::Goto(b));
        m.blocks[b].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, c), (2, c)],
            c,
        ));
        m.blocks.add_edge(a, b, ControlFlow::Unconditional);
        m.blocks.add_edge(b, c, ControlFlow::Conditional(true));
        let _ = CfgSimplifyPass.run(&mut m);
    }

    // 4. JumpThread:
    //    (a) L244 T (diamond of threadable blocks pushing same block twice in can_reach_mid_through_threadable)
    //    (b) L291 F (Call(Some(other), ..) where other != local in pred)
    //    (c) L454 None & L483 None (resolve_incoming_local returns None on arm & otherwise)
    {
        let mut m = MirBody::new();
        for name in ["arg", "cond", "other"] {
            m.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        m.arg_count = 1;
        let entry = m.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(Some(Local(2)), "side_effect".into(), vec![]),
            ],
            terminator: None,
        });
        // mid_ok -> diamond (d0 -> d1, d2 -> d3 -> return)
        let mid_ok = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let d0 = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let d1 = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let d2 = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let d3 = m.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        // mid_bad_phi: threadable mid whose Phi for cond_local has NO entry for entry
        let mid_bad1 = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(Local(1), vec![(d0, Local(0))])],
            terminator: None,
        });
        let mid_bad2 = m.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(Local(1), vec![(d0, Local(0))])],
            terminator: None,
        });
        m.entry = entry;
        m.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid_ok), (2, mid_bad1)],
            mid_bad2,
        ));
        m.blocks[mid_ok].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, d0)],
            d3,
        ));
        m.blocks[d0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, d1)],
            d2,
        ));
        m.blocks[d1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, d3)],
            d3,
        ));
        m.blocks[d2].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, d3)],
            d3,
        ));
        m.blocks[mid_bad1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, d3)],
            d3,
        ));
        m.blocks[mid_bad2].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, d3)],
            d3,
        ));
        m.blocks
            .add_edge(entry, mid_ok, ControlFlow::Conditional(true));
        m.blocks
            .add_edge(entry, mid_bad1, ControlFlow::Conditional(true));
        m.blocks
            .add_edge(entry, mid_bad2, ControlFlow::Conditional(false));
        m.blocks
            .add_edge(mid_ok, d0, ControlFlow::Conditional(true));
        m.blocks
            .add_edge(mid_ok, d3, ControlFlow::Conditional(false));
        m.blocks.add_edge(d0, d1, ControlFlow::Conditional(true));
        m.blocks.add_edge(d0, d2, ControlFlow::Conditional(false));
        m.blocks.add_edge(d1, d3, ControlFlow::Conditional(true));
        m.blocks.add_edge(d2, d3, ControlFlow::Conditional(true));
        m.blocks
            .add_edge(mid_bad1, d3, ControlFlow::Conditional(true));
        m.blocks
            .add_edge(mid_bad2, d3, ControlFlow::Conditional(true));
        let _ = JumpThreadPass.run(&mut m);
    }
}
