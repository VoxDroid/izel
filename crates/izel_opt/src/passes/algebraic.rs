use crate::pass::Pass;
use izel_mir::{BinOp, Constant, Instruction, MirBody, Operand, Rvalue};

/// Algebraic identity, annihilator, and power-of-two strength reduction pass on MIR.
pub struct AlgebraicSimplifyPass;

impl AlgebraicSimplifyPass {
    fn same_local(lhs: &Operand, rhs: &Operand) -> bool {
        match (lhs, rhs) {
            (Operand::Copy(a), Operand::Copy(b)) => a == b,
            _ => false,
        }
    }

    fn is_move(op: &Operand) -> bool {
        matches!(op, Operand::Move(_))
    }

    fn power_of_two_shift(c: i128, bit_width: u32) -> Option<i128> {
        if c <= 1 {
            return None;
        }
        let u = c as u128;
        if !u.is_power_of_two() {
            return None;
        }
        let shift = u.trailing_zeros();
        if shift < bit_width {
            Some(shift as i128)
        } else {
            None
        }
    }

    fn operand_int_info(op: &Operand, locals: &[izel_mir::LocalData]) -> Option<(u32, bool)> {
        let local = match op {
            Operand::Copy(l) | Operand::Move(l) => locals.get(l.0)?,
            Operand::Constant(_) => return None,
        };
        Some((local.int_bit_width()?, local.is_unsigned_integer()))
    }

