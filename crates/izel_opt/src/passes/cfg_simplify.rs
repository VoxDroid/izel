use std::collections::{HashMap, HashSet};

use izel_mir::{BlockId, ControlFlow, Instruction, MirBody, Terminator};

use crate::pass::Pass;

/// Control-flow graph simplification pass:
/// 1. Collapses `SwitchInt` terminators whose arms all target the same block into `Goto`.
/// 2. Threads jumps through empty acyclic unconditional forwarding blocks (`Phi`-safe).
/// 3. Merges single-predecessor `Goto` fallthrough blocks (`A -> Goto(B)`).
pub struct CfgSimplifyPass;

impl CfgSimplifyPass {
    fn sync_outgoing_edges(body: &mut MirBody, bid: BlockId) {
        let neighbors: Vec<BlockId> = body.blocks.neighbors(bid).collect();
        for dst in neighbors {
            while let Some(edge) = body.blocks.find_edge(bid, dst) {
                body.blocks.remove_edge(edge);
            }
        }

        let term = body.blocks[bid].terminator.clone();
        match term {
            Some(Terminator::Goto(target)) => {
                body.blocks
                    .add_edge(bid, target, ControlFlow::Unconditional);
            }
            Some(Terminator::SwitchInt(_, targets, otherwise)) => {
                let mut seen = HashSet::new();
                for (_, target) in targets {
                    if seen.insert(target) {
                        body.blocks
                            .add_edge(bid, target, ControlFlow::Conditional(true));
                    }
                }
                if seen.insert(otherwise) {
                    body.blocks
                        .add_edge(bid, otherwise, ControlFlow::Conditional(false));
                }
            }
            Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
        }
    }

    fn compute_predecessors(body: &MirBody) -> HashMap<BlockId, Vec<BlockId>> {
        let mut preds: HashMap<BlockId, Vec<BlockId>> = HashMap::new();
        for bid in body.blocks.node_indices() {
            let mut targets = Vec::new();
            match &body.blocks[bid].terminator {
                Some(Terminator::Goto(t)) => targets.push(*t),
                Some(Terminator::SwitchInt(_, arms, otherwise)) => {
                    for (_, t) in arms {
                        if !targets.contains(t) {
                            targets.push(*t);
                        }
                    }
                    if !targets.contains(otherwise) {
                        targets.push(*otherwise);
                    }
                }
                Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
            }
            for t in targets {
                preds.entry(t).or_default().push(bid);
            }
        }
        preds
    }

    fn block_has_phi(body: &MirBody, bid: BlockId) -> bool {
        body.blocks[bid]
            .instructions
            .iter()
            .any(|inst| matches!(inst, Instruction::Phi(_, _)))
    }

    fn rewrite_phi_pred(body: &mut MirBody, target: BlockId, old_pred: BlockId, new_pred: BlockId) {
        for inst in &mut body.blocks[target].instructions {
            if let Instruction::Phi(_, incoming) = inst {
                for (pred_bb, _) in incoming.iter_mut() {
                    if *pred_bb == old_pred {
                        *pred_bb = new_pred;
                    }
                }
            }
        }
    }

    fn collapse_redundant_switches(body: &mut MirBody) -> bool {
        let mut changed = false;
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();
        for bid in bids {
            let collapse_to = match &body.blocks[bid].terminator {
                Some(Terminator::SwitchInt(_, targets, otherwise))
                    if targets.iter().all(|(_, t)| t == otherwise) =>
                {
                    Some(*otherwise)
                }
                _ => None,
            };
            if let Some(target) = collapse_to {
                body.blocks[bid].terminator = Some(Terminator::Goto(target));
                Self::sync_outgoing_edges(body, bid);
                changed = true;
            }
        }
        changed
    }

