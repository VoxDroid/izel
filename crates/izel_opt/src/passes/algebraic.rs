use crate::pass::Pass;
use izel_mir::{BinOp, Constant, Instruction, MirBody, Operand, Rvalue};

/// Algebraic identity and annihilator simplification pass on MIR.
pub struct AlgebraicSimplifyPass;

impl AlgebraicSimplifyPass {
    fn simplify_rvalue(rvalue: &Rvalue) -> Option<Rvalue> {
        let Rvalue::Binary(op, lhs, rhs) = rvalue else {
            return None;
        };
        match (op, lhs, rhs) {
            (BinOp::Add | BinOp::BitOr | BinOp::BitXor, x, Operand::Constant(Constant::Int(0)))
            | (BinOp::Add | BinOp::BitOr | BinOp::BitXor, Operand::Constant(Constant::Int(0)), x)
            | (BinOp::Sub, x, Operand::Constant(Constant::Int(0)))
            | (BinOp::Mul, x, Operand::Constant(Constant::Int(1)))
            | (BinOp::Mul, Operand::Constant(Constant::Int(1)), x) => Some(Rvalue::Use(x.clone())),
            (BinOp::Mul | BinOp::BitAnd, _, Operand::Constant(Constant::Int(0)))
            | (BinOp::Mul | BinOp::BitAnd, Operand::Constant(Constant::Int(0)), _) => {
                Some(Rvalue::Use(Operand::Constant(Constant::Int(0))))
            }
            _ => None,
        }
    }
}

impl Pass<MirBody> for AlgebraicSimplifyPass {
    fn name(&self) -> &str {
        "algebraic_simplify"
    }

    fn run(&self, ir: &mut MirBody) -> bool {
        let mut changed = false;
        for block in ir.blocks.node_weights_mut() {
            for instr in &mut block.instructions {
                if let Instruction::Assign(_, rvalue) = instr {
                    if let Some(simplified) = Self::simplify_rvalue(rvalue) {
                        *rvalue = simplified;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}
