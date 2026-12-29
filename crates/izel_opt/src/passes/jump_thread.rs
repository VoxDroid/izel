use std::collections::HashSet;

use izel_mir::{
    BlockId, Constant, ControlFlow, Instruction, Local, MirBody, Operand, Rvalue, Terminator,
};

use crate::pass::Pass;

/// Sound MIR Jump Threading pass.
///
/// Threads control-flow edges `pred -> mid -> target` directly to `pred -> target`
/// whenever `mid` terminates in a `SwitchInt` whose discriminant has a statically
/// known constant value along the incoming edge from `pred`, and bypassing `mid`
/// preserves all observable side effects, local assignments, and `Phi` invariants:
///
/// 1. **Direct constant assignment in predecessor**: `pred` assigns a constant
///    (or copy chain from a constant) to the local tested by `mid`'s `SwitchInt`
///    (directly or via a `Phi` in `mid`).
/// 2. **Correlated branch edge**: `pred` itself terminates in `SwitchInt(x, ...)`
///    where the edge `pred -> mid` statically implies `x == v` (either via an
///    explicit arm value or the `otherwise` arm of a single-arm `bool` switch).
pub struct JumpThreadPass;

impl JumpThreadPass {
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

    fn const_to_switch_key(c: &Constant) -> Option<u128> {
        match c {
            Constant::Bool(b) => Some(u128::from(*b)),
            Constant::Int(v) if *v >= 0 => Some(*v as u128),
            _ => None,
        }
    }

    fn terminator_targets(term: &Option<Terminator>) -> Vec<BlockId> {
        let mut out = Vec::new();
        match term {
            Some(Terminator::Goto(t)) => out.push(*t),
            Some(Terminator::SwitchInt(_, arms, otherwise)) => {
                for (_, t) in arms {
                    if !out.contains(t) {
                        out.push(*t);
                    }
                }
                if !out.contains(otherwise) {
                    out.push(*otherwise);
                }
            }
            Some(Terminator::Return(_)) | Some(Terminator::Abort) | None => {}
        }
        out
    }

    fn operand_reads_local(op: &Operand, local: Local) -> bool {
        matches!(op, Operand::Copy(l) | Operand::Move(l) if *l == local)
    }

    fn rvalue_reads_local(rv: &Rvalue, local: Local) -> bool {
        match rv {
            Rvalue::Use(op) => Self::operand_reads_local(op, local),
            Rvalue::Binary(_, lhs, rhs) => {
                Self::operand_reads_local(lhs, local) || Self::operand_reads_local(rhs, local)
            }
            Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => Self::operand_reads_local(op, local),
            Rvalue::Array(ops) => ops.iter().any(|op| Self::operand_reads_local(op, local)),
            Rvalue::Ref(l, _) => *l == local,
        }
    }

    /// Returns `true` if `local` is referenced anywhere in `body` outside `excluded_block`.
    fn is_local_used_outside(body: &MirBody, local: Local, excluded_block: BlockId) -> bool {
        for bid in body.blocks.node_indices() {
            if bid == excluded_block {
                continue;
            }
            let bb = &body.blocks[bid];
            for inst in &bb.instructions {
                match inst {
                    Instruction::Assign(_, rv) => {
                        if Self::rvalue_reads_local(rv, local) {
                            return true;
                        }
                    }
                    Instruction::Phi(_, incoming) => {
                        if incoming.iter().any(|(_, l)| *l == local) {
                            return true;
                        }
                    }
                    Instruction::Call(_, _, args) => {
                        if args.iter().any(|a| Self::operand_reads_local(a, local)) {
                            return true;
                        }
                    }
                    Instruction::Assert(op, _) => {
                        if Self::operand_reads_local(op, local) {
                            return true;
                        }
                    }
                    Instruction::StorageLive(_)
                    | Instruction::StorageDead(_)
                    | Instruction::ZoneEnter(_)
                    | Instruction::ZoneExit(_) => {}
                }
            }
            if let Some(Terminator::Return(Some(op)) | Terminator::SwitchInt(op, _, _)) =
                &bb.terminator
            {
                if Self::operand_reads_local(op, local) {
                    return true;
                }
            }
        }
        false
    }