    /// Collects empty unconditional forwarding blocks (`mid -> Goto(dst)`), excluding `entry`,
    /// self-loops, and any block belonging to an empty forwarding cycle (`B1 -> B2 -> B1`).
    fn collect_acyclic_forwarders(body: &MirBody, bids: &[BlockId]) -> HashMap<BlockId, BlockId> {
        let mut raw: HashMap<BlockId, BlockId> = HashMap::new();
        for &bid in bids {
            if bid == body.entry || !body.blocks[bid].instructions.is_empty() {
                continue;
            }
            if let Some(Terminator::Goto(dst)) = body.blocks[bid].terminator {
                if dst != bid {
                    raw.insert(bid, dst);
                }
            }
        }
        let mut acyclic = HashMap::new();
        for (&start, &first_dst) in &raw {
            let mut visited = HashSet::new();
            visited.insert(start);
            let mut cur = first_dst;
            let mut has_cycle = false;
            while let Some(&next) = raw.get(&cur) {
                if !visited.insert(cur) {
                    has_cycle = true;
                    break;
                }
                cur = next;
            }
            if !has_cycle {
                acyclic.insert(start, first_dst);
            }
        }
        acyclic
    }

    fn thread_empty_forwarders(body: &mut MirBody) -> bool {
        let preds = Self::compute_predecessors(body);
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();
        let forward_to = Self::collect_acyclic_forwarders(body, &bids);
        if forward_to.is_empty() {
            return false;
        }

        for bid in bids {
            // Determine safe single-step forwarding for edge `bid -> mid`.
            let can_thread = |mid: BlockId| -> Option<(BlockId, bool)> {
                let &dst = forward_to.get(&mid)?;
                if !Self::block_has_phi(body, dst) {
                    return Some((dst, false));
                }
                // `dst` has Phi nodes: safe only when `mid` has `bid` as its sole predecessor
                // and `bid` is not already a direct predecessor of `dst`.
                let mid_single_pred = preds.get(&mid).is_some_and(|p| p.len() == 1);
                let bid_already_pred_of_dst = preds.get(&dst).is_some_and(|p| p.contains(&bid));
                if mid_single_pred && !bid_already_pred_of_dst {
                    Some((dst, true))
                } else {
                    None
                }
            };

            let current_term = body.blocks[bid].terminator.clone();
            match current_term {
                Some(Terminator::Goto(mid)) => {
                    if let Some((dst, needs_phi_rewrite)) = can_thread(mid) {
                        body.blocks[bid].terminator = Some(Terminator::Goto(dst));
                        if needs_phi_rewrite {
                            Self::rewrite_phi_pred(body, dst, mid, bid);
                        }
                        if preds.get(&mid).is_some_and(|p| p.len() == 1 && p[0] == bid) {
                            body.blocks[mid].terminator = None;
                            Self::sync_outgoing_edges(body, mid);
                        }
                        Self::sync_outgoing_edges(body, bid);
                        return true;
                    }
                }
                Some(Terminator::SwitchInt(op, mut targets, mut otherwise)) => {
                    // Find the first threadable forwarder target among all arms + otherwise,
                    // then rewrite ALL occurrences of that `mid` atomically so `mid` cannot remain
                    // live on a sibling arm after its `Phi` predecessor is rewritten to `bid`.
                    let candidate = targets
                        .iter()
                        .map(|(_, t)| *t)
                        .chain(std::iter::once(otherwise))
                        .find_map(|mid| can_thread(mid).map(|(dst, phi)| (mid, dst, phi)));
                    if let Some((mid, dst, needs_phi_rewrite)) = candidate {
                        for (_, target) in &mut targets {
                            if *target == mid {
                                *target = dst;
                            }
                        }
                        if otherwise == mid {
                            otherwise = dst;
                        }
                        body.blocks[bid].terminator =
                            Some(Terminator::SwitchInt(op, targets, otherwise));
                        if needs_phi_rewrite {
                            Self::rewrite_phi_pred(body, dst, mid, bid);
                        }
                        if preds.get(&mid).is_some_and(|p| p.len() == 1 && p[0] == bid) {
                            body.blocks[mid].terminator = None;
                            Self::sync_outgoing_edges(body, mid);
                        }
                        Self::sync_outgoing_edges(body, bid);
                        return true;
                    }
                }
                Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
            }
        }
        false
    }