    fn simplify_rvalue(
        rvalue: &Rvalue,
        bit_width: Option<u32>,
        is_unsigned: bool,
        locals: &[izel_mir::LocalData],
    ) -> Option<Rvalue> {
        let width = bit_width.and_then(std::num::NonZeroU32::new)?.get();
        let Rvalue::Binary(op, lhs, rhs) = rvalue else {
            return None;
        };
        let matches_dst_width = |op: &Operand| -> bool {
            match op {
                Operand::Constant(Constant::Int(v)) => {
                    if width >= 128 {
                        !is_unsigned || *v >= 0
                    } else if is_unsigned {
                        *v >= 0 && *v < (1i128 << width)
                    } else {
                        let bound = 1i128 << (width - 1);
                        *v >= -bound && *v < bound
                    }
                }
                _ => Self::operand_int_info(op, locals)
                    .map(|(w, u)| w == width && u == is_unsigned)
                    .unwrap_or(false),
            }
        };
        if Self::same_local(lhs, rhs) && matches_dst_width(lhs) {
            match op {
                BinOp::BitXor | BinOp::Sub => {
                    return Some(Rvalue::Use(Operand::Constant(Constant::Int(0))));
                }
                BinOp::BitAnd | BinOp::BitOr => {
                    return Some(Rvalue::Use(lhs.clone()));
                }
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
            | (BinOp::Mul, Operand::Constant(Constant::Int(1)), x)
                if matches_dst_width(x) =>
            {
                Some(Rvalue::Use(x.clone()))
            }
            (BinOp::Mul | BinOp::BitAnd, x, Operand::Constant(Constant::Int(0)))
            | (BinOp::Mul | BinOp::BitAnd, Operand::Constant(Constant::Int(0)), x)
                if !Self::is_move(x) && matches_dst_width(x) =>
            {
                Some(Rvalue::Use(Operand::Constant(Constant::Int(0))))
            }
            (BinOp::Rem, x, Operand::Constant(Constant::Int(1)))
                if !Self::is_move(x) && matches_dst_width(x) =>
            {
                Some(Rvalue::Use(Operand::Constant(Constant::Int(0))))
            }
            // Strength reduction: x * 2^k -> x << k (safe for signed and unsigned when x and c fit dst width and k < width)
            (BinOp::Mul, x, Operand::Constant(Constant::Int(c)))
            | (BinOp::Mul, Operand::Constant(Constant::Int(c)), x) => {
                let c_op = Operand::Constant(Constant::Int(*c));
                if Self::operand_int_info(x, locals) != Some((width, is_unsigned))
                    || !matches_dst_width(&c_op)
                {
                    return None;
                }
                Self::power_of_two_shift(*c, width).map(|shift| {
                    Rvalue::Binary(
                        BinOp::Shl,
                        x.clone(),
                        Operand::Constant(Constant::Int(shift)),
                    )
                })
            }
            // Unsigned-only strength reduction: x / 2^k -> x >> k (requires both dst and x unsigned of equal width)
            (BinOp::Div, x, Operand::Constant(Constant::Int(c))) if is_unsigned => {
                if Self::operand_int_info(x, locals) != Some((width, true)) {
                    return None;
                }
                Self::power_of_two_shift(*c, width).map(|shift| {
                    Rvalue::Binary(
                        BinOp::Shr,
                        x.clone(),
                        Operand::Constant(Constant::Int(shift)),
                    )
                })
            }
            // Unsigned-only strength reduction: x % 2^k -> x & (2^k - 1) (requires both dst and x unsigned of equal width)
            (BinOp::Rem, x, Operand::Constant(Constant::Int(c))) if is_unsigned => {
                if Self::operand_int_info(x, locals) != Some((width, true)) {
                    return None;
                }
                Self::power_of_two_shift(*c, width).map(|_| {
                    Rvalue::Binary(
                        BinOp::BitAnd,
                        x.clone(),
                        Operand::Constant(Constant::Int(*c - 1)),
                    )
                })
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
                    let local = locals.get(dst.0);
                    let bit_width = local.and_then(|l| l.int_bit_width());
                    let is_unsigned = local.map(|l| l.is_unsigned_integer()).unwrap_or(false);
                    if let Some(simplified) =
                        Self::simplify_rvalue(rvalue, bit_width, is_unsigned, locals)
                    {
                        *rvalue = simplified;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0291_tests {
    use super::*;

    #[test]
    fn test_v0291_algebraic_edge_branches() {
        use izel_mir::{Local, LocalData, MirBody};
        use izel_typeck::type_system::{PrimType, Type};

        assert_eq!(AlgebraicSimplifyPass::power_of_two_shift(3, 64), None);
        assert_eq!(AlgebraicSimplifyPass::power_of_two_shift(1, 64), None);
        assert_eq!(
            AlgebraicSimplifyPass::power_of_two_shift(1i128 << 64, 64),
            None
        );

        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "x".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        let x = Local(0);
        assert_eq!(
            AlgebraicSimplifyPass::operand_int_info(
                &Operand::Constant(Constant::Int(5)),
                &body.locals
            ),
            None
        );
        let rv = Rvalue::Binary(BinOp::Add, Operand::Copy(x), Operand::Copy(x));
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&rv, Some(64), false, &body.locals).is_none()
        );
        // Out-of-bounds local in operand_int_info
        assert_eq!(
            AlgebraicSimplifyPass::operand_int_info(&Operand::Copy(Local(99)), &body.locals),
            None
        );
        // Non-integer local in operand_int_info
        body.locals.push(LocalData {
            name: "flag".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        assert_eq!(
            AlgebraicSimplifyPass::operand_int_info(&Operand::Copy(Local(1)), &body.locals),
            None
        );
        // Constant * 2 hits operand_int_info None in Mul strength-reduction arm
        let rv_const_mul = Rvalue::Binary(
            BinOp::Mul,
            Operand::Constant(Constant::Int(3)),
            Operand::Constant(Constant::Int(2)),
        );
        assert!(AlgebraicSimplifyPass::simplify_rvalue(
            &rv_const_mul,
            Some(64),
            false,
            &body.locals
        )
        .is_none());
    }

    #[test]
    fn test_w11d_algebraic_oob_local_operand_int_info() {
        let mut body = MirBody::new();
        assert!(AlgebraicSimplifyPass::operand_int_info(
            &Operand::Copy(izel_mir::Local(999)),
            &body.locals
        )
        .is_none());
        body.locals.push(izel_mir::LocalData {
            name: "x".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        assert_eq!(
            AlgebraicSimplifyPass::operand_int_info(
                &Operand::Copy(izel_mir::Local(0)),
                &body.locals
            ),
            Some((32, false))
        );
    }

    #[test]
    fn test_v0590_algebraic_width_mismatch_not_folded() {
        use izel_mir::Local;
        let locals = vec![izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "x".into(),
        }];
        // dst is 64-bit, operand is 32-bit -> must NOT fold x & x or x + 0
        let same_and = Rvalue::Binary(
            BinOp::BitAnd,
            Operand::Copy(Local(0)),
            Operand::Copy(Local(0)),
        );
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&same_and, Some(64), false, &locals).is_none()
        );
        let add_zero = Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(0)),
        );
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&add_zero, Some(64), false, &locals).is_none()
        );
        // constant + 0 matches any dst width
        let const_add = Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(5)),
            Operand::Constant(Constant::Int(0)),
        );
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&const_add, Some(64), false, &locals).is_some()
        );
        // OOB local does not fold
        let oob_add = Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(Local(99)),
            Operand::Constant(Constant::Int(0)),
        );
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&oob_add, Some(64), false, &locals).is_none()
        );
        // Matching dst width (32-bit) folds both same-local & and identity + 0
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&same_and, Some(32), false, &locals).is_some()
        );
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&add_zero, Some(32), false, &locals).is_some()
        );
    }

    #[test]
    fn test_v0700_algebraic_const_range_checks() {
        let rv_300 = Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(300)),
            Operand::Constant(Constant::Int(0)),
        );
        let rv_neg = Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(-1)),
            Operand::Constant(Constant::Int(0)),
        );
        let rv_ok = Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(42)),
            Operand::Constant(Constant::Int(0)),
        );
        let rv_under = Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(-129)),
            Operand::Constant(Constant::Int(0)),
        );
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_300, Some(8), false, &[]).is_none());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_under, Some(8), false, &[]).is_none());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_ok, Some(8), false, &[]).is_some());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_neg, Some(8), true, &[]).is_none());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_300, Some(8), true, &[]).is_none());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_ok, Some(8), true, &[]).is_some());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_neg, Some(128), false, &[]).is_some());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_neg, Some(128), true, &[]).is_none());
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_ok, Some(128), true, &[]).is_some());
    }

    #[test]
    fn test_v0710_matches_dst_width_rejects_mismatched_signedness() {
        let locals = vec![
            izel_mir::LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: "s".to_string(),
            },
            izel_mir::LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
                name: "u".to_string(),
            },
        ];
        let rv_signed_var = Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(izel_mir::Local(0)),
            Operand::Constant(Constant::Int(0)),
        );
        // Destination is unsigned 64-bit, operand is signed 64-bit -> must reject
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&rv_signed_var, Some(64), true, &locals)
                .is_none()
        );
        // Destination is signed 64-bit, operand is signed 64-bit -> simplifies
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&rv_signed_var, Some(64), false, &locals)
                .is_some()
        );
    }

    #[test]
    fn test_v0720_algebraic_zero_width_and_mul_signedness() {
        let locals = vec![izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "s".to_string(),
        }];
        let rv_mul = Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(izel_mir::Local(0)),
            Operand::Constant(Constant::Int(4)),
        );
        // Signed operand multiplied by 4 into unsigned destination -> must NOT strength-reduce
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_mul, Some(64), true, &locals).is_none());
        // Signed operand multiplied by 4 into signed destination -> simplifies to << 2
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&rv_mul, Some(64), false, &locals).is_some()
        );
        // Zero bit_width guard
        assert!(AlgebraicSimplifyPass::simplify_rvalue(&rv_mul, Some(0), false, &locals).is_none());
    }

    #[test]
    fn v0730_mul_strength_reduction_checks_constant_width() {
        let locals = vec![izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "s".to_string(),
        }];
        let rv_overflow = Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(izel_mir::Local(0)),
            Operand::Constant(Constant::Int(1i128 << 63)),
        );
        // 1 << 63 does not fit in signed i64 -> must NOT strength-reduce
        assert!(
            AlgebraicSimplifyPass::simplify_rvalue(&rv_overflow, Some(64), false, &locals)
                .is_none()
        );
    }
}
