use std::collections::{HashMap, HashSet};

use izel_mir::{BlockId, ControlFlow, Instruction, MirBody, Terminator};

use crate::pass::Pass;

/// Control-flow graph simplification pass:
/// 1. Collapses `SwitchInt` terminators whose arms all target the same block into `Goto`.
/// 2. Threads jumps through empty unconditional forwarding blocks (`Phi`-safe).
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

    fn thread_empty_forwarders(body: &mut MirBody) -> bool {
        let mut changed = false;
        let preds = Self::compute_predecessors(body);
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();

        // Identify trivial single-hop empty forwarding blocks: mid -> Goto(dst), mid != entry, dst != mid.
        let mut forward_to: HashMap<BlockId, BlockId> = HashMap::new();
        for &bid in &bids {
            if bid == body.entry || !body.blocks[bid].instructions.is_empty() {
                continue;
            }
            if let Some(Terminator::Goto(dst)) = body.blocks[bid].terminator {
                if dst != bid {
                    forward_to.insert(bid, dst);
                }
            }
        }
        if forward_to.is_empty() {
            return false;
        }

        for bid in bids {
            let mut term_changed = false;
            let mut phi_rewrites: Vec<(BlockId, BlockId)> = Vec::new();

            // Determine safe single-step forwarding for a target edge `bid -> mid`.
            let can_thread = |mid: BlockId, body: &MirBody| -> Option<(BlockId, bool)> {
                let &dst = forward_to.get(&mid)?;
                if dst == mid {
                    return None;
                }
                if !Self::block_has_phi(body, dst) {
                    return Some((dst, false));
                }
                // `dst` has Phi nodes: safe only when `mid` has `bid` as its sole predecessor
                // and `bid` is not already a direct predecessor of `dst`.
                let mid_preds = preds.get(&mid)?;
                let dst_preds = preds.get(&dst);
                let bid_already_pred_of_dst = dst_preds.is_some_and(|p| p.contains(&bid));
                if mid_preds.len() == 1 && mid_preds[0] == bid && !bid_already_pred_of_dst {
                    Some((dst, true))
                } else {
                    None
                }
            };

            let current_term = body.blocks[bid].terminator.clone();
            match current_term {
                Some(Terminator::Goto(mid)) => {
                    if let Some((dst, needs_phi_rewrite)) = can_thread(mid, body) {
                        body.blocks[bid].terminator = Some(Terminator::Goto(dst));
                        if needs_phi_rewrite {
                            phi_rewrites.push((dst, mid));
                        }
                        term_changed = true;
                    }
                }
                Some(Terminator::SwitchInt(op, mut targets, mut otherwise)) => {
                    for (_, target) in &mut targets {
                        if let Some((dst, needs_phi_rewrite)) = can_thread(*target, body) {
                            let old_mid = *target;
                            *target = dst;
                            if needs_phi_rewrite {
                                phi_rewrites.push((dst, old_mid));
                            }
                            term_changed = true;
                            break;
                        }
                    }
                    if !term_changed {
                        if let Some((dst, needs_phi_rewrite)) = can_thread(otherwise, body) {
                            let old_mid = otherwise;
                            otherwise = dst;
                            if needs_phi_rewrite {
                                phi_rewrites.push((dst, old_mid));
                            }
                            term_changed = true;
                        }
                    }
                    if term_changed {
                        body.blocks[bid].terminator =
                            Some(Terminator::SwitchInt(op, targets, otherwise));
                    }
                }
                Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
            }

            if term_changed {
                for (dst, old_mid) in phi_rewrites {
                    Self::rewrite_phi_pred(body, dst, old_mid, bid);
                }
                Self::sync_outgoing_edges(body, bid);
                changed = true;
                // Break so predecessor maps are recomputed cleanly on the next outer iteration.
                break;
            }
        }
        changed
    }

    fn merge_single_pred_blocks(body: &mut MirBody) -> bool {
        let preds = Self::compute_predecessors(body);
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();

        for a in bids {
            let b = match body.blocks[a].terminator {
                Some(Terminator::Goto(target)) if target != a && target != body.entry => target,
                _ => continue,
            };

            let Some(b_preds) = preds.get(&b) else {
                continue;
            };
            if b_preds.len() != 1 || b_preds[0] != a {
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
        // After SwitchInt -> Goto(join), single-pred merge also folds join into entry.
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Return(None))
        ));
    }

    #[test]
    fn threads_empty_forwarder_and_preserves_phi_edges() {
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

        // Both empty forwarders go to `join`, which has a Phi distinguishing them.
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

        let _ = CfgSimplifyPass.run(&mut body);
        // After threading one arm (entry -> join), the second arm cannot also collapse
        // into `entry -> join` because `entry` is already a predecessor of `join` (Phi safety).
        let Instruction::Phi(_, incoming) = &body.blocks[join].instructions[0] else {
            panic!("expected Phi in join block");
        };
        assert_eq!(incoming.len(), 2);
        assert_ne!(
            incoming[0].0, incoming[1].0,
            "Phi incoming predecessors must remain distinct"
        );
    }

    #[test]
    fn merges_single_predecessor_chain_and_rewrites_successor_phi() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let b1 = add_block(&mut body);
        let b2 = add_block(&mut body);
        let x = add_local(&mut body, "x", Type::Prim(PrimType::I32));
        let y = add_local(&mut body, "y", Type::Prim(PrimType::I32));

        body.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(b1));
        body.blocks.add_edge(entry, b1, ControlFlow::Unconditional);

        body.blocks[b1]
            .instructions
            .push(Instruction::Assign(y, Rvalue::Use(Operand::Copy(x))));
        body.blocks[b1].terminator = Some(Terminator::Goto(b2));
        body.blocks.add_edge(b1, b2, ControlFlow::Unconditional);

        body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(y))));

        let changed = CfgSimplifyPass.run(&mut body);
        assert!(changed);
        assert_eq!(body.blocks[entry].instructions.len(), 2);
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))))
        ));
        assert!(body.blocks[b1].terminator.is_none());
        assert!(body.blocks[b2].terminator.is_none());
    }

    #[test]
    fn preserves_empty_self_loop() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let spin = add_block(&mut body);

        body.blocks[entry].terminator = Some(Terminator::Goto(spin));
        body.blocks
            .add_edge(entry, spin, ControlFlow::Unconditional);
        body.blocks[spin].terminator = Some(Terminator::Goto(spin));
        body.blocks.add_edge(spin, spin, ControlFlow::Unconditional);

        let changed = CfgSimplifyPass.run(&mut body);
        assert!(!changed);
        assert!(matches!(
            body.blocks[spin].terminator,
            Some(Terminator::Goto(t)) if t == spin
        ));
    }
}
