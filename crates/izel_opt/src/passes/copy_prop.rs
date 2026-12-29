use std::collections::{HashMap, HashSet};

use izel_mir::{Instruction, Local, MirBody, Operand, Rvalue, Terminator};

use crate::pass::Pass;

/// Intra-block MIR copy propagation pass.
///
/// Tracks live `dst = Copy(src)` aliases within each basic block and rewrites
/// subsequent `Operand::Copy(dst)` uses to `Operand::Copy(root)` while strictly
/// preserving SSA/mutation semantics:
/// - Locals whose address is taken anywhere via `Rvalue::Ref` are excluded.
/// - Only same-typed copies are propagated (preserving implicit width casts).
/// - Any write (`Assign`, `Phi`, `Call` result, `StorageLive`, `StorageDead`,
///   or `Move` source) invalidates both the local and every alias pointing to it.
/// - `Operand::Move` and `Rvalue::Ref` operands are never rewritten.
pub struct CopyPropPass;

impl CopyPropPass {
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

    fn same_type(body: &MirBody, a: Local, b: Local) -> bool {
        match (body.locals.get(a.0), body.locals.get(b.0)) {
            (Some(da), Some(db)) => da.ty == db.ty,
            _ => false,
        }
    }

    fn invalidate(copies: &mut HashMap<Local, Local>, local: Local) {
        copies.remove(&local);
        copies.retain(|_, root| *root != local);
    }

    fn rewrite_operand(op: &mut Operand, copies: &HashMap<Local, Local>) -> bool {
        if let Operand::Copy(local) = op {
            if let Some(&root) = copies.get(local) {
                *local = root;
                return true;
            }
        }
        false
    }

    fn invalidate_if_move(op: &Operand, copies: &mut HashMap<Local, Local>) {
        if let Operand::Move(src) = op {
            Self::invalidate(copies, *src);
        }
    }
}

