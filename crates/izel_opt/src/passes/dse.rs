use std::collections::HashSet;

use izel_mir::{BinOp, Instruction, Local, MirBody, Operand, Rvalue, UnOp};

use crate::pass::Pass;

/// Sound intra-block MIR Dead Store Elimination (DSE) pass.
///
/// Walks each basic block backward and removes pure `Instruction::Assign(dst, rv)`
/// statements whose destination local is unconditionally overwritten (or killed by
/// `StorageDead`) later in the same block before any intervening read:
/// - Locals whose address is taken anywhere via `Rvalue::Ref` are excluded.
/// - Potentially trapping rvalues (`UnOp::Neg`, `BinOp::Div`, `BinOp::Rem`,
///   `BinOp::Shl`, `BinOp::Shr`) and ownership-moving operands (`Operand::Move`)
///   are never eliminated.
/// - `ZoneEnter` / `ZoneExit` act as conservative barriers.
pub struct DsePass;

impl DsePass {
    fn collect_addr_taken(body: &MirBody) -> HashSet<Local> {
        let mut taken = HashSet::new();
        for bid in body.blocks.node_indices() {
            for inst in &body.blocks[bid].instructions {
                if let Instruction::Assign(_, Rvalue::Ref(local, _)) = inst {
                    taken.insert(*local);
                }
            }
        }
        taken
    }

    fn operand_is_pure(op: &Operand) -> bool {
        !matches!(op, Operand::Move(_))
    }

    fn rvalue_is_pure(rv: &Rvalue, dest_bits: i128) -> bool {
        match rv {
            Rvalue::Use(op) => Self::operand_is_pure(op),
            Rvalue::Unary(op, operand) => {
                !matches!(op, UnOp::Neg) && Self::operand_is_pure(operand)
            }
            Rvalue::Binary(op, lhs, rhs) => {
                let op_pure = match op {
                    BinOp::Div | BinOp::Rem => false,
                    BinOp::Shl | BinOp::Shr => matches!(
                        rhs,
                        Operand::Constant(izel_mir::Constant::Int(s)) if (0..dest_bits).contains(s)
                    ),
                    _ => true,
                };
                op_pure && Self::operand_is_pure(lhs) && Self::operand_is_pure(rhs)
            }
            Rvalue::Cast(op, _) => Self::operand_is_pure(op),
            Rvalue::Array(ops) => ops.iter().all(Self::operand_is_pure),
            Rvalue::Ref(_, _) => true,
        }
    }

    fn mark_operand_read(op: &Operand, overwritten: &mut HashSet<Local>) {
        if let Operand::Copy(local) | Operand::Move(local) = op {
            overwritten.remove(local);
        }
    }

    fn mark_rvalue_reads(rv: &Rvalue, overwritten: &mut HashSet<Local>) {
        match rv {
            Rvalue::Use(op) | Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                Self::mark_operand_read(op, overwritten)
            }
            Rvalue::Array(ops) => {
                for op in ops {
                    Self::mark_operand_read(op, overwritten);
                }
            }
            Rvalue::Binary(_, lhs, rhs) => {
                Self::mark_operand_read(lhs, overwritten);
                Self::mark_operand_read(rhs, overwritten);
            }
            Rvalue::Ref(local, _) => {
                overwritten.remove(local);
            }
        }
    }
}