    fn merge_single_pred_blocks(body: &mut MirBody) -> bool {
        let preds = Self::compute_predecessors(body);
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();

        for a in bids {
            let b = match body.blocks[a].terminator {
                Some(Terminator::Goto(target)) if target != a && target != body.entry => target,
                _ => continue,
            };

            if !preds.get(&b).is_some_and(|p| p.len() == 1 && p[0] == a) {
                continue;
            }
            if Self::block_has_phi(body, b) {
                continue;
            }

            let b_insts = std::mem::take(&mut body.blocks[b].instructions);
            let b_term = body.blocks[b].terminator.take();
            body.blocks[a].instructions.extend(b_insts);
            body.blocks[a].terminator = b_term.clone();

            // Rewrite Phi predecessor references in all successors of `b` from `b` -> `a`.
            let mut succs = Vec::new();
            match &b_term {
                Some(Terminator::Goto(t)) => succs.push(*t),
                Some(Terminator::SwitchInt(_, arms, otherwise)) => {
                    for (_, t) in arms {
                        if !succs.contains(t) {
                            succs.push(*t);
                        }
                    }
                    if !succs.contains(otherwise) {
                        succs.push(*otherwise);
                    }
                }
                Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
            }
            for s in succs {
                Self::rewrite_phi_pred(body, s, b, a);
            }

            Self::sync_outgoing_edges(body, a);
            Self::sync_outgoing_edges(body, b);
            return true;
        }
        false
    }
}

