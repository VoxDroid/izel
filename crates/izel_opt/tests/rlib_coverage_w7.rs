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
