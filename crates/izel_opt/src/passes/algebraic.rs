use crate::pass::Pass;
use izel_mir::{BinOp, Constant, Instruction, MirBody, Operand, Rvalue};

/// Algebraic identity and annihilator simplification pass on MIR.
pub struct AlgebraicSimplifyPass;

impl AlgebraicSimplifyPass {
    fn same_local(lhs: &Operand, rhs: &Operand) -> bool {
        match (lhs, rhs) {
            (Operand::Copy(a) | Operand::Move(a), Operand::Copy(b) | Operand::Move(b)) => a == b,
            _ => false,
        }
    }

    fn simplify_rvalue(rvalue: &Rvalue, is_int_dst: bool) -> Option<Rvalue> {
        let Rvalue::Binary(op, lhs, rhs) = rvalue else {
            return None;
        };
        if Self::same_local(lhs, rhs) {
            match op {
                BinOp::BitXor => return Some(Rvalue::Use(Operand::Constant(Constant::Int(0)))),
                BinOp::Sub if is_int_dst => {
                    return Some(Rvalue::Use(Operand::Constant(Constant::Int(0))))
                }
                BinOp::BitAnd | BinOp::BitOr => return Some(Rvalue::Use(lhs.clone())),
                _ => {}
            }
        }
        match (op, lhs, rhs) {
            (
                BinOp::Add | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr,
                x,
                Operand::Constant(Constant::Int(0)),
            )
            | (BinOp::Add | BinOp::BitOr | BinOp::BitXor, Operand::Constant(Constant::Int(0)), x)
            | (BinOp::Sub, x, Operand::Constant(Constant::Int(0)))
            | (BinOp::Mul | BinOp::Div, x, Operand::Constant(Constant::Int(1)))
            | (BinOp::Mul, Operand::Constant(Constant::Int(1)), x) => Some(Rvalue::Use(x.clone())),
            (BinOp::Mul | BinOp::BitAnd, _, Operand::Constant(Constant::Int(0)))
            | (BinOp::Mul | BinOp::BitAnd, Operand::Constant(Constant::Int(0)), _) => {
                Some(Rvalue::Use(Operand::Constant(Constant::Int(0))))
            }
            (BinOp::Rem, _, Operand::Constant(Constant::Int(1))) if is_int_dst => {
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
        let locals = &ir.locals;
        for block in ir.blocks.node_weights_mut() {
            for instr in &mut block.instructions {
                if let Instruction::Assign(dst, rvalue) = instr {
                    let is_int_dst = locals.get(dst.0).map(|l| l.is_integer()).unwrap_or(false);
                    if let Some(simplified) = Self::simplify_rvalue(rvalue, is_int_dst) {
                        *rvalue = simplified;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}