impl Pass<MirBody> for CfgSimplifyPass {
    fn name(&self) -> &'static str {
        "cfg_simplify"
    }

    fn run(&self, body: &mut MirBody) -> bool {
        let mut any_changed = false;
        let max_iters = body.blocks.node_count().saturating_mul(4).max(8);
        for _ in 0..max_iters {
            let mut iter_changed = false;
            iter_changed |= Self::collapse_redundant_switches(body);
            iter_changed |= Self::thread_empty_forwarders(body);
            iter_changed |= Self::merge_single_pred_blocks(body);
            if !iter_changed {
                break;
            }
            any_changed = true;
        }
        any_changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_mir::{BasicBlock, Constant, Local, LocalData, Operand, Rvalue};
    use izel_typeck::type_system::{PrimType, Type};

    fn add_block(body: &mut MirBody) -> BlockId {
        body.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        })
    }

    fn add_local(body: &mut MirBody, name: &str, ty: Type) -> Local {
        let id = Local(body.locals.len());
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    }

    #[test]
    fn collapses_identical_switch_targets_to_goto() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let join = add_block(&mut body);
        let cond = add_local(&mut body, "c", Type::Prim(PrimType::Bool));

        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, join), (2, join)],
            join,
        ));
        body.blocks
            .add_edge(entry, join, ControlFlow::Conditional(true));
        body.blocks[join].terminator = Some(Terminator::Return(None));

        let changed = CfgSimplifyPass.run(&mut body);
        assert!(changed);
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Return(None))
        ));
    }

    #[test]
    fn threads_empty_forwarder_and_preserves_phi_edges_and_clears_orphan() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let mid_true = add_block(&mut body);
        let mid_false = add_block(&mut body);
        let join = add_block(&mut body);

        let cond = add_local(&mut body, "c", Type::Prim(PrimType::Bool));
        let v_a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let v_b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let res = add_local(&mut body, "r", Type::Prim(PrimType::I32));

        body.blocks[entry].instructions.push(Instruction::Assign(
            v_a,
            Rvalue::Use(Operand::Constant(Constant::Int(10))),
        ));
        body.blocks[entry].instructions.push(Instruction::Assign(
            v_b,
            Rvalue::Use(Operand::Constant(Constant::Int(20))),
        ));
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, mid_true)],
            mid_false,
        ));
        body.blocks
            .add_edge(entry, mid_true, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, mid_false, ControlFlow::Conditional(false));

        body.blocks[mid_true].terminator = Some(Terminator::Goto(join));
        body.blocks
            .add_edge(mid_true, join, ControlFlow::Unconditional);
        body.blocks[mid_false].terminator = Some(Terminator::Goto(join));
        body.blocks
            .add_edge(mid_false, join, ControlFlow::Unconditional);

        body.blocks[join].instructions.push(Instruction::Phi(
            res,
            vec![(mid_true, v_a), (mid_false, v_b)],
        ));
        body.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(res))));

        let changed = CfgSimplifyPass.run(&mut body);
        assert!(changed);
        // `mid_true` was threaded to `join` and orphaned cleanly (terminator & edges cleared).
        assert!(body.blocks[mid_true].terminator.is_none());
        assert_eq!(body.blocks.neighbors(mid_true).count(), 0);
        // Second arm stays via `mid_false` so Phi predecessors remain distinct.
        let Instruction::Phi(_, incoming) = &body.blocks[join].instructions[0] else {
            panic!("expected Phi in join block");
        };
        assert_eq!(incoming, &vec![(entry, v_a), (mid_false, v_b)]);
    }

    #[test]
    fn threads_multi_arm_switch_to_same_forwarder_atomically() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let mid = add_block(&mut body);
        let alt = add_block(&mut body);
        let join = add_block(&mut body);

        let cond = add_local(&mut body, "c", Type::Prim(PrimType::I32));
        let v_a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let v_b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let res = add_local(&mut body, "r", Type::Prim(PrimType::I32));

        // Multiple arms (1, 2) target `mid`, while otherwise targets `alt` (non-empty).
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, mid), (2, mid)],
            alt,
        ));
        body.blocks
            .add_edge(entry, mid, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, alt, ControlFlow::Conditional(false));

        body.blocks[mid].terminator = Some(Terminator::Goto(join));
        body.blocks.add_edge(mid, join, ControlFlow::Unconditional);

        body.blocks[alt].instructions.push(Instruction::Assign(
            v_b,
            Rvalue::Use(Operand::Constant(Constant::Int(99))),
        ));
        body.blocks[alt].terminator = Some(Terminator::Goto(join));
        body.blocks.add_edge(alt, join, ControlFlow::Unconditional);

        body.blocks[join]
            .instructions
            .push(Instruction::Phi(res, vec![(mid, v_a), (alt, v_b)]));
        body.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(res))));

        assert!(CfgSimplifyPass.run(&mut body));
        // Both arms (1 and 2) must now target `join` atomically, and `mid` must be cleared.
        let Some(Terminator::SwitchInt(_, arms, otherwise)) = &body.blocks[entry].terminator else {
            panic!("expected SwitchInt in entry");
        };
        assert_eq!(arms, &vec![(1, join), (2, join)]);
        assert_eq!(*otherwise, alt);
        assert!(body.blocks[mid].terminator.is_none());
        let Instruction::Phi(_, incoming) = &body.blocks[join].instructions[0] else {
            panic!("expected Phi in join");
        };
        assert_eq!(incoming, &vec![(entry, v_a), (alt, v_b)]);
    }

    #[test]
    fn threads_goto_and_switch_otherwise_into_non_phi_and_merges_switch_block_with_phi_rewrite() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let b1 = add_block(&mut body);
        let fwd_goto = add_block(&mut body);
        let fwd_else = add_block(&mut body);
        let target_a = add_block(&mut body);
        let target_b = add_block(&mut body);
        let join = add_block(&mut body);

        let cond = add_local(&mut body, "c", Type::Prim(PrimType::Bool));
        let v_a = add_local(&mut body, "a", Type::Prim(PrimType::I32));
        let v_b = add_local(&mut body, "b", Type::Prim(PrimType::I32));
        let res = add_local(&mut body, "r", Type::Prim(PrimType::I32));

        // entry -> fwd_goto -> b1 (SwitchInt -> target_a | fwd_else -> target_b)
        body.blocks[entry].terminator = Some(Terminator::Goto(fwd_goto));
        body.blocks
            .add_edge(entry, fwd_goto, ControlFlow::Unconditional);
        body.blocks[fwd_goto].terminator = Some(Terminator::Goto(b1));
        body.blocks
            .add_edge(fwd_goto, b1, ControlFlow::Unconditional);

        body.blocks[b1].instructions.push(Instruction::Assign(
            v_a,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[b1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, target_a)],
            fwd_else,
        ));
        body.blocks
            .add_edge(b1, target_a, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b1, fwd_else, ControlFlow::Conditional(false));

        body.blocks[fwd_else].terminator = Some(Terminator::Goto(target_b));
        body.blocks
            .add_edge(fwd_else, target_b, ControlFlow::Unconditional);

        body.blocks[target_a].instructions.push(Instruction::Assign(
            v_a,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        body.blocks[target_a].terminator = Some(Terminator::Goto(join));
        body.blocks
            .add_edge(target_a, join, ControlFlow::Unconditional);

        body.blocks[target_b].instructions.push(Instruction::Assign(
            v_b,
            Rvalue::Use(Operand::Constant(Constant::Int(3))),
        ));
        body.blocks[target_b].terminator = Some(Terminator::Goto(join));
        body.blocks
            .add_edge(target_b, join, ControlFlow::Unconditional);

        body.blocks[join].instructions.push(Instruction::Phi(
            res,
            vec![(target_a, v_a), (target_b, v_b)],
        ));
        body.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(res))));

        assert!(CfgSimplifyPass.run(&mut body));
        // entry absorbed b1's SwitchInt, and `otherwise` threaded through `fwd_else` to `target_b`.
        let Some(Terminator::SwitchInt(_, arms, otherwise)) = &body.blocks[entry].terminator else {
            panic!("expected SwitchInt merged into entry");
        };
        assert_eq!(arms, &vec![(1, target_a)]);
        assert_eq!(*otherwise, target_b);
        assert!(body.blocks[b1].terminator.is_none());
    }

    #[test]
    fn skips_merging_single_predecessor_block_with_phi_and_rewrites_successor_phi_on_merge() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let b1 = add_block(&mut body);
        let b2 = add_block(&mut body);
        let join = add_block(&mut body);

        let cond = add_local(&mut body, "c", Type::Prim(PrimType::Bool));
        let x = add_local(&mut body, "x", Type::Prim(PrimType::I32));
        let y = add_local(&mut body, "y", Type::Prim(PrimType::I32));
        let res = add_local(&mut body, "r", Type::Prim(PrimType::I32));

        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, b1)],
            b2,
        ));
        body.blocks
            .add_edge(entry, b1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, b2, ControlFlow::Conditional(false));

        // b1 has a Phi so merge_single_pred_blocks would skip it if targeted by Goto;
        // also b1 -> b1_cont (non-empty) -> join tests Phi rewrite on merge!
        let b1_cont = add_block(&mut body);
        body.blocks[b1]
            .instructions
            .push(Instruction::Phi(x, vec![(entry, x)]));
        body.blocks[b1].terminator = Some(Terminator::Goto(b1_cont));
        body.blocks
            .add_edge(b1, b1_cont, ControlFlow::Unconditional);

        body.blocks[b1_cont].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(10))),
        ));
        body.blocks[b1_cont].terminator = Some(Terminator::Goto(join));
        body.blocks
            .add_edge(b1_cont, join, ControlFlow::Unconditional);

        body.blocks[b2].instructions.push(Instruction::Assign(
            y,
            Rvalue::Use(Operand::Constant(Constant::Int(20))),
        ));
        body.blocks[b2].terminator = Some(Terminator::Goto(join));
        body.blocks.add_edge(b2, join, ControlFlow::Unconditional);

        body.blocks[join]
            .instructions
            .push(Instruction::Phi(res, vec![(b1_cont, x), (b2, y)]));
        body.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(res))));

        assert!(CfgSimplifyPass.run(&mut body));
        // `b1_cont` merged into `b1`, rewriting `join`'s Phi from `b1_cont` -> `b1`.
        assert!(body.blocks[b1_cont].terminator.is_none());
        let Instruction::Phi(_, incoming) = &body.blocks[join].instructions[0] else {
            panic!("expected Phi in join");
        };
        assert_eq!(incoming, &vec![(b1, x), (b2, y)]);

        // Also test single-predecessor block containing a Phi is NOT merged.
        let mut body2 = MirBody::new();
        let e2 = body2.entry;
        let phi_bb = add_block(&mut body2);
        let z = add_local(&mut body2, "z", Type::Prim(PrimType::I32));
        body2.blocks[e2].terminator = Some(Terminator::Goto(phi_bb));
        body2
            .blocks
            .add_edge(e2, phi_bb, ControlFlow::Unconditional);
        body2.blocks[phi_bb]
            .instructions
            .push(Instruction::Phi(z, vec![(e2, z)]));
        body2.blocks[phi_bb].terminator = Some(Terminator::Return(Some(Operand::Copy(z))));
        assert!(!CfgSimplifyPass.run(&mut body2));
    }

    #[test]
    fn preserves_empty_self_loop_and_empty_two_block_cycle_without_oscillation() {
        // Self-loop
        let mut body = MirBody::new();
        let entry = body.entry;
        let spin = add_block(&mut body);
        body.blocks[entry].terminator = Some(Terminator::Goto(spin));
        body.blocks
            .add_edge(entry, spin, ControlFlow::Unconditional);
        body.blocks[spin].terminator = Some(Terminator::Goto(spin));
        body.blocks.add_edge(spin, spin, ControlFlow::Unconditional);
        assert!(!CfgSimplifyPass.run(&mut body));

        // 2-block empty cycle: entry SwitchInt -> (B1, B2), B1 -> B2, B2 -> B1
        let mut cyc = MirBody::new();
        let ce = cyc.entry;
        let b1 = add_block(&mut cyc);
        let b2 = add_block(&mut cyc);
        let c = add_local(&mut cyc, "c", Type::Prim(PrimType::I32));
        cyc.blocks[ce].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(c),
            vec![(1, b1), (2, b2)],
            b1,
        ));
        cyc.blocks.add_edge(ce, b1, ControlFlow::Conditional(true));
        cyc.blocks.add_edge(ce, b2, ControlFlow::Conditional(true));
        cyc.blocks[b1].terminator = Some(Terminator::Goto(b2));
        cyc.blocks.add_edge(b1, b2, ControlFlow::Unconditional);
        cyc.blocks[b2].terminator = Some(Terminator::Goto(b1));
        cyc.blocks.add_edge(b2, b1, ControlFlow::Unconditional);

        assert!(!CfgSimplifyPass.run(&mut cyc));
    }

    #[test]
    fn test_v0292_cfg_simplify_phi_pred_rewrite_through_trampoline() {
        let mut body = MirBody::new();
        for n in ["x", "y"] {
            body.locals.push(LocalData {
                name: n.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let entry = body.entry;
        let mid = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks[entry].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(mid));
        body.blocks[mid].terminator = Some(Terminator::Goto(join));
        body.blocks[join]
            .instructions
            .push(Instruction::Phi(Local(1), vec![(mid, Local(0))]));
        body.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        let pass = CfgSimplifyPass;
        assert!(pass.run(&mut body));
    }

    #[test]
    fn test_v0302_cfg_simplify_duplicate_switch_phi_and_entry_loop() {
        // 1) SwitchInt with duplicate arm targets and otherwise matching an arm target,
        //    plus a Goto back to entry (covers L36, L229, L251, L255).
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "c".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        let entry = body.entry;
        let b = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks[entry].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(b));
        body.blocks[b].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, t), (2, t)],
            t,
        ));
        body.blocks[t].terminator = Some(Terminator::Goto(entry));
        assert!(CfgSimplifyPass.run(&mut body));

        // 2) Phi dst where mid has 2 preds (mid_single_pred == false) and where bid is already a pred of dst
        let mut body2 = MirBody::new();
        for name in ["x", "y"] {
            body2.locals.push(LocalData {
                name: name.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let e = body2.entry;
        let mid = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let alt = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let dst = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body2.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid), (2, alt)],
            dst,
        ));
        body2.blocks[alt].terminator = Some(Terminator::Goto(mid));
        body2.blocks[mid].terminator = Some(Terminator::Goto(dst));
        body2.blocks[dst].instructions.push(Instruction::Phi(
            Local(1),
            vec![(e, Local(0)), (mid, Local(0))],
        ));
        body2.blocks[dst].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let _ = CfgSimplifyPass.run(&mut body2);

        // 3) mid has single pred e, but e is ALREADY a direct pred of dst
        let mut body3 = MirBody::new();
        for name in ["x", "y"] {
            body3.locals.push(LocalData {
                name: name.to_string(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let e3 = body3.entry;
        let mid3 = body3.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let dst3 = body3.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body3.blocks[e3].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid3)],
            dst3,
        ));
        body3.blocks[mid3].terminator = Some(Terminator::Goto(dst3));
        body3.blocks[dst3].instructions.push(Instruction::Phi(
            Local(1),
            vec![(e3, Local(0)), (mid3, Local(0))],
        ));
        body3.blocks[dst3].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let _ = CfgSimplifyPass.run(&mut body3);
    }

    #[test]
    fn wave6_cfg_simplify_duplicate_switch_targets() {
        use izel_mir::{BasicBlock, ControlFlow, LocalData, Operand, Terminator};
        use izel_typeck::type_system::{PrimType, Type};
        let mut body = MirBody::new();
        body.arg_count = 1;
        body.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        let entry = body.entry;
        let t1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let t2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, t1), (1, t1), (2, t2)],
            t1,
        ));
        body.blocks
            .add_edge(entry, t1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, t2, ControlFlow::Conditional(false));
        let _ = CfgSimplifyPass.run(&mut body);
    }

    #[test]
    fn wave7_cfg_simplify_merge_duplicate_switch_targets() {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "c".into(),
        });
        let b0 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.entry = b0;
        body.blocks[b0].terminator = Some(Terminator::Goto(b1));
        body.blocks[b1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b2), (2, b2)],
            b2,
        ));
        body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
        body.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));

        let pass = CfgSimplifyPass;
        assert!(pass.run(&mut body));
    }

    #[test]
    fn wave8_cfg_simplify_remaining_four_branches() {
        // L36 F, L251 F, L255 F: SwitchInt with duplicate targets AND otherwise == target
        // L209 F: mid block with 2 predecessors (p.len() != 1)
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "c".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, b1), (1, b1)],
            b1,
        ));
        body.blocks[b1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, b2), (1, b2)],
            b2,
        ));
        body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b1, ControlFlow::Conditional(false));
        body.blocks.add_edge(b1, b2, ControlFlow::Unconditional);
        let _ = CfgSimplifyPass.run(&mut body);
    }

    #[test]
    fn wave10_cfg_simplify_duplicate_switch_and_multi_pred_mid() {
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Int(1))),
                )],
                terminator: None,
            });
            let b2 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
            });
            body.blocks[b0].terminator = Some(Terminator::Goto(b1));
            body.blocks[b1].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(0, b2), (1, b2)],
                b2,
            ));
            body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
            body.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));
            assert!(CfgSimplifyPass.run(&mut body));
        }

        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
            let b0 = body.entry;
            let b_other = body.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Int(2))),
                )],
                terminator: None,
            });
            let b_mid = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_dst = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
            });
            body.blocks[b0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_mid)],
                b_other,
            ));
            body.blocks[b_other].terminator = Some(Terminator::Goto(b_mid));
            body.blocks[b_mid].terminator = Some(Terminator::Goto(b_dst));
            body.blocks
                .add_edge(b0, b_mid, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(b0, b_other, ControlFlow::Conditional(false));
            body.blocks
                .add_edge(b_other, b_mid, ControlFlow::Unconditional);
            body.blocks
                .add_edge(b_mid, b_dst, ControlFlow::Unconditional);
            assert!(CfgSimplifyPass.run(&mut body));
        }

        // L36 F, L251 F, L255 F: merge b0 -> b1 where b1 has SwitchInt with duplicate targets and otherwise == target
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: "c".to_string(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
            });
            let b3 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(None)),
            });
            body.blocks[b0].terminator = Some(Terminator::Goto(b1));
            body.blocks[b1].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(0, b2), (1, b2), (2, b3)],
                b2,
            ));
            body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
            body.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(b1, b3, ControlFlow::Conditional(false));
            assert!(CfgSimplifyPass.run(&mut body));
        }
    }
}
