use izel_mir::{
    BasicBlock, BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
    Terminator,
};
use izel_opt::passes::AlgebraicSimplifyPass;
use izel_opt::Pass;
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn wave11_algebraic_rlib_operand_int_info_none() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "res".to_string(),
        ty: Type::Prim(PrimType::I64),
    });
    body.locals.push(LocalData {
        name: "flag".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    let entry = body.entry;
    body.blocks[entry] = BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Mul,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Mul,
                    Operand::Constant(Constant::Int(3)),
                    Operand::Constant(Constant::Int(4)),
                ),
            ),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
    };
    let _ = AlgebraicSimplifyPass.run(&mut body);
}
