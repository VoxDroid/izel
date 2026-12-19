use izel_borrow::BorrowChecker;
use izel_mir::{
    BasicBlock, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
};

#[test]
fn wave7_rlib_borrow_coverage() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "ret".into(),
    });
    body.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Adt(izel_resolve::DefId(0)),
        name: "x".into(),
    });
    body.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "r1".into(),
    });
    body.locals.push(LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "r2".into(),
    });
    let b0 = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::ZoneEnter("z".into()),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
            Instruction::Assign(Local(3), Rvalue::Ref(Local(1), false)),
            Instruction::Call(None, "tide_run".into(), vec![Operand::Copy(Local(1))]),
            Instruction::ZoneExit("z".into()),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
    });
    body.entry = b0;
    let mut checker = BorrowChecker::new();
    let _ = checker.check(&body);
    assert!(!checker.errors.is_empty());
}