impl Pass<MirBody> for DsePass {
    fn name(&self) -> &'static str {
        "dse"
    }

    fn run(&self, body: &mut MirBody) -> bool {
        let addr_taken = Self::collect_addr_taken(body);
        let mut changed = false;

        let bids: Vec<_> = body.blocks.node_indices().collect();
        for bid in bids {
            let insts = &body.blocks[bid].instructions;
            let mut overwritten: HashSet<Local> = HashSet::new();
            let mut keep = vec![true; insts.len()];

            for idx in (0..insts.len()).rev() {
                match &insts[idx] {
                    Instruction::Assign(dst, rv) => {
                        let dest_bits = body
                            .locals
                            .get(dst.0)
                            .and_then(|ld| ld.int_bit_width())
                            .unwrap_or(32) as i128;
                        if overwritten.contains(dst) && Self::rvalue_is_pure(rv, dest_bits) {
                            keep[idx] = false;
                            changed = true;
                        } else {
                            if !addr_taken.contains(dst) {
                                overwritten.insert(*dst);
                            }
                            Self::mark_rvalue_reads(rv, &mut overwritten);
                        }
                    }
                    Instruction::Call(dst, _, args) => {
                        if let Some(d) = dst {
                            if !addr_taken.contains(d) {
                                overwritten.insert(*d);
                            }
                        }
                        for arg in args {
                            Self::mark_operand_read(arg, &mut overwritten);
                        }
                    }
                    Instruction::Phi(dst, incoming) => {
                        overwritten.remove(dst);
                        for (_, src) in incoming {
                            overwritten.remove(src);
                        }
                    }
                    Instruction::Assert(op, _) => {
                        Self::mark_operand_read(op, &mut overwritten);
                    }
                    Instruction::StorageDead(local) => {
                        if !addr_taken.contains(local) {
                            overwritten.insert(*local);
                        }
                    }
                    Instruction::StorageLive(local) => {
                        overwritten.remove(local);
                    }
                    Instruction::ZoneEnter(_) | Instruction::ZoneExit(_) => {
                        overwritten.clear();
                    }
                }
            }

            for idx in (0..keep.len()).rev() {
                if !keep[idx] {
                    body.remove_instruction(bid, idx);
                }
            }
        }

        changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_mir::{Constant, LocalData, Terminator};
    use izel_typeck::type_system::{PrimType, Type};

    fn make_body(num_locals: usize, instructions: Vec<Instruction>, term: Terminator) -> MirBody {
        let mut body = MirBody::new();
        let entry = body.entry;
        body.locals.clear();
        for i in 0..num_locals {
            body.locals.push(LocalData {
                name: format!("l{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        body.blocks[entry].instructions = instructions;
        body.blocks[entry].terminator = Some(term);
        body
    }

    #[test]
    fn eliminates_overwritten_pure_store() {
        let mut body = make_body(
            2,
            vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(10)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(20)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        let pass = DsePass;
        assert_eq!(pass.name(), "dse");
        assert!(pass.run(&mut body));
        assert_eq!(body.blocks[body.entry].instructions.len(), 1);
        assert!(matches!(
            body.blocks[body.entry].instructions[0],
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(20))))
        ));
    }

    #[test]
    fn preserves_store_read_before_overwrite() {
        let mut body = make_body(
            3,
            vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(10)))),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(1)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        assert!(!DsePass.run(&mut body));
        assert_eq!(body.blocks[body.entry].instructions.len(), 2);
    }

    #[test]
    fn preserves_address_taken_and_trapping_and_move_stores() {
        let mut body = make_body(
            4,
            vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Constant(Constant::Int(10)),
                        Operand::Copy(Local(1)),
                    ),
                ),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Move(Local(2)))),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(99)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(3)))),
        );
        assert!(!DsePass.run(&mut body));
        assert_eq!(body.blocks[body.entry].instructions.len(), 6);
    }

    #[test]
    fn handles_call_storage_dead_assert_and_zone_barriers() {
        let mut body = make_body(
            4,
            vec![
                // Dead store before Call overwrite (not passed as arg)
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(Some(Local(1)), "compute".into(), vec![]),
                // Live store before Call that reads Local(1)
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Call(
                    Some(Local(1)),
                    "use_it".into(),
                    vec![Operand::Copy(Local(1))],
                ),
                // Dead store before StorageDead
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::StorageDead(Local(2)),
                // Store preserved across ZoneExit barrier
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(3)))),
                Instruction::ZoneExit("z".into()),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(4)))),
                Instruction::Assert(Operand::Copy(Local(3)), "ok".into()),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        assert!(DsePass.run(&mut body));
        // Removed: initial Local(1)=1 and Local(2)=7 -> 8 instructions remain
        assert_eq!(body.blocks[body.entry].instructions.len(), 8);
    }

    #[test]
    fn test_v0291_dse_all_instruction_and_rvalue_branches() {
        use izel_mir::{LocalData, MirBody, Terminator};
        use izel_typeck::type_system::{PrimType, Type};

        let mut body = MirBody::new();
        for n in ["a", "b", "c"] {
            body.locals.push(LocalData {
                name: n.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let (a, b, c) = (Local(0), Local(1), Local(2));
        let bb = body.entry;
        body.blocks[bb].instructions.push(Instruction::Assign(
            a,
            Rvalue::Binary(BinOp::Div, Operand::Copy(b), Operand::Copy(c)),
        ));
        body.blocks[bb]
            .instructions
            .push(Instruction::Assign(a, Rvalue::Ref(b, false)));
        body.blocks[bb].instructions.push(Instruction::Call(
            Some(a),
            "f".to_string(),
            vec![Operand::Copy(c)],
        ));
        body.blocks[bb]
            .instructions
            .push(Instruction::Phi(c, vec![(bb, b)]));
        body.blocks[bb]
            .instructions
            .push(Instruction::StorageDead(a));
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(c))));

        let pass = DsePass;
        let _ = pass.run(&mut body);
    }

    #[test]
    fn test_v0292_dse_pure_binop_and_addr_taken() {
        use izel_mir::{LocalData, MirBody, Terminator};
        use izel_typeck::type_system::{PrimType, Type};

        let mut body = MirBody::new();
        for n in ["a", "b", "c", "r"] {
            body.locals.push(LocalData {
                name: n.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let (a, b, c, r) = (Local(0), Local(1), Local(2), Local(3));
        let bb = body.entry;
        // Dead pure Add store (hits lines 40-41)
        body.blocks[bb].instructions.push(Instruction::Assign(
            a,
            Rvalue::Binary(BinOp::Add, Operand::Copy(b), Operand::Copy(c)),
        ));
        body.blocks[bb].instructions.push(Instruction::Assign(
            a,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        // Address-taken local `b` in Call dst & StorageDead (hits lines 102, 120)
        body.blocks[bb]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(b, true)));
        body.blocks[bb]
            .instructions
            .push(Instruction::Call(Some(b), "f".to_string(), vec![]));
        body.blocks[bb]
            .instructions
            .push(Instruction::StorageDead(b));
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(a))));

        let pass = DsePass;
        assert!(pass.run(&mut body));
    }

    #[test]
    fn test_v0302_dse_impure_lhs_and_addr_taken_overwrite() {
        let mut body = MirBody::new();
        for name in ["a", "b", "r"] {
            body.locals.push(LocalData {
                name: name.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let (a, b, r) = (Local(0), Local(1), Local(2));
        let bb = body.entry;
        // Impure Move on lhs of Binary Add is preserved even when overwritten
        body.blocks[bb].instructions = vec![
            Instruction::Assign(
                a,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Move(b),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            // Address-taken local b overwritten twice (hits !addr_taken.contains(dst) == false)
            Instruction::Assign(r, Rvalue::Ref(b, true)),
            Instruction::Assign(b, Rvalue::Use(Operand::Constant(Constant::Int(10)))),
            Instruction::Assign(b, Rvalue::Use(Operand::Constant(Constant::Int(20)))),
        ];
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(a))));
        assert!(!DsePass.run(&mut body));
    }

    #[test]
    fn wave10_dse_storage_live_clears_overwritten() {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        let a = Local(0);
        let bb = body.entry;
        body.blocks[bb].instructions = vec![
            Instruction::StorageLive(a),
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::StorageDead(a),
        ];
        body.blocks[bb].terminator = Some(Terminator::Return(None));
        assert!(DsePass.run(&mut body));
    }

    #[test]
    fn test_v0550_preserves_potentially_trapping_neg_shl_shr_and_eliminates_pure_not() {
        let mut body = make_body(
            3,
            vec![
                Instruction::Assign(Local(1), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(0)))),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(BinOp::Shl, Operand::Copy(Local(0)), Operand::Copy(Local(2))),
                ),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(BinOp::Shr, Operand::Copy(Local(0)), Operand::Copy(Local(2))),
                ),
                Instruction::Assign(Local(1), Rvalue::Unary(UnOp::Not, Operand::Copy(Local(0)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        assert!(DsePass.run(&mut body));
        assert_eq!(body.blocks[body.entry].instructions.len(), 4);
    }

    #[test]
    fn test_v0960_dse_pure_cast_and_array() {
        let mut body = make_body(
            2,
            vec![
                Instruction::Assign(
                    Local(1),
                    Rvalue::Cast(
                        Operand::Copy(Local(0)),
                        izel_typeck::type_system::Type::Prim(
                            izel_typeck::type_system::PrimType::I32,
                        ),
                    ),
                ),
                Instruction::Assign(Local(1), Rvalue::Array(vec![Operand::Copy(Local(0))])),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        assert!(DsePass.run(&mut body));
        assert_eq!(body.blocks[body.entry].instructions.len(), 1);
    }
    #[test]
    fn test_v0111_dse_constant_shift_purity() {
        let mut body = make_body(
            2,
            vec![
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(13)),
                    ),
                ),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shr,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(64)),
                    ),
                ),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        assert!(DsePass.run(&mut body));
        // First dead Shl(13) is pure and removed; Shr(64) may trap and is kept along with final assign.
        assert_eq!(body.blocks[body.entry].instructions.len(), 2);
    }
    #[test]
    fn test_v01140_dse_preserves_instr_spans() {
        let mut body = make_body(
            2,
            vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            ],
            Terminator::Return(Some(Operand::Copy(Local(1)))),
        );
        let bb = body.entry;
        body.instr_spans.insert((bb, 0), 10);
        body.instr_spans.insert((bb, 1), 20);

        assert!(DsePass.run(&mut body));
        assert_eq!(body.blocks[bb].instructions.len(), 1);
        assert_eq!(body.instr_spans.get(&(bb, 0)), Some(&20));
        assert_eq!(body.instr_spans.get(&(bb, 1)), None);
    }
}
