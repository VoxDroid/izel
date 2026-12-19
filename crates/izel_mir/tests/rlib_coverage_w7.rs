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