impl Pass<MirBody> for CopyPropPass {
    fn name(&self) -> &'static str {
        "copy_prop"
    }

    fn run(&self, body: &mut MirBody) -> bool {
        let addr_taken = Self::collect_addr_taken(body);
        let mut changed = false;

        let bids: Vec<_> = body.blocks.node_indices().collect();
        for bid in bids {
            let mut copies: HashMap<Local, Local> = HashMap::new();
            let mut insts = std::mem::take(&mut body.blocks[bid].instructions);

            for inst in &mut insts {
                match inst {
                    Instruction::Assign(dst, rvalue) => {
                        let dst = *dst;
                        match rvalue {
                            Rvalue::Use(op) => {
                                changed |= Self::rewrite_operand(op, &copies);
                                match *op {
                                    Operand::Copy(src) => {
                                        let root = copies.get(&src).copied().unwrap_or(src);
                                        Self::invalidate(&mut copies, dst);
                                        if dst != root
                                            && !addr_taken.contains(&dst)
                                            && !addr_taken.contains(&root)
                                            && Self::same_type(body, dst, root)
                                        {
                                            copies.insert(dst, root);
                                        }
                                    }
                                    Operand::Move(src) => {
                                        Self::invalidate(&mut copies, dst);
                                        Self::invalidate(&mut copies, src);
                                    }
                                    Operand::Constant(_) => {
                                        Self::invalidate(&mut copies, dst);
                                    }
                                }
                            }
                            Rvalue::Binary(_, lhs, rhs) => {
                                changed |= Self::rewrite_operand(lhs, &copies);
                                Self::invalidate_if_move(lhs, &mut copies);
                                changed |= Self::rewrite_operand(rhs, &copies);
                                Self::invalidate_if_move(rhs, &mut copies);
                                Self::invalidate(&mut copies, dst);
                            }
                            Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                                changed |= Self::rewrite_operand(op, &copies);
                                Self::invalidate_if_move(op, &mut copies);
                                Self::invalidate(&mut copies, dst);
                            }
                            Rvalue::Array(ops) => {
                                for op in ops {
                                    changed |= Self::rewrite_operand(op, &copies);
                                    Self::invalidate_if_move(op, &mut copies);
                                }
                                Self::invalidate(&mut copies, dst);
                            }
                            Rvalue::Ref(_, _) => {
                                Self::invalidate(&mut copies, dst);
                            }
                        }
                    }
                    Instruction::Phi(dst, _) => {
                        Self::invalidate(&mut copies, *dst);
                    }
                    Instruction::Call(ret, _, args) => {
                        for arg in args.iter_mut() {
                            changed |= Self::rewrite_operand(arg, &copies);
                            Self::invalidate_if_move(arg, &mut copies);
                        }
                        if let Some(dst) = ret {
                            Self::invalidate(&mut copies, *dst);
                        }
                    }
                    Instruction::Assert(cond, _) => {
                        changed |= Self::rewrite_operand(cond, &copies);
                        Self::invalidate_if_move(cond, &mut copies);
                    }
                    Instruction::StorageLive(l) | Instruction::StorageDead(l) => {
                        Self::invalidate(&mut copies, *l);
                    }
                    Instruction::ZoneEnter(_) => {}
                    Instruction::ZoneExit(_) => {
                        copies.clear();
                    }
                }
            }

            body.blocks[bid].instructions = insts;

            if let Some(term) = &mut body.blocks[bid].terminator {
                match term {
                    Terminator::Return(Some(op)) => {
                        changed |= Self::rewrite_operand(op, &copies);
                    }
                    Terminator::SwitchInt(op, _, _) => {
                        changed |= Self::rewrite_operand(op, &copies);
                    }
                    Terminator::Return(None) | Terminator::Goto(_) | Terminator::Abort => {}
                }
            }
        }

        changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::CopyPropPass;
    use crate::pass::Pass;
    use izel_mir::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator, UnOp,
    };
    use izel_typeck::type_system::{PrimType, Type};

    fn add_local(body: &mut MirBody, name: &str, ty: Type) -> Local {
        let id = Local(body.locals.len());
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    }

    #[test]
    fn propagates_transitive_copy_chains_into_exprs_calls_asserts_and_terminators() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let c = add_local(&mut body, "c", Type::Prim(PrimType::I32));
        let d = add_local(&mut body, "d", Type::Prim(PrimType::I32));
        let e = add_local(&mut body, "e", Type::Prim(PrimType::I32));
        let cond = add_local(&mut body, "cond", Type::Prim(PrimType::Bool));
        let cond_copy = add_local(&mut body, "cond_copy", Type::Prim(PrimType::Bool));

        body.blocks[entry].instructions.extend([
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(c, Rvalue::Use(Operand::Copy(b))),
            Instruction::Assign(
                d,
                Rvalue::Binary(BinOp::Add, Operand::Copy(c), Operand::Copy(b)),
            ),
            Instruction::Assign(e, Rvalue::Unary(UnOp::Neg, Operand::Copy(c))),
            Instruction::Call(None, "sink".to_string(), vec![Operand::Copy(c)]),
            Instruction::Assign(cond_copy, Rvalue::Use(Operand::Copy(cond))),
            Instruction::Assert(Operand::Copy(cond_copy), "ok".to_string()),
        ]);
        body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(c))));

        assert!(CopyPropPass.run(&mut body));
        assert!(!CopyPropPass.run(&mut body));

        assert!(matches!(
            body.blocks[entry].instructions[2],
            Instruction::Assign(dst, Rvalue::Use(Operand::Copy(src))) if dst == c && src == a
        ));
        assert!(matches!(
            body.blocks[entry].instructions[3],
            Instruction::Assign(dst, Rvalue::Binary(BinOp::Add, Operand::Copy(l), Operand::Copy(r)))
                if dst == d && l == a && r == a
        ));
        assert!(matches!(
            body.blocks[entry].instructions[4],
            Instruction::Assign(dst, Rvalue::Unary(UnOp::Neg, Operand::Copy(src))) if dst == e && src == a
        ));
        assert!(matches!(
            &body.blocks[entry].instructions[5],
            Instruction::Call(None, name, args) if name == "sink" && args == &vec![Operand::Copy(a)]
        ));
        assert!(matches!(
            &body.blocks[entry].instructions[7],
            Instruction::Assert(Operand::Copy(src), msg) if *src == cond && msg == "ok"
        ));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Return(Some(Operand::Copy(l)))) if l == a
        ));
    }

    #[test]
    fn invalidates_aliases_on_source_or_dest_write_and_respects_ref_and_type_guards() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let wide = add_local(&mut body, "wide", Type::Prim(PrimType::I64));
        let taken = add_local(&mut body, "taken", Type::Prim(PrimType::I32));
        let taken_copy = add_local(&mut body, "taken_copy", Type::Prim(PrimType::I32));
        let ptr = add_local(&mut body, "ptr", Type::Prim(PrimType::I32));
        let out = add_local(&mut body, "out", Type::Prim(PrimType::I32));

        body.blocks[entry].instructions.extend([
            // b = Copy(a), then a is mutated -> b must NOT rewrite to a afterwards
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(99)))),
            Instruction::Assign(out, Rvalue::Use(Operand::Copy(b))),
            // Type mismatch: wide (i64) = Copy(a (i32)) must NOT propagate
            Instruction::Assign(wide, Rvalue::Use(Operand::Copy(a))),
            Instruction::Call(None, "sink64".to_string(), vec![Operand::Copy(wide)]),
            // Address-taken guard: &mut taken blocks propagation
            Instruction::Assign(ptr, Rvalue::Ref(taken, true)),
            Instruction::Assign(taken_copy, Rvalue::Use(Operand::Copy(taken))),
            Instruction::Call(
                None,
                "sink_ref".to_string(),
                vec![Operand::Copy(taken_copy)],
            ),
            // Move invalidates source and is not rewritten
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(out, Rvalue::Use(Operand::Move(a))),
            Instruction::Call(None, "after_move".to_string(), vec![Operand::Copy(b)]),
        ]);
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(b),
            vec![(1, entry)],
            entry,
        ));

        // Only `out = Copy(b)` -> stays `b`; `wide` stays `wide`; `taken_copy` stays `taken_copy`;
        // after `Move(a)`, `b` stays `b`. So nothing changes!
        assert!(!CopyPropPass.run(&mut body));
    }

    #[test]
    fn invalidates_on_phi_call_storage_and_zone_exit_and_rewrites_switch_int() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let c = add_local(&mut body, "c", Type::Prim(PrimType::I32));

        body.blocks[entry].instructions.extend([
            Instruction::Phi(a, vec![(entry, a)]),
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Call(Some(a), "recompute".to_string(), vec![]),
            // After Call(Some(a), ...), b -> a is invalidated so Copy(b) must stay b.
            Instruction::Assign(c, Rvalue::Use(Operand::Copy(b))),
            Instruction::StorageDead(b),
            // After StorageDead(b), c -> b is invalidated so Copy(c) must stay c.
            Instruction::Call(
                None,
                "after_storage_dead".to_string(),
                vec![Operand::Copy(c)],
            ),
            Instruction::Assign(c, Rvalue::Use(Operand::Copy(a))),
            Instruction::ZoneEnter("z".to_string()),
            Instruction::ZoneExit("z".to_string()),
            // After ZoneExit, c -> a is cleared so Copy(c) must stay c.
            Instruction::Call(None, "after_zone_exit".to_string(), vec![Operand::Copy(c)]),
            Instruction::Assign(c, Rvalue::Use(Operand::Copy(a))),
        ]);
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(c),
            vec![(0, entry)],
            entry,
        ));

        assert!(CopyPropPass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].instructions[3],
            Instruction::Assign(dst, Rvalue::Use(Operand::Copy(src))) if dst == c && src == b
        ));
        assert!(matches!(
            &body.blocks[entry].instructions[5],
            Instruction::Call(None, name, args)
                if name == "after_storage_dead" && args == &vec![Operand::Copy(c)]
        ));
        assert!(matches!(
            &body.blocks[entry].instructions[9],
            Instruction::Call(None, name, args)
                if name == "after_zone_exit" && args == &vec![Operand::Copy(c)]
        ));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::SwitchInt(Operand::Copy(l), _, _)) if l == a
        ));
    }

    #[test]
    fn invalidates_on_move_in_binary_unary_call_and_assert_and_handles_missing_local() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let out = add_local(&mut body, "out", Type::Prim(PrimType::I32));
        let cond = add_local(&mut body, "cond", Type::Prim(PrimType::Bool));
        let cond_copy = add_local(&mut body, "cond_copy", Type::Prim(PrimType::Bool));
        let missing = Local(999);

        body.blocks[entry].instructions.extend([
            // Move in Call invalidates earlier alias even within the same argument list
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Call(
                None,
                "consume_pair".to_string(),
                vec![Operand::Move(a), Operand::Copy(b)],
            ),
            // Move in Binary invalidates alias before RHS and subsequent uses
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(
                out,
                Rvalue::Binary(BinOp::Add, Operand::Move(a), Operand::Copy(b)),
            ),
            // Move in Unary invalidates alias for subsequent uses
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(out, Rvalue::Unary(UnOp::Neg, Operand::Move(a))),
            Instruction::Call(None, "after_unary_move".to_string(), vec![Operand::Copy(b)]),
            // Move in Assert invalidates alias for subsequent uses
            Instruction::Assign(cond_copy, Rvalue::Use(Operand::Copy(cond))),
            Instruction::Assert(Operand::Move(cond), "moved".to_string()),
            Instruction::Call(
                None,
                "after_assert_move".to_string(),
                vec![Operand::Copy(cond_copy)],
            ),
            // Out-of-bounds local ID hits same_type `_ => false` guard safely
            Instruction::Assign(missing, Rvalue::Use(Operand::Copy(a))),
            Instruction::Call(
                None,
                "after_missing".to_string(),
                vec![Operand::Copy(missing)],
            ),
        ]);

        assert!(!CopyPropPass.run(&mut body));
    }

    #[test]
    fn test_v0291_copy_prop_rewrite_operand_branch() {
        let mut map = std::collections::HashMap::new();
        map.insert(Local(1), Local(0));
        let mut op = Operand::Copy(Local(1));
        assert!(CopyPropPass::rewrite_operand(&mut op, &map));
        assert_eq!(op, Operand::Copy(Local(0)));
        assert!(!CopyPropPass::rewrite_operand(&mut op, &map));
    }

    #[test]
    fn test_v0302_copy_prop_addr_taken_dst_not_tracked() {
        let mut body = MirBody::new();
        for (name, ty) in [
            ("src", Type::Prim(PrimType::I64)),
            ("dst", Type::Prim(PrimType::I64)),
            (
                "ptr",
                Type::Pointer(
                    Box::new(Type::Prim(PrimType::I64)),
                    false,
                    izel_typeck::type_system::Lifetime::Static,
                ),
            ),
        ] {
            body.locals.push(LocalData {
                name: name.to_string(),
                ty,
            });
        }
        let bb = body.entry;
        body.blocks[bb].instructions = vec![
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        ];
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!CopyPropPass.run(&mut body));
    }

    #[test]
    fn test_v0960_copy_prop_rvalue_array() {
        let mut body = MirBody::new();
        body.arg_count = 1;
        for (name, ty) in [
            ("a", Type::Prim(PrimType::I64)),
            ("b", Type::Prim(PrimType::I64)),
            ("arr", Type::Slice(Box::new(Type::Prim(PrimType::I64)))),
        ] {
            body.locals.push(LocalData {
                name: name.to_string(),
                ty,
            });
        }
        let bb = body.entry;
        body.blocks[bb].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(Local(2), Rvalue::Array(vec![Operand::Copy(Local(1))])),
        ];
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(CopyPropPass.run(&mut body));
    }
}