    /// Checks whether `mid` can be soundly bypassed along an incoming edge:
    /// - `mid` is not the entry block
    /// - `mid` terminates in `SwitchInt(Copy(cond) | Move(cond), ..)`
    /// - `mid` contains only `Phi` instructions (or is empty), and every `Phi` destination
    ///   in `mid` is dead outside `mid` (so skipping `mid` never drops a live SSA value).
    fn is_threadable_mid(body: &MirBody, mid: BlockId) -> Option<Local> {
        if mid == body.entry {
            return None;
        }
        let bb = &body.blocks[mid];
        let cond_local = match &bb.terminator {
            Some(Terminator::SwitchInt(Operand::Copy(l) | Operand::Move(l), _, _)) => *l,
            _ => return None,
        };

        for inst in &bb.instructions {
            match inst {
                Instruction::Phi(dst, _) => {
                    if Self::is_local_used_outside(body, *dst, mid) {
                        return None;
                    }
                    // Reject loop-carried / intra-block Phi self- or cross-references inside `mid`.
                    let used_in_mid_phi = bb.instructions.iter().any(|other| {
                        matches!(
                            other,
                            Instruction::Phi(_, incoming) if incoming.iter().any(|(_, l)| *l == *dst)
                        )
                    });
                    if used_in_mid_phi {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        Some(cond_local)
    }

    /// Resolves the local in `pred` that supplies `cond_local` upon entering `mid`.
    /// If `cond_local` is defined by a `Phi` in `mid`, returns the unique incoming
    /// local from `pred`. Otherwise returns `Some(cond_local)`.
    fn resolve_incoming_local(
        body: &MirBody,
        mid: BlockId,
        pred: BlockId,
        cond_local: Local,
    ) -> Option<Local> {
        let mut phi_match: Option<Local> = None;
        let mut defined_by_phi = false;
        for inst in &body.blocks[mid].instructions {
            if let Instruction::Phi(dst, incoming) = inst {
                if *dst == cond_local {
                    defined_by_phi = true;
                    for &(in_bb, in_local) in incoming {
                        if in_bb == pred {
                            if let Some(prev) = phi_match {
                                if prev != in_local {
                                    return None;
                                }
                            } else {
                                phi_match = Some(in_local);
                            }
                        }
                    }
                }
            }
        }
        if defined_by_phi {
            phi_match
        } else {
            Some(cond_local)
        }
    }

    /// Collects all locals that have their mutable address taken anywhere in `body`.
    fn collect_mut_borrowed_locals(body: &MirBody) -> HashSet<Local> {
        let mut out = HashSet::new();
        for bid in body.blocks.node_indices() {
            for inst in &body.blocks[bid].instructions {
                if let Instruction::Assign(_, Rvalue::Ref(l, true)) = inst {
                    out.insert(*l);
                }
            }
        }
        out
    }

    /// Returns `true` if `target` can reach `mid` solely through threadable `SwitchInt`
    /// blocks, preventing multi-block `SwitchInt` oscillation cycles.
    fn target_reaches_mid_through_threadable(
        body: &MirBody,
        target: BlockId,
        mid: BlockId,
    ) -> bool {
        let mut stack = vec![target];
        let mut visited = HashSet::new();
        while let Some(cur) = stack.pop() {
            if cur == mid {
                return true;
            }
            if !visited.insert(cur) {
                continue;
            }
            if Self::is_threadable_mid(body, cur).is_some() {
                for next in Self::terminator_targets(&body.blocks[cur].terminator) {
                    if !visited.contains(&next) {
                        stack.push(next);
                    }
                }
            }
        }
        false
    }

    /// Scans `pred`'s instructions backwards to determine if `local` holds a known
    /// switch-key constant at the end of `pred`. Follows simple `Copy`/`Move` chains,
    /// bailing out if any local in the chain is mutably borrowed anywhere in `body`.
    fn eval_local_at_block_exit(
        body: &MirBody,
        pred: BlockId,
        mut local: Local,
        mut_borrowed: &HashSet<Local>,
    ) -> Option<u128> {
        if mut_borrowed.contains(&local) {
            return None;
        }
        let mut visited = HashSet::new();
        visited.insert(local);

        for inst in body.blocks[pred].instructions.iter().rev() {
            match inst {
                Instruction::Assign(dst, rv) => {
                    if *dst == local {
                        match rv {
                            Rvalue::Use(Operand::Constant(c)) => {
                                return Self::const_to_switch_key(c);
                            }
                            Rvalue::Use(Operand::Copy(src) | Operand::Move(src)) => {
                                if mut_borrowed.contains(src) || !visited.insert(*src) {
                                    return None;
                                }
                                local = *src;
                            }
                            _ => return None,
                        }
                    }
                }
                Instruction::Call(Some(dst), _, _) | Instruction::Phi(dst, _) if *dst == local => {
                    return None;
                }
                _ => {}
            }
        }
        None
    }

    fn resolve_switch_target(body: &MirBody, mid: BlockId, key: u128) -> Option<BlockId> {
        match &body.blocks[mid].terminator {
            Some(Terminator::SwitchInt(_, arms, otherwise)) => {
                let target = arms
                    .iter()
                    .find(|(v, _)| *v == key)
                    .map(|(_, t)| *t)
                    .unwrap_or(*otherwise);
                Some(target)
            }
            _ => None,
        }
    }

    fn pick_safe_thread_target(
        body: &MirBody,
        pred: BlockId,
        mid: BlockId,
        key: u128,
    ) -> Option<BlockId> {
        let target = Self::resolve_switch_target(body, mid, key)?;
        if target == mid
            || Self::target_reaches_mid_through_threadable(body, target, mid)
            || !Self::is_target_phi_safe(body, pred, mid, target)
        {
            return None;
        }
        Some(target)
    }

    fn block_has_phi(body: &MirBody, bid: BlockId) -> bool {
        body.blocks[bid]
            .instructions
            .iter()
            .any(|inst| matches!(inst, Instruction::Phi(_, _)))
    }

    /// Checks whether threading `pred -> mid -> target` is `Phi`-safe at `target`.
    /// If `target` contains `Phi` nodes, `pred` must not already be a predecessor of
    /// `target` (to avoid conflicting duplicate incoming entries), and every `Phi` in
    /// `target` must have a unique entry for `mid`.
    fn is_target_phi_safe(body: &MirBody, pred: BlockId, mid: BlockId, target: BlockId) -> bool {
        if !Self::block_has_phi(body, target) {
            return true;
        }
        if Self::terminator_targets(&body.blocks[pred].terminator).contains(&target) {
            return false;
        }
        for inst in &body.blocks[target].instructions {
            if let Instruction::Phi(_, incoming) = inst {
                if incoming.iter().any(|(bb, _)| *bb == pred) {
                    return false;
                }
                let mut mid_vals = incoming.iter().filter(|(bb, _)| *bb == mid);
                let Some((_, first_val)) = mid_vals.next() else {
                    return false;
                };
                if mid_vals.any(|(_, v)| v != first_val) {
                    return false;
                }
            }
        }
        true
    }

    fn add_phi_incoming_from_mid(body: &mut MirBody, pred: BlockId, mid: BlockId, target: BlockId) {
        for inst in &mut body.blocks[target].instructions {
            if let Instruction::Phi(_, incoming) = inst {
                if incoming.iter().any(|(bb, _)| *bb == pred) {
                    continue;
                }
                if let Some((_, val)) = incoming.iter().find(|(bb, _)| *bb == mid).copied() {
                    incoming.push((pred, val));
                }
            }
        }
    }

    fn prune_phi_pred_if_disconnected(body: &mut MirBody, pred: BlockId, mid: BlockId) {
        if Self::terminator_targets(&body.blocks[pred].terminator).contains(&mid) {
            return;
        }
        for inst in &mut body.blocks[mid].instructions {
            if let Instruction::Phi(_, incoming) = inst {
                incoming.retain(|(bb, _)| *bb != pred);
            }
        }
    }

    fn is_bool_local(body: &MirBody, local: Local) -> bool {
        body.locals.get(local.0).is_some_and(|data| data.is_bool())
    }
}

impl Pass<MirBody> for JumpThreadPass {
    fn name(&self) -> &str {
        "jump_thread"
    }

    fn run(&self, body: &mut MirBody) -> bool {
        let mut any_changed = false;
        let mut_borrowed = Self::collect_mut_borrowed_locals(body);
        let bids: Vec<BlockId> = body.blocks.node_indices().collect();

        for pred in bids {
            let term = match body.blocks[pred].terminator.clone() {
                Some(t) => t,
                None => continue,
            };

            match term {
                Terminator::Goto(mid) => {
                    if pred == mid {
                        continue;
                    }
                    let Some(cond_local) = Self::is_threadable_mid(body, mid) else {
                        continue;
                    };
                    let Some(src_local) = Self::resolve_incoming_local(body, mid, pred, cond_local)
                    else {
                        continue;
                    };
                    let Some(key) =
                        Self::eval_local_at_block_exit(body, pred, src_local, &mut_borrowed)
                    else {
                        continue;
                    };
                    let Some(target) = Self::pick_safe_thread_target(body, pred, mid, key) else {
                        continue;
                    };

                    Self::add_phi_incoming_from_mid(body, pred, mid, target);
                    body.blocks[pred].terminator = Some(Terminator::Goto(target));
                    Self::sync_outgoing_edges(body, pred);
                    Self::prune_phi_pred_if_disconnected(body, pred, mid);
                    any_changed = true;
                }
                Terminator::SwitchInt(pred_cond, mut arms, mut otherwise) => {
                    let pred_cond_local = match &pred_cond {
                        Operand::Copy(l) | Operand::Move(l) => Some(*l),
                        Operand::Constant(_) => None,
                    };
                    let mut pred_changed = false;
                    let mut touched_mids: Vec<BlockId> = Vec::new();

                    // Try threading each explicit arm `(arm_val, mid)`.
                    for (arm_val, arm_target) in &mut arms {
                        let mid = *arm_target;
                        if pred == mid {
                            continue;
                        }
                        let Some(cond_local) = Self::is_threadable_mid(body, mid) else {
                            continue;
                        };
                        let Some(src_local) =
                            Self::resolve_incoming_local(body, mid, pred, cond_local)
                        else {
                            continue;
                        };

                        let key = if pred_cond_local == Some(src_local) {
                            Some(*arm_val)
                        } else {
                            Self::eval_local_at_block_exit(body, pred, src_local, &mut_borrowed)
                        };
                        let Some(key) = key else {
                            continue;
                        };
                        let Some(target) = Self::pick_safe_thread_target(body, pred, mid, key)
                        else {
                            continue;
                        };

                        Self::add_phi_incoming_from_mid(body, pred, mid, target);
                        *arm_target = target;
                        touched_mids.push(mid);
                        pred_changed = true;
                    }

                    // Try threading the `otherwise` arm.
                    let mid = otherwise;
                    if pred != mid {
                        if let Some(cond_local) = Self::is_threadable_mid(body, mid) {
                            if let Some(src_local) =
                                Self::resolve_incoming_local(body, mid, pred, cond_local)
                            {
                                let bool_correlated_key = if pred_cond_local == Some(src_local)
                                    && Self::is_bool_local(body, src_local)
                                    && arms.len() == 1
                                {
                                    match arms[0].0 {
                                        1 => Some(0u128),
                                        0 => Some(1u128),
                                        _ => None,
                                    }
                                } else {
                                    None
                                };
                                let key = bool_correlated_key.or_else(|| {
                                    Self::eval_local_at_block_exit(
                                        body,
                                        pred,
                                        src_local,
                                        &mut_borrowed,
                                    )
                                });
                                if let Some(key) = key {
                                    if let Some(target) =
                                        Self::pick_safe_thread_target(body, pred, mid, key)
                                    {
                                        Self::add_phi_incoming_from_mid(body, pred, mid, target);
                                        otherwise = target;
                                        touched_mids.push(mid);
                                        pred_changed = true;
                                    }
                                }
                            }
                        }
                    }

                    if pred_changed {
                        body.blocks[pred].terminator =
                            Some(Terminator::SwitchInt(pred_cond, arms, otherwise));
                        Self::sync_outgoing_edges(body, pred);
                        for mid in touched_mids {
                            Self::prune_phi_pred_if_disconnected(body, pred, mid);
                        }
                        any_changed = true;
                    }
                }
                Terminator::Return(_) | Terminator::Abort => {}
            }
        }

        any_changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };

    use izel_typeck::type_system::{PrimType, Type};

    use super::JumpThreadPass;
    use crate::pass::Pass;

    fn add_local(body: &mut MirBody, name: &str, ty: Type) -> Local {
        let id = Local(body.locals.len());
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    }

    #[test]
    fn threads_goto_through_switch_from_constant_assignment() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let cond = add_local(&mut body, "cond", Type::Prim(PrimType::Bool));
        let flag = add_local(&mut body, "flag", Type::Prim(PrimType::Bool));

        let bb_left = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                flag,
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            )],
            terminator: None,
        });
        let bb_right = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                flag,
                Rvalue::Use(Operand::Constant(Constant::Bool(false))),
            )],
            terminator: None,
        });
        let bb_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let bb_then = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                10,
            ))))),
        });
        let bb_else = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                20,
            ))))),
        });

        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, bb_left)],
            bb_right,
        ));
        body.blocks[bb_left].terminator = Some(Terminator::Goto(bb_mid));
        body.blocks[bb_right].terminator = Some(Terminator::Goto(bb_mid));
        body.blocks[bb_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(flag),
            vec![(1, bb_then)],
            bb_else,
        ));

        body.blocks
            .add_edge(entry, bb_left, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, bb_right, ControlFlow::Conditional(false));
        body.blocks
            .add_edge(bb_left, bb_mid, ControlFlow::Unconditional);
        body.blocks
            .add_edge(bb_right, bb_mid, ControlFlow::Unconditional);
        body.blocks
            .add_edge(bb_mid, bb_then, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(bb_mid, bb_else, ControlFlow::Conditional(false));

        assert!(JumpThreadPass.run(&mut body));
        assert!(matches!(
            body.blocks[bb_left].terminator,
            Some(Terminator::Goto(t)) if t == bb_then
        ));
        assert!(matches!(
            body.blocks[bb_right].terminator,
            Some(Terminator::Goto(t)) if t == bb_else
        ));
        // Second run is a fixed point.
        assert!(!JumpThreadPass.run(&mut body));
    }

    #[test]
    fn threads_correlated_branch_edges_and_bool_otherwise() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let b = add_local(&mut body, "b", Type::Prim(PrimType::Bool));

        let bb_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let bb_true = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                1,
            ))))),
        });
        let bb_false = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        });

        // entry switches on b: both 1 and otherwise go to bb_mid, which switches on b again.
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(b),
            vec![(1, bb_mid)],
            bb_mid,
        ));
        body.blocks[bb_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(b),
            vec![(1, bb_true)],
            bb_false,
        ));
        body.blocks
            .add_edge(entry, bb_mid, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(bb_mid, bb_true, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(bb_mid, bb_false, ControlFlow::Conditional(false));

        assert!(JumpThreadPass.run(&mut body));
        match &body.blocks[entry].terminator {
            Some(Terminator::SwitchInt(_, arms, otherwise)) => {
                assert_eq!(arms, &vec![(1, bb_true)]);
                assert_eq!(*otherwise, bb_false);
            }
            other => panic!("unexpected terminator: {other:?}"),
        }
    }

    #[test]
    fn skips_threading_when_mid_has_side_effect_or_live_phi() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let x = add_local(&mut body, "x", Type::Prim(PrimType::I32));
        let y = add_local(&mut body, "y", Type::Prim(PrimType::I32));

        let bb_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Call(
                Some(y),
                "side_effect".to_string(),
                vec![],
            )],
            terminator: None,
        });
        let bb_then = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(y)))),
        });
        let bb_else = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        });

        body.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(bb_mid));
        body.blocks[bb_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(x),
            vec![(1, bb_then)],
            bb_else,
        ));
        body.blocks
            .add_edge(entry, bb_mid, ControlFlow::Unconditional);
        body.blocks
            .add_edge(bb_mid, bb_then, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(bb_mid, bb_else, ControlFlow::Conditional(false));

        assert!(!JumpThreadPass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Goto(t)) if t == bb_mid
        ));
    }

    #[test]
    fn threads_through_dead_phi_and_updates_target_phi() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let cond = add_local(&mut body, "cond", Type::Prim(PrimType::Bool));
        let c1 = add_local(&mut body, "c1", Type::Prim(PrimType::I32));
        let c0 = add_local(&mut body, "c0", Type::Prim(PrimType::I32));
        let phi_discr = add_local(&mut body, "phi_discr", Type::Prim(PrimType::I32));
        let res = add_local(&mut body, "res", Type::Prim(PrimType::I32));

        let bb_left = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                c1,
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            )],
            terminator: None,
        });
        let bb_right = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                c0,
                Rvalue::Use(Operand::Constant(Constant::Int(0))),
            )],
            terminator: None,
        });
        let bb_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(
                phi_discr,
                vec![(bb_left, c1), (bb_right, c0)],
            )],
            terminator: None,
        });
        let bb_then = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(res, vec![(bb_mid, c1)])],
            terminator: Some(Terminator::Return(Some(Operand::Copy(res)))),
        });
        let bb_else = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                99,
            ))))),
        });

        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, bb_left)],
            bb_right,
        ));
        body.blocks[bb_left].terminator = Some(Terminator::Goto(bb_mid));
        body.blocks[bb_right].terminator = Some(Terminator::Goto(bb_mid));
        body.blocks[bb_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(phi_discr),
            vec![(1, bb_then)],
            bb_else,
        ));

        assert!(JumpThreadPass.run(&mut body));
        assert!(matches!(
            body.blocks[bb_left].terminator,
            Some(Terminator::Goto(t)) if t == bb_then
        ));
        assert!(matches!(
            body.blocks[bb_right].terminator,
            Some(Terminator::Goto(t)) if t == bb_else
        ));
        // Target Phi should now include (bb_left, c1).
        match &body.blocks[bb_then].instructions[0] {
            Instruction::Phi(_, incoming) => {
                assert!(incoming.contains(&(bb_left, c1)));
            }
            other => panic!("expected Phi, got {other:?}"),
        }
    }

    #[test]
    fn skips_loop_carried_self_referencing_phi_in_mid() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let target = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let back = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        let init = add_local(&mut body, "init", Type::Prim(PrimType::I64));
        let loop_phi = add_local(&mut body, "loop_phi", Type::Prim(PrimType::I64));

        body.blocks[entry].instructions.push(Instruction::Assign(
            init,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(mid));

        body.blocks[mid].instructions.push(Instruction::Phi(
            loop_phi,
            vec![(entry, init), (back, loop_phi)],
        ));
        body.blocks[mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(loop_phi),
            vec![(1, target)],
            exit,
        ));

        body.blocks[target].terminator = Some(Terminator::Goto(back));
        body.blocks[back].terminator = Some(Terminator::Goto(mid));
        body.blocks[exit].terminator = Some(Terminator::Return(None));

        let pass = JumpThreadPass;
        assert!(!pass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Goto(t)) if t == mid
        ));
    }

    #[test]
    fn skips_mutably_borrowed_local_across_call() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let f_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        let x = add_local(&mut body, "x", Type::Prim(PrimType::I64));
        let ptr = add_local(&mut body, "ptr", Type::Prim(PrimType::I64));

        body.blocks[entry]
            .instructions
            .push(Instruction::Assign(ptr, Rvalue::Ref(x, true)));
        body.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].instructions.push(Instruction::Call(
            None,
            "mutate".to_string(),
            vec![Operand::Copy(ptr)],
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(mid));

        body.blocks[mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(x),
            vec![(1, t_bb)],
            f_bb,
        ));
        body.blocks[t_bb].terminator = Some(Terminator::Return(None));
        body.blocks[f_bb].terminator = Some(Terminator::Return(None));

        let pass = JumpThreadPass;
        assert!(!pass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Goto(t)) if t == mid
        ));
    }

    #[test]
    fn avoids_oscillation_on_two_block_switch_cycle() {
        let mut body = MirBody::new();
        let entry = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        let x = add_local(&mut body, "x", Type::Prim(PrimType::I64));
        let y = add_local(&mut body, "y", Type::Prim(PrimType::I64));

        body.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].instructions.push(Instruction::Assign(
            y,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[entry].terminator = Some(Terminator::Goto(b1));

        body.blocks[b1].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(x), vec![(1, b2)], exit));
        body.blocks[b2].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(y), vec![(1, b1)], exit));
        body.blocks[exit].terminator = Some(Terminator::Return(None));

        let pass = JumpThreadPass;
        assert!(!pass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Goto(t)) if t == b1
        ));
    }

    #[test]
    fn test_v0292_jump_thread_helpers_and_bool_otherwise() {
        use izel_mir::{BinOp, UnOp};

        assert_eq!(
            JumpThreadPass::const_to_switch_key(&Constant::Bool(true)),
            Some(1)
        );
        assert_eq!(
            JumpThreadPass::const_to_switch_key(&Constant::Int(-1)),
            None
        );

        let mut body = MirBody::new();
        let l0 = add_local(&mut body, "cond", Type::Prim(PrimType::Bool));
        let l1 = add_local(&mut body, "tmp", Type::Prim(PrimType::I64));
        let l2 = add_local(&mut body, "out", Type::Prim(PrimType::I64));

        assert!(JumpThreadPass::rvalue_reads_local(
            &Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(l0),
                Operand::Constant(Constant::Int(1))
            ),
            l0
        ));
        assert!(JumpThreadPass::rvalue_reads_local(
            &Rvalue::Unary(UnOp::Neg, Operand::Move(l0)),
            l0
        ));
        assert!(JumpThreadPass::rvalue_reads_local(
            &Rvalue::Ref(l0, false),
            l0
        ));

        let pred = body.entry;
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t_true = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t_false = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let sink = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        body.blocks[pred].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(l0),
            vec![(0, t_true)],
            mid,
        ));
        body.blocks
            .add_edge(pred, t_true, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(pred, mid, ControlFlow::Conditional(false));

        body.blocks[mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(l0),
            vec![(1, t_false)],
            sink,
        ));
        body.blocks
            .add_edge(mid, t_false, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(mid, sink, ControlFlow::Conditional(false));

        body.blocks[t_true].instructions.extend([
            Instruction::Assign(l2, Rvalue::Use(Operand::Copy(l1))),
            Instruction::Phi(l2, vec![(pred, l1)]),
            Instruction::Call(None, "f".into(), vec![Operand::Copy(l1)]),
            Instruction::Assert(Operand::Copy(l1), "ok".into()),
            Instruction::StorageLive(l1),
        ]);
        body.blocks[t_true].terminator = Some(Terminator::Return(Some(Operand::Copy(l1))));

        body.blocks[t_false]
            .instructions
            .push(Instruction::Phi(l2, vec![(mid, l1)]));
        body.blocks[t_false].terminator = Some(Terminator::Return(None));
        body.blocks[sink].terminator = Some(Terminator::Abort);

        assert!(JumpThreadPass::is_local_used_outside(&body, l1, mid));
        assert!(JumpThreadPass::is_target_phi_safe(
            &body, pred, mid, t_false
        ));
        assert!(!JumpThreadPass::is_target_phi_safe(
            &body, pred, mid, t_true
        ));

        let changed = JumpThreadPass.run(&mut body);
        assert!(changed);
        assert!(matches!(
            body.blocks[pred].terminator,
            Some(Terminator::SwitchInt(_, _, ow)) if ow == t_false
        ));
    }

    #[test]
    fn test_v0292_jump_thread_helper_edge_cases() {
        use izel_mir::{BasicBlock, BinOp};
        use std::collections::HashSet;
        let mut body = MirBody::new();
        for i in 0..6 {
            body.locals.push(LocalData {
                name: format!("l{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b3 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        // Exercise is_local_used_outside across Phi, Call, Assert, StorageLive/ZoneExit, Return, SwitchInt
        body.blocks[b0].instructions.extend([
            Instruction::StorageLive(Local(0)),
            Instruction::ZoneEnter("z".into()),
            Instruction::ZoneExit("z".into()),
            Instruction::Phi(Local(1), vec![(b1, Local(0))]),
        ]);
        body.blocks[b0].terminator = Some(Terminator::Abort);
        assert!(JumpThreadPass::is_local_used_outside(&body, Local(0), b1));

        body.blocks[b1].instructions.push(Instruction::Call(
            None,
            "f".into(),
            vec![Operand::Copy(Local(2))],
        ));
        body.blocks[b1].terminator = Some(Terminator::Return(None));
        assert!(JumpThreadPass::is_local_used_outside(&body, Local(2), b0));

        body.blocks[b2]
            .instructions
            .push(Instruction::Assert(Operand::Copy(Local(3)), "m".into()));
        body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        assert!(JumpThreadPass::is_local_used_outside(&body, Local(3), b0));
        assert!(JumpThreadPass::is_local_used_outside(&body, Local(4), b0));

        // is_threadable_mid: entry block returns None
        assert!(JumpThreadPass::is_threadable_mid(&body, b0).is_none());

        // is_threadable_mid: Phi destination used outside returns None
        body.blocks[b3]
            .instructions
            .push(Instruction::Phi(Local(4), vec![(b0, Local(0))]));
        body.blocks[b3].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(4)),
            vec![(1, b1)],
            b2,
        ));
        assert!(JumpThreadPass::is_threadable_mid(&body, b3).is_none());

        // resolve_incoming_local: conflicting duplicate pred entries return None
        body.blocks[b3].instructions = vec![Instruction::Phi(
            Local(5),
            vec![(b0, Local(0)), (b0, Local(1))],
        )];
        assert!(JumpThreadPass::resolve_incoming_local(&body, b3, b0, Local(5)).is_none());

        // eval_local_at_block_exit: copy chain, mut_borrowed, cycle, binary rvalue, Call/Phi def
        let mut mut_borrowed = HashSet::new();
        mut_borrowed.insert(Local(1));
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Call(Some(Local(4)), "g".into(), vec![]),
        ];
        assert!(
            JumpThreadPass::eval_local_at_block_exit(&body, b0, Local(2), &mut_borrowed).is_none()
        );
        assert!(
            JumpThreadPass::eval_local_at_block_exit(&body, b0, Local(3), &mut_borrowed).is_none()
        );
        assert!(
            JumpThreadPass::eval_local_at_block_exit(&body, b0, Local(4), &mut_borrowed).is_none()
        );

        // resolve_switch_target on non-SwitchInt
        assert!(JumpThreadPass::resolve_switch_target(&body, b0, 0).is_none());

        // is_target_phi_safe: pred already in Phi, missing mid in Phi, conflicting duplicate mid
        body.blocks[b1].instructions = vec![Instruction::Phi(Local(0), vec![(b0, Local(1))])];
        assert!(!JumpThreadPass::is_target_phi_safe(&body, b0, b2, b1));
        body.blocks[b1].instructions = vec![Instruction::Phi(Local(0), vec![(b3, Local(1))])];
        assert!(!JumpThreadPass::is_target_phi_safe(&body, b0, b2, b1));
        body.blocks[b1].instructions = vec![Instruction::Phi(
            Local(0),
            vec![(b2, Local(1)), (b2, Local(2))],
        )];
        assert!(!JumpThreadPass::is_target_phi_safe(&body, b0, b2, b1));

        // add_phi_incoming_from_mid when pred already present
        body.blocks[b1].instructions = vec![Instruction::Phi(
            Local(0),
            vec![(b0, Local(1)), (b2, Local(2))],
        )];
        JumpThreadPass::add_phi_incoming_from_mid(&mut body, b0, b2, b1);

        // prune_phi_pred_if_disconnected when pred still targets mid
        body.blocks[b0].terminator = Some(Terminator::Goto(b3));
        JumpThreadPass::prune_phi_pred_if_disconnected(&mut body, b0, b3);
    }

    #[test]
    fn test_v0292_jump_thread_switch_const_and_otherwise_eval() {
        use izel_mir::{BasicBlock, ControlFlow};
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let pred = body.entry;
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t0 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks.add_edge(pred, mid, ControlFlow::Unconditional);
        body.blocks.add_edge(mid, t0, ControlFlow::Unconditional);
        body.blocks.add_edge(mid, t1, ControlFlow::Unconditional);

        body.blocks[pred].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body.blocks[pred].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(5)),
            vec![(5, pred)],
            mid,
        ));
        body.blocks[mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, t1)],
            t0,
        ));
        body.blocks[t0].terminator = Some(Terminator::Return(None));
        body.blocks[t1].terminator = Some(Terminator::Return(None));

        let changed = JumpThreadPass.run(&mut body);
        assert!(changed);
        assert!(matches!(
            body.blocks[pred].terminator,
            Some(Terminator::SwitchInt(_, _, ow)) if ow == t1
        ));
    }

    #[test]
    fn test_v0301_jump_thread_dedup_edges_and_non_bool_otherwise() {
        // 1. SwitchInt with duplicate arm targets + otherwise matching an arm + Abort terminator
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "x".to_string(),
            ty: Type::Prim(PrimType::I32),
        });
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Abort),
        });
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b1), (2, b1)],
            b1,
        ));
        JumpThreadPass::sync_outgoing_edges(&mut body, b0);
        JumpThreadPass::sync_outgoing_edges(&mut body, b1);
        assert_eq!(
            JumpThreadPass::terminator_targets(&body.blocks[b0].terminator),
            vec![b1]
        );
        assert!(JumpThreadPass::terminator_targets(&body.blocks[b1].terminator).is_empty());

        // 2. Non-0/1 single-arm switch on bool -> otherwise value is None (hits _ => None)
        let mut b_nonbool = MirBody::new();
        b_nonbool.arg_count = 1;
        b_nonbool.locals.push(LocalData {
            name: "flag".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        let e = b_nonbool.entry;
        let mid = b_nonbool.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t1 = b_nonbool.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let t2 = b_nonbool.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b_nonbool.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(5, t1)],
            mid,
        ));
        b_nonbool.blocks[mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, t1)],
            t2,
        ));
        JumpThreadPass::sync_outgoing_edges(&mut b_nonbool, e);
        JumpThreadPass::sync_outgoing_edges(&mut b_nonbool, mid);
        assert!(!JumpThreadPass.run(&mut b_nonbool));
    }

    #[test]
    fn jump_thread_edge_branches_helpers() {
        use izel_mir::LocalData;
        use std::collections::HashSet;
        // rvalue_reads_local: Binary where neither lhs nor rhs reads target local
        let rv = Rvalue::Binary(
            izel_mir::BinOp::Add,
            Operand::Copy(Local(1)),
            Operand::Copy(Local(2)),
        );
        assert!(!JumpThreadPass::rvalue_reads_local(&rv, Local(0)));

        // resolve_incoming_local: non-Phi inst, other-dst Phi, duplicate pred same/diff local
        let mut body = MirBody::new();
        for i in 0..4 {
            body.locals.push(LocalData {
                name: format!("l{}", i),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let e = body.entry;
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Phi(Local(3), vec![(e, Local(1))]),
                Instruction::Phi(Local(0), vec![(e, Local(1)), (e, Local(1))]),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        assert_eq!(
            JumpThreadPass::resolve_incoming_local(&body, mid, e, Local(0)),
            Some(Local(1))
        );
        body.blocks[mid]
            .instructions
            .push(Instruction::Phi(Local(0), vec![(e, Local(2))]));
        assert_eq!(
            JumpThreadPass::resolve_incoming_local(&body, mid, e, Local(0)),
            None
        );

        // target_reaches_mid_through_threadable: diamond/cycle hits visited guards
        let mut b2 = MirBody::new();
        b2.locals.push(LocalData {
            name: "c".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        let m0 = b2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let m1 = b2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let m2 = b2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let exit = b2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b2.blocks[m1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, m2), (2, m2)],
            m1,
        ));
        b2.blocks[m2].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, m1)],
            exit,
        ));
        assert!(!JumpThreadPass::target_reaches_mid_through_threadable(
            &b2, m1, m0
        ));

        // eval_local_at_block_exit: mut_borrowed src, cyclic copy, Call/Phi defining local
        let mut b3 = MirBody::new();
        for i in 0..3 {
            b3.locals.push(LocalData {
                name: format!("v{}", i),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let bb = b3.entry;
        let mut mut_b = HashSet::new();
        mut_b.insert(Local(1));
        b3.blocks[bb].instructions = vec![Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Copy(Local(1))),
        )];
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(&b3, bb, Local(0), &mut_b),
            None
        );

        b3.blocks[bb].instructions = vec![Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Copy(Local(0))),
        )];
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(
                &b3,
                bb,
                Local(0),
                &std::collections::HashSet::new()
            ),
            None
        );

        b3.blocks[bb].instructions =
            vec![Instruction::Call(Some(Local(0)), "f".to_string(), vec![])];
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(
                &b3,
                bb,
                Local(0),
                &std::collections::HashSet::new()
            ),
            None
        );

        b3.blocks[bb].instructions = vec![Instruction::Phi(Local(0), vec![])];
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(
                &b3,
                bb,
                Local(0),
                &std::collections::HashSet::new()
            ),
            None
        );
    }

    #[test]
    fn test_v0302_jump_thread_remaining_guards() {
        // 1) Diamond in target_reaches_mid_through_threadable so `!visited.insert(cur)` triggers (L244-245)
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "c".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let e = body.entry;
        let left = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, left)],
            right,
        ));
        body.blocks[left].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, join)],
            join,
        ));
        body.blocks[right].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, join)],
            join,
        ));
        let unrelated_mid = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        assert!(!JumpThreadPass::target_reaches_mid_through_threadable(
            &body,
            e,
            unrelated_mid
        ));

        // 2) pick_safe_thread_target: target == mid, !is_target_phi_safe, and missing Phi incoming
        let mut body2 = MirBody::new();
        body2.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body2.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let p = body2.entry;
        let mid_self = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let mid_nophi = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![Instruction::Phi(Local(0), vec![])],
            terminator: None,
        });
        let dst = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Phi(Local(1), vec![(p, Local(0)), (mid_self, Local(0))]),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        body2.blocks[p].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        body2.blocks[p].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid_self), (2, mid_nophi)],
            p,
        ));
        body2.blocks[mid_self].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid_self), (2, dst)],
            dst,
        ));
        body2.blocks[mid_nophi].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, dst)],
            dst,
        ));
        assert!(JumpThreadPass::pick_safe_thread_target(&body2, p, mid_self, 1).is_none());
        assert!(JumpThreadPass::pick_safe_thread_target(&body2, p, mid_self, 2).is_none());
        assert!(!JumpThreadPass.run(&mut body2));

        // 3) Goto(mid) where resolve_incoming_local returns None (L402-404)
        let mut body3 = MirBody::new();
        body3.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let p3 = body3.entry;
        let m3 = body3.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![Instruction::Phi(Local(0), vec![])],
            terminator: Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, p3)],
                p3,
            )),
        });
        body3.blocks[p3].terminator = Some(Terminator::Goto(m3));
        assert!(!JumpThreadPass.run(&mut body3));
    }

    #[test]
    fn wave6_jump_thread_remaining_branches() {
        use izel_mir::{BasicBlock, Constant, LocalData, Operand, Rvalue, Terminator};
        use izel_typeck::type_system::{PrimType, Type};

        let mk_local = || LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        };

        // 1. Diamond CFG in reaches_mid -> `!visited.insert(cur)` true (L244 T)
        let mut body = MirBody::new();
        body.arg_count = 1;
        body.locals.push(mk_local());
        body.locals.push(mk_local());
        let entry = body.entry;
        let a = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let c = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, a)],
            b,
        ));
        body.blocks[a].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, c)],
            c,
        ));
        body.blocks[b].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(2, c)],
            c,
        ));
        assert!(!JumpThreadPass::target_reaches_mid_through_threadable(
            &body, entry, mid
        ));

        // 2. eval_local_at_block_exit with Call to OTHER dst (L291 F)
        let mut b2 = MirBody::new();
        b2.arg_count = 1;
        b2.locals.push(mk_local());
        b2.locals.push(mk_local());
        let e2 = b2.entry;
        b2.blocks[e2].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        b2.blocks[e2]
            .instructions
            .push(Instruction::Call(Some(Local(1)), "foo".into(), vec![]));
        let empty_set = std::collections::HashSet::new();
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(&b2, e2, Local(0), &empty_set),
            Some(7)
        );

        // 3. add_phi_incoming_from_mid without mid entry (L371 F) & prune_phi_pred_if_disconnected with non-Phi (L383 F)
        let mut b3 = MirBody::new();
        b3.arg_count = 1;
        b3.locals.push(mk_local());
        let p = b3.entry;
        let m = b3.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            )],
            terminator: Some(Terminator::Return(None)),
        });
        let t = b3.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(Local(0), vec![(p, Local(0))])],
            terminator: Some(Terminator::Return(None)),
        });
        b3.blocks[p].terminator = Some(Terminator::Return(None));
        JumpThreadPass::add_phi_incoming_from_mid(&mut b3, m, p, t);
        JumpThreadPass::prune_phi_pred_if_disconnected(&mut b3, p, m);

        // 4. otherwise arm threading with non-bool local (L487 F) and >1 arms (L488 F)
        let mut b4 = MirBody::new();
        b4.arg_count = 1;
        b4.locals.push(mk_local());
        let pred = b4.entry;
        let mid4 = b4.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t_a = b4.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let t_b = b4.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b4.blocks[pred].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, mid4), (2, t_a)],
            mid4,
        ));
        b4.blocks[mid4].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, t_a)],
            t_b,
        ));
        let _ = JumpThreadPass.run(&mut b4);
    }

    #[test]
    fn wave7_jump_thread_remaining_branches() {
        // 1. L244: diamond of threadable blocks (s0 -> s1, s2; s1 -> s3; s2 -> s3; none reaches mid)
        let mut b_dia = MirBody::new();
        b_dia.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "c".into(),
        });
        let mid = b_dia.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let s0 = b_dia.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let s1 = b_dia.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let s2 = b_dia.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let s3 = b_dia.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b_dia.blocks[s0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, s1)],
            s2,
        ));
        b_dia.blocks[s1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, s3)],
            s3,
        ));
        b_dia.blocks[s2].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, s3)],
            s3,
        ));
        assert!(!JumpThreadPass::target_reaches_mid_through_threadable(
            &b_dia, s0, mid
        ));

        // 2. L320: pick_safe_thread_target on non-SwitchInt mid returns None
        assert_eq!(
            JumpThreadPass::pick_safe_thread_target(&b_dia, s0, mid, 0),
            None
        );

        // 3. L371: add_phi_incoming_from_mid when target's Phi has no entry for mid
        let mut b_phi = MirBody::new();
        b_phi.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "x".into(),
        });
        let p0 = b_phi.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let p1 = b_phi.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let p2 = b_phi.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(Local(0), vec![(p0, Local(0))])],
            terminator: Some(Terminator::Return(None)),
        });
        JumpThreadPass::add_phi_incoming_from_mid(&mut b_phi, p2, p1, p2);

        // 4. L291: Call(Some(other_local), ...) in pred does not clobber local
        let mut b_call = MirBody::new();
        b_call.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "a".into(),
        });
        b_call.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "b".into(),
        });
        let pred = b_call.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(Some(Local(1)), "foo".into(), vec![]),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        assert_eq!(
            JumpThreadPass::eval_local_at_block_exit(
                &b_call,
                pred,
                Local(0),
                &std::collections::HashSet::new()
            ),
            Some(1)
        );

        // 5. L454/L483: SwitchInt arm & otherwise pointing to mid with Phi missing pred
        let mut b_miss = MirBody::new();
        b_miss.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool),
            name: "c".into(),
        });
        b_miss.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "p".into(),
        });
        let m_pred = b_miss.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let m_other = b_miss.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let m_mid = b_miss.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(Local(1), vec![(m_other, Local(1))])],
            terminator: None,
        });
        let m_end = b_miss.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b_miss.blocks[m_pred].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, m_mid)],
            m_mid,
        ));
        b_miss.blocks[m_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, m_end)],
            m_end,
        ));
        assert!(!JumpThreadPass.run(&mut b_miss));

        // 6. L488 (arms.len() != 1 on bool SwitchInt) & L507 (otherwise pick_safe_thread_target == None)
        let mut b_two = MirBody::new();
        b_two.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool),
            name: "c".into(),
        });
        let t_pred = b_two.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            )],
            terminator: None,
        });
        let t_mid = b_two.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let t_end = b_two.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b_two.blocks[t_pred].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, t_end), (1, t_end)],
            t_mid,
        ));
        // t_mid loops to itself on key 1 so pick_safe_thread_target returns None!
        b_two.blocks[t_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, t_mid)],
            t_end,
        ));
        assert!(!JumpThreadPass.run(&mut b_two));
    }

    #[test]
    fn wave8_jump_thread_remaining_branches() {
        // L244 T / L245: cycle b0 -> b1 -> b0
        // L282 F / L285: copy chain l2 = copy l1; l1 = const 1
        // L291 F: Call(Some(other), ...) where other != local
        // L367 F: non-Phi instruction in target block alongside Phi
        let mut body = MirBody::new();
        for name in ["a", "b", "other"] {
            body.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(PrimType::I64),
            });
        }
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_end = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(0)))),
                Instruction::Phi(Local(0), vec![(b_mid, Local(0))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Call(Some(Local(2)), "noop".into(), vec![]),
            Instruction::Phi(Local(2), vec![]),
        ];
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, b_mid)],
            b1,
        ));
        body.blocks[b1].terminator = Some(Terminator::Goto(b0));
        body.blocks[b_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, b_end)],
            b0,
        ));
        body.blocks
            .add_edge(b0, b_mid, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b1, ControlFlow::Conditional(false));
        body.blocks.add_edge(b1, b0, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_mid, b_end, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_mid, b0, ControlFlow::Conditional(false));
        let _ = JumpThreadPass.run(&mut body);
    }

    #[test]
    fn wave10_jump_thread_remaining_branches() {
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
            let b0 = body.entry;
            let b_mid = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_a = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_b = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_c = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_join = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_end = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(None)),
            });
            body.blocks[b0].instructions = vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            )];
            body.blocks[b0].terminator = Some(Terminator::Goto(b_mid));
            body.blocks[b_mid].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_a)],
                b_end,
            ));
            body.blocks[b_a].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_join)],
                b_b,
            ));
            body.blocks[b_b].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_join)],
                b_c,
            ));
            body.blocks[b_c].terminator = Some(Terminator::Return(None));
            body.blocks[b_join].terminator = Some(Terminator::Return(None));
            for (u, v) in [
                (b0, b_mid),
                (b_mid, b_a),
                (b_mid, b_end),
                (b_a, b_join),
                (b_a, b_b),
                (b_b, b_join),
                (b_b, b_c),
            ] {
                body.blocks.add_edge(u, v, ControlFlow::Unconditional);
            }
            let _ = JumpThreadPass.run(&mut body);
        }

        {
            let mut body = MirBody::new();
            for _ in 0..4 {
                body.locals.push(LocalData {
                    ty: Type::Prim(PrimType::I64),
                    name: String::new(),
                });
            }
            let b0 = body.entry;
            let b_mid = body.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Phi(
                    Local(1),
                    vec![(b0, Local(0)), (b0, Local(2))],
                )],
                terminator: None,
            });
            let b_end = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(None)),
            });
            body.blocks[b0].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(Some(Local(3)), "noop".into(), vec![]),
            ];
            body.blocks[b0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_mid)],
                b_mid,
            ));
            body.blocks[b_mid].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(1)),
                vec![(1, b_end)],
                b_end,
            ));
            body.blocks
                .add_edge(b0, b_mid, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(b_mid, b_end, ControlFlow::Conditional(true));
            let _ = JumpThreadPass.run(&mut body);
        }

        {
            let mut body = MirBody::new();
            for _ in 0..3 {
                body.locals.push(LocalData {
                    ty: Type::Prim(PrimType::I64),
                    name: String::new(),
                });
            }
            let b0 = body.entry;
            let b_mid = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_end = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(None)),
            });
            body.blocks[b0].instructions = vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Copy(Local(1)))),
                Instruction::Call(Some(Local(2)), "noop".into(), vec![]),
            ];
            body.blocks[b0].terminator = Some(Terminator::Goto(b_mid));
            let b_other = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(None)),
            });
            body.blocks[b_mid].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, b_end)],
                b_other,
            ));
            body.blocks.add_edge(b0, b_mid, ControlFlow::Unconditional);
            body.blocks
                .add_edge(b_mid, b_end, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(b_mid, b_other, ControlFlow::Conditional(false));
            let _ = JumpThreadPass.run(&mut body);
        }
    }

    #[test]
    fn test_w11d_jump_thread_call_and_phi_different_dst() {
        let mut body = MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "flag".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "other".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let l0 = Local(0);
        let l1 = Local(1);
        let b_mid = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_then = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                1,
            ))))),
        });
        let b_else = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        });
        let b_entry = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(l0, Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(Some(l1), "noop".to_string(), vec![]),
                Instruction::Phi(l1, vec![]),
            ],
            terminator: Some(Terminator::Goto(b_mid)),
        });
        body.entry = b_entry;
        body.blocks[b_mid].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(l0),
            vec![(1, b_then)],
            b_else,
        ));
        body.blocks
            .add_edge(b_entry, b_mid, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_mid, b_then, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_mid, b_else, ControlFlow::Conditional(false));
        assert!(JumpThreadPass.run(&mut body));
    }

    #[test]
    fn test_v0960_jump_thread_rvalue_reads_local_array() {
        assert!(JumpThreadPass::rvalue_reads_local(
            &Rvalue::Array(vec![Operand::Copy(Local(1))]),
            Local(1)
        ));
        assert!(!JumpThreadPass::rvalue_reads_local(
            &Rvalue::Array(vec![Operand::Constant(Constant::Int(1))]),
            Local(1)
        ));
    }
}
