use std::collections::{HashMap, HashSet};

use crate::pass::Pass;
use izel_mir::{
    BinOp, BlockId, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
    Terminator, UnOp,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstVal {
    Int(i128),
    Bool(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lattice {
    Top,
    Const(ConstVal),
    Overdefined,
}

impl Lattice {
    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Lattice::Top, x) | (x, Lattice::Top) => x,
            (Lattice::Const(a), Lattice::Const(b)) if a == b => Lattice::Const(a),
            _ => Lattice::Overdefined,
        }
    }
}

/// Sound Sparse Conditional Constant Propagation (SCCP) pass for MIR.
///
/// Combines lattice-based constant propagation across single-definition (SSA) locals,
/// `Phi` nodes, and conditional `SwitchInt` branches in a single fixed-point analysis:
/// - Function parameters (`0..arg_count`), address-taken locals (`Rvalue::Ref`),
///   `Call` destinations, and multi-definition locals are conservatively `Overdefined`.
/// - `Phi` nodes only merge values from **executable** incoming CFG edges.
/// - Constant `SwitchInt` discriminants fold to `Terminator::Goto(target)` and prune
///   non-taken CFG edges; single-executable-edge `Phi` nodes collapse to `Assign`.
pub struct SccpPass;

impl SccpPass {
    fn collect_non_ssa_locals(body: &MirBody) -> HashSet<Local> {
        let mut non_ssa = HashSet::new();
        let mut def_counts: HashMap<Local, usize> = HashMap::new();

        // Parameters 0..arg_count enter with unknown runtime values.
        for idx in 0..body.arg_count {
            non_ssa.insert(Local(idx));
        }

        for bid in body.blocks.node_indices() {
            for inst in &body.blocks[bid].instructions {
                match inst {
                    Instruction::Assign(dst, rv) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                        if let Rvalue::Ref(local, _) = rv {
                            non_ssa.insert(*local);
                        }
                    }
                    Instruction::Phi(dst, _) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                    }
                    Instruction::Call(Some(d), _, _) => {
                        non_ssa.insert(*d);
                        *def_counts.entry(*d).or_insert(0) += 1;
                    }
                    _ => {}
                }
            }
        }

        for (local, count) in def_counts {
            if count > 1 {
                non_ssa.insert(local);
            }
        }

        non_ssa
    }

    fn int_prim_info(body: &MirBody, local: Local) -> Option<(u32, bool)> {
        let data = body.locals.get(local.0)?;
        Some((data.int_bit_width()?, !data.is_unsigned_integer()))
    }

    fn local_types_compatible(locals: &[LocalData], src: Local, dst: Local) -> bool {
        match (locals.get(src.0), locals.get(dst.0)) {
            (Some(s), Some(d)) => s.ty == d.ty,
            _ => false,
        }
    }

    fn wrap_lattice_for_local(body: &MirBody, dst: Local, val: Lattice) -> Lattice {
        match val {
            Lattice::Const(ConstVal::Int(v)) => match Self::int_prim_info(body, dst) {
                Some((bits, signed)) => Self::wrap_const(v, bits, signed),
                None => Lattice::Overdefined,
            },
            other => other,
        }
    }

    fn wrap_int(v: i128, bits: u32, signed: bool) -> Option<i128> {
        match (bits, signed) {
            (8, true) => Some((v as i8) as i128),
            (16, true) => Some((v as i16) as i128),
            (32, true) => Some((v as i32) as i128),
            (64, true) => Some((v as i64) as i128),
            (128, true) => Some(v),
            (8, false) => Some((v as u8) as i128),
            (16, false) => Some((v as u16) as i128),
            (32, false) => Some((v as u32) as i128),
            (64, false) => Some((v as u64) as i128),
            (128, false) if v >= 0 => Some(v),
            (128, false) => None,
            _ => Some(v),
        }
    }

    fn wrap_const(v: i128, bits: u32, signed: bool) -> Lattice {
        match Self::wrap_int(v, bits, signed) {
            Some(wrapped) => Lattice::Const(ConstVal::Int(wrapped)),
            None => Lattice::Overdefined,
        }
    }

    fn signed_min(bits: u32) -> i128 {
        match bits {
            8 => i8::MIN as i128,
            16 => i16::MIN as i128,
            32 => i32::MIN as i128,
            64 => i64::MIN as i128,
            _ => i128::MIN,
        }
    }

    fn eval_operand(op: &Operand, lattice: &HashMap<Local, Lattice>) -> Lattice {
        match op {
            Operand::Constant(Constant::Int(v)) => Lattice::Const(ConstVal::Int(*v)),
            Operand::Constant(Constant::Bool(b)) => Lattice::Const(ConstVal::Bool(*b)),
            Operand::Constant(_) => Lattice::Overdefined,
            Operand::Copy(local) | Operand::Move(local) => {
                *lattice.get(local).unwrap_or(&Lattice::Top)
            }
        }
    }

    fn const_fits(v: i128, bits: u32, signed: bool) -> bool {
        Self::wrap_int(v, bits, signed) == Some(v)
    }

    fn eval_unary(
        op: UnOp,
        inner: Lattice,
        body: &MirBody,
        dst: Local,
        inner_op: &Operand,
    ) -> Lattice {
        match inner {
            Lattice::Top => Lattice::Top,
            Lattice::Overdefined => Lattice::Overdefined,
            Lattice::Const(ConstVal::Bool(b)) => match op {
                UnOp::Not => Lattice::Const(ConstVal::Bool(!b)),
                UnOp::Neg => Lattice::Overdefined,
            },
            Lattice::Const(ConstVal::Int(v)) => {
                let Some((bits, signed)) = Self::int_prim_info(body, dst) else {
                    return Lattice::Overdefined;
                };
                let src_info = match inner_op {
                    Operand::Copy(l) | Operand::Move(l) => Self::int_prim_info(body, *l),
                    _ => None,
                };
                if src_info.is_some_and(|si| si != (bits, signed))
                    || (src_info.is_none() && !Self::const_fits(v, bits, signed))
                {
                    return Lattice::Overdefined;
                }
                let Some(w) = Self::wrap_int(v, bits, signed) else {
                    return Lattice::Overdefined;
                };
                match op {
                    UnOp::Neg => Self::wrap_const(w.wrapping_neg(), bits, signed),
                    UnOp::Not => Self::wrap_const(!w, bits, signed),
                }
            }
        }
    }

    fn eval_binary(
        op: BinOp,
        lhs: Lattice,
        rhs: Lattice,
        body: &MirBody,
        dst: Local,
        lhs_op: &Operand,
        rhs_op: &Operand,
    ) -> Lattice {
        if matches!(lhs, Lattice::Overdefined) || matches!(rhs, Lattice::Overdefined) {
            return Lattice::Overdefined;
        }
        let (Lattice::Const(lv), Lattice::Const(rv)) = (lhs, rhs) else {
            return Lattice::Top;
        };

        match (lv, rv) {
            (ConstVal::Bool(a), ConstVal::Bool(b)) => match op {
                BinOp::Eq => Lattice::Const(ConstVal::Bool(a == b)),
                BinOp::Ne => Lattice::Const(ConstVal::Bool(a != b)),
                BinOp::BitAnd => Lattice::Const(ConstVal::Bool(a && b)),
                BinOp::BitOr => Lattice::Const(ConstVal::Bool(a || b)),
                BinOp::BitXor => Lattice::Const(ConstVal::Bool(a ^ b)),
                _ => Lattice::Overdefined,
            },
            (ConstVal::Int(a), ConstVal::Int(b)) => {
                let l_info = match lhs_op {
                    Operand::Copy(l) | Operand::Move(l) => Self::int_prim_info(body, *l),
                    _ => None,
                };
                let r_info = match rhs_op {
                    Operand::Copy(r) | Operand::Move(r) => Self::int_prim_info(body, *r),
                    _ => None,
                };
                // For comparisons, infer width/signedness from typed local operands (never truncating
                // wider/unsigned values to i32); if both are raw constants, compare directly as i128.
                let (bits, signed) = match op {
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        match (l_info, r_info) {
                            (Some(li), Some(ri)) if li == ri => li,
                            (Some(_), Some(_)) => return Lattice::Overdefined,
                            (Some(info), None) => {
                                if !Self::const_fits(b, info.0, info.1) {
                                    return Lattice::Overdefined;
                                }
                                info
                            }
                            (None, Some(info)) => {
                                if !Self::const_fits(a, info.0, info.1) {
                                    return Lattice::Overdefined;
                                }
                                info
                            }
                            (None, None) => (128, true),
                        }
                    }
                    _ => match Self::int_prim_info(body, dst) {
                        Some(info) => {
                            if l_info.is_some_and(|li| li != info)
                                || r_info.is_some_and(|ri| ri != info)
                                || (l_info.is_none() && !Self::const_fits(a, info.0, info.1))
                                || (r_info.is_none() && !Self::const_fits(b, info.0, info.1))
                            {
                                return Lattice::Overdefined;
                            }
                            info
                        }
                        None => return Lattice::Overdefined,
                    },
                };

                let (Some(wa), Some(wb)) = (
                    Self::wrap_int(a, bits, signed),
                    Self::wrap_int(b, bits, signed),
                ) else {
                    return Lattice::Overdefined;
                };

                match op {
                    BinOp::Add => Self::wrap_const(wa.wrapping_add(wb), bits, signed),
                    BinOp::Sub => Self::wrap_const(wa.wrapping_sub(wb), bits, signed),
                    BinOp::Mul => Self::wrap_const(wa.wrapping_mul(wb), bits, signed),
                    BinOp::Div => {
                        if wb == 0 || (signed && wa == Self::signed_min(bits) && wb == -1) {
                            Lattice::Overdefined
                        } else if signed {
                            Self::wrap_const(wa / wb, bits, true)
                        } else {
                            let res = ((wa as u128) / (wb as u128)) as i128;
                            Self::wrap_const(res, bits, false)
                        }
                    }
                    BinOp::Rem => {
                        if wb == 0 || (signed && wa == Self::signed_min(bits) && wb == -1) {
                            Lattice::Overdefined
                        } else if signed {
                            Self::wrap_const(wa % wb, bits, true)
                        } else {
                            let res = ((wa as u128) % (wb as u128)) as i128;
                            Self::wrap_const(res, bits, false)
                        }
                    }
                    BinOp::BitAnd => Self::wrap_const(wa & wb, bits, signed),
                    BinOp::BitOr => Self::wrap_const(wa | wb, bits, signed),
                    BinOp::BitXor => Self::wrap_const(wa ^ wb, bits, signed),
                    BinOp::Shl => {
                        if wb < 0 || wb >= bits as i128 {
                            return Lattice::Overdefined;
                        }
                        let sh = wb as u32;
                        Self::wrap_const(wa.wrapping_shl(sh), bits, signed)
                    }
                    BinOp::Shr => {
                        if wb < 0 || wb >= bits as i128 {
                            return Lattice::Overdefined;
                        }
                        let sh = wb as u32;
                        let res = if signed {
                            wa.wrapping_shr(sh)
                        } else {
                            ((wa as u128).wrapping_shr(sh)) as i128
                        };
                        Self::wrap_const(res, bits, signed)
                    }
                    BinOp::Eq => Lattice::Const(ConstVal::Bool(wa == wb)),
                    BinOp::Ne => Lattice::Const(ConstVal::Bool(wa != wb)),
                    BinOp::Lt => Lattice::Const(ConstVal::Bool(if signed {
                        wa < wb
                    } else {
                        (wa as u128) < (wb as u128)
                    })),
                    BinOp::Le => Lattice::Const(ConstVal::Bool(if signed {
                        wa <= wb
                    } else {
                        (wa as u128) <= (wb as u128)
                    })),
                    BinOp::Gt => Lattice::Const(ConstVal::Bool(if signed {
                        wa > wb
                    } else {
                        (wa as u128) > (wb as u128)
                    })),
                    BinOp::Ge => Lattice::Const(ConstVal::Bool(if signed {
                        wa >= wb
                    } else {
                        (wa as u128) >= (wb as u128)
                    })),
                }
            }
            _ => Lattice::Overdefined,
        }
    }

    fn const_to_switch_key(c: ConstVal) -> Option<u128> {
        match c {
            ConstVal::Bool(b) => Some(u128::from(b)),
            ConstVal::Int(v) if v >= 0 => Some(v as u128),
            ConstVal::Int(_) => None,
        }
    }

    fn const_to_operand(c: ConstVal) -> Operand {
        match c {
            ConstVal::Int(v) => Operand::Constant(Constant::Int(v)),
            ConstVal::Bool(b) => Operand::Constant(Constant::Bool(b)),
        }
    }

    fn substitute_operand(op: &mut Operand, lattice: &HashMap<Local, Lattice>) -> bool {
        if let Operand::Copy(local) = *op {
            if let Some(Lattice::Const(c)) = lattice.get(&local) {
                *op = Self::const_to_operand(*c);
                return true;
            }
        }
        false
    }
}

impl Pass<MirBody> for SccpPass {
    fn name(&self) -> &'static str {
        "sccp"
    }

    fn run(&self, body: &mut MirBody) -> bool {
        if body.blocks.node_count() == 0 {
            return false;
        }

        let non_ssa = Self::collect_non_ssa_locals(body);
        let mut lattice: HashMap<Local, Lattice> = HashMap::new();
        for &l in &non_ssa {
            lattice.insert(l, Lattice::Overdefined);
        }

        let mut reachable_blocks: HashSet<BlockId> = HashSet::new();
        let mut exec_edges: HashSet<(BlockId, BlockId)> = HashSet::new();
        reachable_blocks.insert(body.entry);

        // Fixed-point propagation over reachable blocks, executable edges, and SSA lattice values.
        const MAX_ITERS: usize = 256;
        let mut converged = false;
        for _ in 0..MAX_ITERS {
            let mut iter_changed = false;
            let current_blocks: Vec<BlockId> = reachable_blocks.iter().copied().collect();

            for bid in current_blocks {
                // 1. Evaluate instructions in reachable block.
                for inst in &body.blocks[bid].instructions {
                    match inst {
                        Instruction::Phi(dst, incoming) => {
                            if non_ssa.contains(dst) {
                                continue;
                            }
                            let mut val = Lattice::Top;
                            for (pred, src) in incoming {
                                if exec_edges.contains(&(*pred, bid)) {
                                    let src_val =
                                        if Self::local_types_compatible(&body.locals, *src, *dst) {
                                            *lattice.get(src).unwrap_or(&Lattice::Top)
                                        } else {
                                            Lattice::Overdefined
                                        };
                                    val = val.meet(src_val);
                                }
                            }
                            let val = Self::wrap_lattice_for_local(body, *dst, val);
                            let prev = *lattice.get(dst).unwrap_or(&Lattice::Top);
                            let next = prev.meet(val);
                            if next != prev {
                                lattice.insert(*dst, next);
                                iter_changed = true;
                            }
                        }
                        Instruction::Assign(dst, rv) => {
                            if non_ssa.contains(dst) {
                                continue;
                            }
                            let val = match rv {
                                Rvalue::Use(op) => match op {
                                    Operand::Copy(src) | Operand::Move(src)
                                        if !Self::local_types_compatible(
                                            &body.locals,
                                            *src,
                                            *dst,
                                        ) =>
                                    {
                                        Lattice::Overdefined
                                    }
                                    _ => Self::wrap_lattice_for_local(
                                        body,
                                        *dst,
                                        Self::eval_operand(op, &lattice),
                                    ),
                                },
                                Rvalue::Unary(op, inner) => {
                                    let iv = Self::eval_operand(inner, &lattice);
                                    Self::eval_unary(*op, iv, body, *dst, inner)
                                }
                                Rvalue::Binary(op, lhs, rhs) => {
                                    let lv = Self::eval_operand(lhs, &lattice);
                                    let rv = Self::eval_operand(rhs, &lattice);
                                    Self::eval_binary(*op, lv, rv, body, *dst, lhs, rhs)
                                }
                                Rvalue::Ref(_, _) | Rvalue::Cast(_, _) | Rvalue::Array(_) => {
                                    Lattice::Overdefined
                                }
                            };
                            let prev = *lattice.get(dst).unwrap_or(&Lattice::Top);
                            let next = prev.meet(val);
                            if next != prev {
                                lattice.insert(*dst, next);
                                iter_changed = true;
                            }
                        }
                        _ => {}
                    }
                }

                // 2. Evaluate terminator to discover executable CFG edges.
                if let Some(term) = &body.blocks[bid].terminator {
                    match term {
                        Terminator::Goto(target) => {
                            if exec_edges.insert((bid, *target)) {
                                iter_changed = true;
                            }
                            if reachable_blocks.insert(*target) {
                                iter_changed = true;
                            }
                        }
                        Terminator::SwitchInt(discr, targets, otherwise) => {
                            match Self::eval_operand(discr, &lattice) {
                                Lattice::Const(c) => {
                                    if let Some(key) = Self::const_to_switch_key(c) {
                                        let chosen = targets
                                            .iter()
                                            .find(|(v, _)| *v == key)
                                            .map(|(_, t)| *t)
                                            .unwrap_or(*otherwise);
                                        if exec_edges.insert((bid, chosen)) {
                                            iter_changed = true;
                                        }
                                        if reachable_blocks.insert(chosen) {
                                            iter_changed = true;
                                        }
                                    } else {
                                        for (_, t) in targets {
                                            if exec_edges.insert((bid, *t)) {
                                                iter_changed = true;
                                            }
                                            if reachable_blocks.insert(*t) {
                                                iter_changed = true;
                                            }
                                        }
                                        if exec_edges.insert((bid, *otherwise)) {
                                            iter_changed = true;
                                        }
                                        if reachable_blocks.insert(*otherwise) {
                                            iter_changed = true;
                                        }
                                    }
                                }
                                Lattice::Overdefined => {
                                    for (_, t) in targets {
                                        if exec_edges.insert((bid, *t)) {
                                            iter_changed = true;
                                        }
                                        if reachable_blocks.insert(*t) {
                                            iter_changed = true;
                                        }
                                    }
                                    if exec_edges.insert((bid, *otherwise)) {
                                        iter_changed = true;
                                    }
                                    if reachable_blocks.insert(*otherwise) {
                                        iter_changed = true;
                                    }
                                }
                                Lattice::Top => {}
                            }
                        }
                        Terminator::Return(_) | Terminator::Abort => {}
                    }
                }
            }

            if !iter_changed {
                converged = true;
                break;
            }
        }
        if !converged {
            return false;
        }

        // Conservative safety check: if any reachable SwitchInt still has a Top discriminant
        // (e.g. from an uninitialized local), bail out of CFG pruning to avoid dropping live paths.
        let mut has_unresolved_switch = false;
        for &bid in &reachable_blocks {
            if let Some(Terminator::SwitchInt(discr, _, _)) = &body.blocks[bid].terminator {
                if matches!(Self::eval_operand(discr, &lattice), Lattice::Top) {
                    has_unresolved_switch = true;
                    break;
                }
            }
        }
        if has_unresolved_switch {
            return false;
        }

        // Rewrite phase: substitute proven constants and fold constant SwitchInt / single-edge Phi.
        let mut changed = false;
        let reachable_list: Vec<BlockId> = reachable_blocks.iter().copied().collect();

        for bid in reachable_list {
            let mut phi_defs: HashSet<Local> = HashSet::new();
            let mut phi_uses: HashSet<Local> = HashSet::new();
            for inst in &body.blocks[bid].instructions {
                if let Instruction::Phi(dst, incoming) = inst {
                    phi_defs.insert(*dst);
                    for (pred, src) in incoming {
                        if exec_edges.contains(&(*pred, bid)) {
                            phi_uses.insert(*src);
                        }
                    }
                }
            }

            let insts = &mut body.blocks[bid].instructions;
            for inst in insts.iter_mut() {
                match inst {
                    Instruction::Phi(dst, incoming) => {
                        let orig_len = incoming.len();
                        incoming.retain(|(pred, _)| exec_edges.contains(&(*pred, bid)));
                        if incoming.len() != orig_len {
                            changed = true;
                        }
                        if phi_uses.contains(dst) {
                            continue;
                        }
                        if incoming.len() == 1 {
                            let src = incoming[0].1;
                            if !phi_defs.contains(&src)
                                && Self::local_types_compatible(&body.locals, src, *dst)
                            {
                                let replacement = match lattice.get(&src) {
                                    Some(Lattice::Const(c)) => Self::const_to_operand(*c),
                                    _ => Operand::Copy(src),
                                };
                                *inst = Instruction::Assign(*dst, Rvalue::Use(replacement));
                                changed = true;
                            }
                        } else if let Some(Lattice::Const(c)) = lattice.get(dst) {
                            *inst =
                                Instruction::Assign(*dst, Rvalue::Use(Self::const_to_operand(*c)));
                            changed = true;
                        }
                    }
                    Instruction::Assign(dst, rv) => {
                        // Do not rewrite the constant-defining assignment to itself if already constant.
                        if let Some(Lattice::Const(c)) = lattice.get(dst) {
                            let desired = Rvalue::Use(Self::const_to_operand(*c));
                            if *rv != desired {
                                *rv = desired;
                                changed = true;
                            }
                            continue;
                        }
                        match rv {
                            Rvalue::Use(op) | Rvalue::Unary(_, op) => {
                                if Self::substitute_operand(op, &lattice) {
                                    changed = true;
                                }
                            }
                            Rvalue::Binary(_, lhs, rhs) => {
                                if Self::substitute_operand(lhs, &lattice) {
                                    changed = true;
                                }
                                if Self::substitute_operand(rhs, &lattice) {
                                    changed = true;
                                }
                            }
                            Rvalue::Cast(op, _) => {
                                if Self::substitute_operand(op, &lattice) {
                                    changed = true;
                                }
                            }
                            Rvalue::Array(ops) => {
                                for op in ops.iter_mut() {
                                    if Self::substitute_operand(op, &lattice) {
                                        changed = true;
                                    }
                                }
                            }
                            Rvalue::Ref(_, _) => {}
                        }
                    }
                    Instruction::Call(_, _, args) => {
                        for arg in args.iter_mut() {
                            if Self::substitute_operand(arg, &lattice) {
                                changed = true;
                            }
                        }
                    }
                    Instruction::Assert(op, _) => {
                        if Self::substitute_operand(op, &lattice) {
                            changed = true;
                        }
                    }
                    _ => {}
                }
            }

            // Fold constant SwitchInt and substitute constant Return operand.
            let mut fold_target: Option<BlockId> = None;
            if let Some(term) = &mut body.blocks[bid].terminator {
                match term {
                    Terminator::SwitchInt(discr, targets, otherwise) => {
                        if let Lattice::Const(c) = Self::eval_operand(discr, &lattice) {
                            if let Some(key) = Self::const_to_switch_key(c) {
                                let chosen = targets
                                    .iter()
                                    .find(|(v, _)| *v == key)
                                    .map(|(_, t)| *t)
                                    .unwrap_or(*otherwise);
                                *term = Terminator::Goto(chosen);
                                fold_target = Some(chosen);
                                changed = true;
                            } else if Self::substitute_operand(discr, &lattice) {
                                changed = true;
                            }
                        }
                    }
                    Terminator::Return(Some(op)) => {
                        if Self::substitute_operand(op, &lattice) {
                            changed = true;
                        }
                    }
                    _ => {}
                }
            }

            if let Some(chosen) = fold_target {
                let neighbors: Vec<BlockId> = body.blocks.neighbors(bid).collect();
                for dst in neighbors {
                    while let Some(edge) = body.blocks.find_edge(bid, dst) {
                        body.blocks.remove_edge(edge);
                    }
                }
                body.blocks
                    .add_edge(bid, chosen, ControlFlow::Unconditional);
            }
        }

        changed
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_mir::{BasicBlock, LocalData};
    use izel_typeck::type_system::{PrimType, Type};

    fn i32_local(name: &str) -> LocalData {
        LocalData {
            name: name.to_string(),
            ty: Type::Prim(PrimType::I32),
        }
    }

    fn bool_local(name: &str) -> LocalData {
        LocalData {
            name: name.to_string(),
            ty: Type::Prim(PrimType::Bool),
        }
    }

    #[test]
    fn sccp_folds_constant_branch_and_collapses_phi() {
        let mut body = MirBody::new();
        body.locals.push(i32_local("ret")); // 0
        body.locals.push(bool_local("cond")); // 1
        body.locals.push(i32_local("a")); // 2
        body.locals.push(i32_local("b")); // 3
        body.locals.push(i32_local("res")); // 4

        let entry = body.entry;
        let then_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Int(42))),
            )],
            terminator: None,
        });
        let else_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(3),
                Rvalue::Use(Operand::Constant(Constant::Int(99))),
            )],
            terminator: None,
        });
        let join_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(
                Local(4),
                vec![(then_bb, Local(2)), (else_bb, Local(3))],
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(4))))),
        });

        body.blocks[entry].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Lt,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        ));
        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(1)),
            vec![(1, then_bb)],
            else_bb,
        ));
        body.blocks[then_bb].terminator = Some(Terminator::Goto(join_bb));
        body.blocks[else_bb].terminator = Some(Terminator::Goto(join_bb));

        body.blocks
            .add_edge(entry, then_bb, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, else_bb, ControlFlow::Conditional(false));
        body.blocks
            .add_edge(then_bb, join_bb, ControlFlow::Unconditional);
        body.blocks
            .add_edge(else_bb, join_bb, ControlFlow::Unconditional);

        assert!(SccpPass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Goto(t)) if t == then_bb
        ));
        assert!(matches!(
            body.blocks[join_bb].instructions[0],
            Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(42))))
        ));
        assert!(matches!(
            body.blocks[join_bb].terminator,
            Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                42
            )))))
        ));
        // Fixed point on second run.
        assert!(!SccpPass.run(&mut body));
    }

    #[test]
    fn sccp_preserves_parameter_and_addr_taken_and_conflicting_phi() {
        let mut body = MirBody::new();
        body.arg_count = 1;
        body.locals.push(i32_local("param")); // 0 (arg)
        body.locals.push(i32_local("ret")); // 1
        body.locals.push(i32_local("a")); // 2
        body.locals.push(i32_local("b")); // 3
        body.locals.push(i32_local("merged")); // 4
        body.locals.push(i32_local("addr_var")); // 5
        body.locals.push(i32_local("ptr")); // 6

        let entry = body.entry;
        let then_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Int(10))),
            )],
            terminator: None,
        });
        let else_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(3),
                Rvalue::Use(Operand::Constant(Constant::Int(20))),
            )],
            terminator: None,
        });
        let join_bb = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(Local(4), vec![(then_bb, Local(2)), (else_bb, Local(3))]),
                Instruction::Assign(Local(5), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(Local(6), Rvalue::Ref(Local(5), true)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(BinOp::Add, Operand::Copy(Local(4)), Operand::Copy(Local(5))),
                ),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });

        body.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(0, else_bb)],
            then_bb,
        ));
        body.blocks[then_bb].terminator = Some(Terminator::Goto(join_bb));
        body.blocks[else_bb].terminator = Some(Terminator::Goto(join_bb));
        body.blocks
            .add_edge(entry, then_bb, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(entry, else_bb, ControlFlow::Conditional(false));
        body.blocks
            .add_edge(then_bb, join_bb, ControlFlow::Unconditional);
        body.blocks
            .add_edge(else_bb, join_bb, ControlFlow::Unconditional);

        // Both branches are executable, Phi merges 10 and 20 -> Overdefined, and Local(5) is addr-taken.
        assert!(!SccpPass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::SwitchInt(Operand::Copy(Local(0)), _, _))
        ));
        assert!(matches!(
            body.blocks[join_bb].instructions[0],
            Instruction::Phi(Local(4), _)
        ));
    }

    #[test]
    fn sccp_does_not_fold_trapping_div_by_zero() {
        let mut body = MirBody::new();
        body.locals.push(i32_local("ret"));
        body.locals.push(i32_local("q"));
        let entry = body.entry;
        body.blocks[entry].instructions = vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Constant(Constant::Int(10)),
                Operand::Constant(Constant::Int(0)),
            ),
        )];
        body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        assert!(!SccpPass.run(&mut body));
    }

    #[test]
    fn sccp_respects_unsigned_comparison_and_parallel_phi_guards() {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "u".to_string(),
            ty: Type::Prim(PrimType::U32),
        });
        body.locals.push(bool_local("cmp"));
        let entry = body.entry;
        body.blocks[entry].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(0x8000_0000))),
        ));
        body.blocks[entry].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Lt,
                Operand::Constant(Constant::Int(0)),
                Operand::Copy(Local(0)),
            ),
        ));
        body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        assert!(SccpPass.run(&mut body));
        assert!(matches!(
            body.blocks[entry].terminator,
            Some(Terminator::Return(Some(Operand::Constant(Constant::Bool(
                true
            )))))
        ));

        let mut pbody = MirBody::new();
        pbody.arg_count = 1;
        pbody.locals.push(i32_local("arg"));
        pbody.locals.push(i32_local("a"));
        pbody.locals.push(i32_local("b"));
        let e = pbody.entry;
        let j = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(Local(1), vec![(e, Local(0))]),
                Instruction::Phi(Local(2), vec![(e, Local(1))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        pbody.blocks[e].terminator = Some(Terminator::Goto(j));
        pbody.blocks.add_edge(e, j, ControlFlow::Unconditional);

        assert!(!SccpPass.run(&mut pbody));
        assert!(matches!(
            pbody.blocks[j].instructions[0],
            Instruction::Phi(Local(1), _)
        ));
        assert!(matches!(
            pbody.blocks[j].instructions[1],
            Instruction::Phi(Local(2), _)
        ));
    }

    #[test]
    fn sccp_evaluates_all_widths_unops_binops_and_guards() {
        assert_eq!(SccpPass::wrap_int(300, 8, true), Some(44));
        assert_eq!(SccpPass::wrap_int(300, 16, true), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 32, true), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 64, true), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 128, true), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 8, false), Some(44));
        assert_eq!(SccpPass::wrap_int(300, 16, false), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 32, false), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 64, false), Some(300));
        assert_eq!(SccpPass::wrap_int(300, 128, false), Some(300));
        assert_eq!(SccpPass::wrap_int(-1, 128, false), None);
        assert_eq!(SccpPass::wrap_int(300, 24, true), Some(300));
        assert_eq!(SccpPass::signed_min(8), i8::MIN as i128);
        assert_eq!(SccpPass::signed_min(16), i16::MIN as i128);
        assert_eq!(SccpPass::signed_min(32), i32::MIN as i128);
        assert_eq!(SccpPass::signed_min(64), i64::MIN as i128);
        assert_eq!(SccpPass::signed_min(128), i128::MIN);

        let mut body = MirBody::new();
        let mut add_l = |ty: Type| -> Local {
            let id = Local(body.locals.len());
            body.locals.push(LocalData {
                ty,
                name: String::new(),
            });
            id
        };
        let l_i64 = add_l(Type::Prim(PrimType::I64));
        let l_u64 = add_l(Type::Prim(PrimType::U64));
        let l_i8 = add_l(Type::Prim(PrimType::I8));
        let l_u8 = add_l(Type::Prim(PrimType::U8));
        let l_bool = add_l(Type::Prim(PrimType::Bool));
        let l_f64 = add_l(Type::Prim(PrimType::F64));

        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Top,
                &body,
                l_bool,
                &Operand::Copy(l_bool)
            ),
            Lattice::Top
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Overdefined,
                &body,
                l_bool,
                &Operand::Copy(l_bool)
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Const(ConstVal::Bool(true)),
                &body,
                l_bool,
                &Operand::Copy(l_bool),
            ),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Neg,
                Lattice::Const(ConstVal::Bool(true)),
                &body,
                l_bool,
                &Operand::Copy(l_bool),
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Neg,
                Lattice::Const(ConstVal::Int(5)),
                &body,
                l_i64,
                &Operand::Constant(Constant::Int(5))
            ),
            Lattice::Const(ConstVal::Int(-5))
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Const(ConstVal::Int(0)),
                &body,
                l_i64,
                &Operand::Constant(Constant::Int(0))
            ),
            Lattice::Const(ConstVal::Int(-1))
        );
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Neg,
                Lattice::Const(ConstVal::Int(5)),
                &body,
                l_f64,
                &Operand::Constant(Constant::Int(5))
            ),
            Lattice::Overdefined
        );

        let map = HashMap::new();
        assert_eq!(
            SccpPass::eval_operand(&Operand::Constant(Constant::Float(1.5)), &map),
            Lattice::Overdefined
        );

        let bt = Lattice::Const(ConstVal::Bool(true));
        let bf = Lattice::Const(ConstVal::Bool(false));
        let op_t = Operand::Constant(Constant::Bool(true));
        let op_f = Operand::Constant(Constant::Bool(false));
        assert_eq!(
            SccpPass::eval_binary(BinOp::Eq, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Ne, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitAnd, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitOr, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitXor, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Add, bt, bf, &body, l_bool, &op_t, &op_f),
            Lattice::Overdefined
        );

        let c10 = Lattice::Const(ConstVal::Int(10));
        let c3 = Lattice::Const(ConstVal::Int(3));
        let c0 = Lattice::Const(ConstVal::Int(0));
        let cmin = Lattice::Const(ConstVal::Int(i8::MIN as i128));
        let cm1 = Lattice::Const(ConstVal::Int(-1));
        let op_i64 = Operand::Copy(l_i64);
        let op_u64 = Operand::Copy(l_u64);
        let op_const = Operand::Constant(Constant::Int(3));

        assert_eq!(
            SccpPass::eval_binary(BinOp::Add, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(13))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Sub, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(7))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Mul, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(30))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Div, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(3))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Rem, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(1))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Div, c10, c3, &body, l_u64, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Int(3))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Rem, c10, c3, &body, l_u64, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Int(1))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitAnd, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(2))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitOr, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(11))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::BitXor, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(9))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Shl, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(80))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Shr, c10, c3, &body, l_i64, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Int(1))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Shl, c10, c3, &body, l_u64, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Int(80))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Shr, c10, c3, &body, l_u64, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Int(1))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Eq, c10, c3, &body, l_bool, &op_i64, &op_const),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Ne, c10, c3, &body, l_bool, &op_const, &op_const),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Lt, c10, c3, &body, l_bool, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Le, c10, c3, &body, l_bool, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Bool(false))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Gt, c10, c3, &body, l_bool, &op_u64, &op_u64),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Ge, c10, c3, &body, l_bool, &op_i64, &op_i64),
            Lattice::Const(ConstVal::Bool(true))
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Lt, c10, c3, &body, l_bool, &op_i64, &op_u64),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Add, c10, c3, &body, l_f64, &op_i64, &op_i64),
            Lattice::Overdefined
        );

        // Trapping / LLVM-poison boundary cases must remain Overdefined
        assert_eq!(
            SccpPass::eval_binary(BinOp::Div, c10, c0, &body, l_i8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Rem, c10, c0, &body, l_i8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Div, cmin, cm1, &body, l_i8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Rem, cmin, cm1, &body, l_i8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Div, c10, c0, &body, l_u8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Rem, c10, c0, &body, l_u8, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Shl,
                c10,
                Lattice::Const(ConstVal::Int(64)),
                &body,
                l_i8,
                &op_const,
                &op_const
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Shr,
                c10,
                Lattice::Const(ConstVal::Int(-1)),
                &body,
                l_i8,
                &op_const,
                &op_const
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Top,
                c3,
                &body,
                l_i64,
                &op_const,
                &op_const
            ),
            Lattice::Top
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Overdefined,
                c3,
                &body,
                l_i64,
                &op_const,
                &op_const
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(BinOp::Add, bt, c3, &body, l_i64, &op_const, &op_const),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::wrap_lattice_for_local(&body, l_f64, c10),
            Lattice::Overdefined
        );
    }

    #[test]
    fn test_v0292_sccp_unsigned_cmp_unary_and_overdefined_switch() {
        use izel_mir::{LocalData, MirBody, Terminator, UnOp};
        use izel_typeck::type_system::{PrimType, Type};

        let mut body = MirBody::new();
        for (n, ty) in [
            ("u1", Type::Prim(PrimType::U64)),
            ("u2", Type::Prim(PrimType::U64)),
            ("r_le", Type::Prim(PrimType::Bool)),
            ("r_gt", Type::Prim(PrimType::Bool)),
            ("r_ge", Type::Prim(PrimType::Bool)),
            ("s1", Type::Prim(PrimType::I64)),
            ("r_sgt", Type::Prim(PrimType::Bool)),
            ("neg", Type::Prim(PrimType::I64)),
            ("unk", Type::Prim(PrimType::I64)),
        ] {
            body.locals.push(LocalData {
                name: n.to_string(),
                ty,
            });
        }
        let b0 = body.entry;
        let b1 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b3 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Int(5))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(2),
            Rvalue::Binary(BinOp::Le, Operand::Copy(Local(0)), Operand::Copy(Local(1))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(3),
            Rvalue::Binary(BinOp::Gt, Operand::Copy(Local(1)), Operand::Copy(Local(0))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(4),
            Rvalue::Binary(BinOp::Ge, Operand::Copy(Local(1)), Operand::Copy(Local(0))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(5),
            Rvalue::Use(Operand::Constant(Constant::Int(-3))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(6),
            Rvalue::Binary(
                BinOp::Gt,
                Operand::Copy(Local(5)),
                Operand::Constant(Constant::Int(-5)),
            ),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(7),
            Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(5))),
        ));
        // Non-SSA Call def -> Overdefined -> SwitchInt explores all targets
        body.blocks[b0].instructions.push(Instruction::Call(
            Some(Local(8)),
            "ext".to_string(),
            vec![],
        ));
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(8)),
            vec![(0, b1)],
            b2,
        ));
        body.blocks[b1].terminator = Some(Terminator::Goto(b3));
        body.blocks[b2].terminator = Some(Terminator::Goto(b3));
        body.blocks[b3].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(7)))));

        let pass = SccpPass;
        let _ = pass.run(&mut body);
    }

    #[test]
    fn test_v0292_sccp_negative_switch_and_assert_substitution() {
        let mut body = MirBody::new();
        body.locals.push(i32_local("x"));
        let x = Local(0);
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks[b0].instructions.extend([
            Instruction::Assign(x, Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
            Instruction::Assert(Operand::Copy(x), "check".into()),
        ]);
        body.blocks[b0].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(x), vec![(1, b1)], b2));
        body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b2, ControlFlow::Conditional(false));
        body.blocks[b1].terminator = Some(Terminator::Return(None));
        body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(x))));
        assert!(SccpPass.run(&mut body));
    }

    #[test]
    fn test_v0301_sccp_empty_non_ssa_and_operand_substitutions() {
        // 1. Empty MirBody (0 blocks) -> false
        let mut empty = MirBody::new();
        empty.blocks.clear();
        assert!(!SccpPass.run(&mut empty));

        // 2. same_local_type with out-of-bounds local -> false
        let body_oob = MirBody::new();
        assert!(!SccpPass::local_types_compatible(
            &body_oob.locals,
            Local(99),
            Local(100)
        ));

        // 3. Constant substitution across Unary, Binary (lhs/rhs), Call args, SwitchInt, and non-SSA local
        let mut body = MirBody::new();
        body.arg_count = 1;
        body.locals.push(i32_local("arg")); // Local(0) - Overdefined
        body.locals.push(i32_local("c1")); // Local(1) = 7
        body.locals.push(i32_local("u")); // Local(2) = -arg (tests Unary)
        body.locals.push(i32_local("b1")); // Local(3) = c1 + arg (substitutes lhs)
        body.locals.push(i32_local("b2")); // Local(4) = arg + c1 (substitutes rhs)
        body.locals.push(i32_local("res")); // Local(5) = call(c1)
        body.locals.push(i32_local("ns")); // Local(6) = non-SSA (assigned twice)
        let b0 = body.entry;
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(Local(2), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(0)))),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(1)), Operand::Copy(Local(0))),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(0)), Operand::Copy(Local(1))),
            ),
            Instruction::Call(
                Some(Local(5)),
                "ext_fn".to_string(),
                vec![Operand::Copy(Local(1))],
            ),
            Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
        ];
        body.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(5)))));
        assert!(SccpPass.run(&mut body));
    }

    #[test]
    fn sccp_edge_branches_bool_bitops_overflow_shifts_and_neg_switch() {
        let mut body = MirBody::new();
        let i64_ty = Type::Prim(PrimType::I64);
        let bool_ty = Type::Prim(PrimType::Bool);
        let i32_ty = Type::Prim(PrimType::I32);
        for (name, ty) in [
            ("b_and", bool_ty.clone()),    // 0
            ("b_or", bool_ty.clone()),     // 1
            ("div_ovf", i64_ty.clone()),   // 2
            ("rem_ovf", i64_ty.clone()),   // 3
            ("shl_neg", i64_ty.clone()),   // 4
            ("shl_big", i64_ty.clone()),   // 5
            ("shr_neg", i64_ty.clone()),   // 6
            ("shr_big", i64_ty.clone()),   // 7
            ("neg_c", i64_ty.clone()),     // 8
            ("non_ssa", i64_ty.clone()),   // 9
            ("mis_phi", i32_ty.clone()),   // 10
            ("const_dst", i64_ty.clone()), // 11
            ("one", i64_ty.clone()),       // 12
        ] {
            body.locals.push(LocalData {
                name: name.into(),
                ty,
            });
        }
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None, // hits terminator == None branches
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b2, ControlFlow::Conditional(false));
        body.blocks[b0].instructions = vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::BitAnd,
                    Operand::Constant(Constant::Bool(false)),
                    Operand::Constant(Constant::Bool(true)),
                ),
            ),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::BitOr,
                    Operand::Constant(Constant::Bool(true)),
                    Operand::Constant(Constant::Bool(false)),
                ),
            ),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Div,
                    Operand::Constant(Constant::Int(i64::MIN as i128)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Rem,
                    Operand::Constant(Constant::Int(i64::MIN as i128)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
            Instruction::Assign(
                Local(5),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(64)),
                ),
            ),
            Instruction::Assign(
                Local(6),
                Rvalue::Binary(
                    BinOp::Shr,
                    Operand::Constant(Constant::Int(8)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
            Instruction::Assign(
                Local(7),
                Rvalue::Binary(
                    BinOp::Shr,
                    Operand::Constant(Constant::Int(8)),
                    Operand::Constant(Constant::Int(64)),
                ),
            ),
            Instruction::Assign(Local(8), Rvalue::Use(Operand::Constant(Constant::Int(-5)))),
            Instruction::Assign(Local(9), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(9), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            Instruction::Assign(Local(12), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(
                Local(11),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(12)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assert(Operand::Copy(Local(12)), "check".into()),
        ];
        // SwitchInt on negative constant local -> discr is ConstVal::Int(-5) (< 0), exercises substitute_operand on SwitchInt
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(8)),
            vec![(1, b1)],
            b2,
        ));
        body.blocks[b1].instructions = vec![
            // Phi targeting non_ssa local
            Instruction::Phi(Local(9), vec![(b0, Local(12))]),
            // Phi with mismatched local types (i32 dst, i64 src)
            Instruction::Phi(Local(10), vec![(b0, Local(12))]),
            // Assert on non-constant local
            Instruction::Assert(Operand::Copy(Local(2)), "nonconst".into()),
        ];
        let _ = SccpPass.run(&mut body);
    }

    #[test]
    fn test_v0302_sccp_unit_100_percent_coverage() {
        // 1) Bool BitOr with false || true (L190), signed_min / 2 and % 2 (L240, L250),
        //    incompatible local copy (L407/L413), out-of-bounds local (L84),
        //    single-edge Phi from overdefined param (L571), multi-edge Phi with same const (L576-579).
        let mut body = MirBody::new();
        body.arg_count = 1;
        for (name, ty) in [
            ("param", Type::Prim(PrimType::I64)),
            ("bfalse", Type::Prim(PrimType::Bool)),
            ("btrue", Type::Prim(PrimType::Bool)),
            ("bor", Type::Prim(PrimType::Bool)),
            ("smin", Type::Prim(PrimType::I64)),
            ("sdiv", Type::Prim(PrimType::I64)),
            ("srem", Type::Prim(PrimType::I64)),
            ("bad_dst", Type::Prim(PrimType::Bool)),
            ("c1", Type::Prim(PrimType::I64)),
            ("c2", Type::Prim(PrimType::I64)),
            ("phi_const", Type::Prim(PrimType::I64)),
            ("phi_param", Type::Prim(PrimType::I64)),
            ("pos_sw", Type::Prim(PrimType::I64)),
            ("neg_sw", Type::Prim(PrimType::I64)),
        ] {
            body.locals.push(LocalData {
                name: name.into(),
                ty,
            });
        }
        assert!(!SccpPass::local_types_compatible(
            &body.locals,
            Local(999),
            Local(0)
        ));

        let e = body.entry;
        let b1 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_pos = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_end = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        body.blocks[e].instructions = vec![
            Instruction::Assign(
                Local(1),
                Rvalue::Use(Operand::Constant(Constant::Bool(false))),
            ),
            Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::BitOr,
                    Operand::Copy(Local(1)),
                    Operand::Copy(Local(2)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Use(Operand::Constant(Constant::Int(i64::MIN as i128))),
            ),
            Instruction::Assign(
                Local(5),
                Rvalue::Binary(
                    BinOp::Div,
                    Operand::Copy(Local(4)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                Local(6),
                Rvalue::Binary(
                    BinOp::Rem,
                    Operand::Copy(Local(4)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            // Incompatible local types in Rvalue::Use (L407, L413)
            Instruction::Assign(Local(7), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(Local(12), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(13), Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
        ];
        body.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b1)],
            b2,
        ));
        body.blocks[b1].instructions = vec![
            Instruction::Assign(Local(8), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            // Single-edge Phi from overdefined param (L571)
            Instruction::Phi(Local(11), vec![(e, Local(0))]),
        ];
        body.blocks[b1].terminator = Some(Terminator::Goto(join));
        body.blocks[b2].instructions = vec![Instruction::Assign(
            Local(9),
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        )];
        body.blocks[b2].terminator = Some(Terminator::Goto(join));
        body.blocks[join].instructions = vec![
            // Multi-edge Phi where both live edges have Const(42) (L576-579)
            Instruction::Phi(Local(10), vec![(b1, Local(8)), (b2, Local(9))]),
        ];
        // SwitchInt on positive constant local (L322)
        body.blocks[join].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(12)),
            vec![(1, b_pos)],
            b_end,
        ));
        // SwitchInt on negative constant local -> substitute_operand (L641-642)
        body.blocks[b_pos].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(13)),
            vec![(1, b_end)],
            b_end,
        ));
        body.blocks[b_end].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(10)))));

        assert!(SccpPass.run(&mut body));

        // 2) Reachable SwitchInt on uninitialized (Top) local -> bails out cleanly (L502, L525-531)
        let mut body_top = MirBody::new();
        body_top.locals.push(LocalData {
            name: "uninit".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let et = body_top.entry;
        let bt = body_top.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body_top.blocks[et].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, bt)],
            bt,
        ));
        assert!(!SccpPass.run(&mut body_top));
    }

    #[test]
    fn wave7_sccp_remaining_branches() {
        // L84: int_prim_info on out-of-bounds local
        let empty = MirBody::new();
        assert_eq!(SccpPass::int_prim_info(&empty, Local(99)), None);

        // L515-516: non-converging reverse copy chain exceeding max_iters (64)
        let mut body_nc = MirBody::new();
        for i in 0..260 {
            body_nc.locals.push(LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: format!("v{}", i),
            });
        }
        let mut insts = Vec::new();
        for i in (1..260).rev() {
            insts.push(Instruction::Assign(
                Local(i),
                Rvalue::Use(Operand::Copy(Local(i - 1))),
            ));
        }
        insts.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        let nc0 = body_nc.blocks.add_node(BasicBlock {
            instructions: insts,
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(259))))),
        });
        body_nc.entry = nc0;
        assert!(!SccpPass.run(&mut body_nc));

        // L641-642: SwitchInt on a Float-constant local (const_to_switch_key == None, substitute_operand == true)
        let mut body_fl = MirBody::new();
        body_fl.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "f".into(),
        });
        let b0 = body_fl.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(-1))),
            )],
            terminator: None,
        });
        let b1 = body_fl.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body_fl.entry = b0;
        body_fl.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b1)],
            b1,
        ));
        body_fl.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
        assert!(SccpPass.run(&mut body_fl));
    }

    #[test]
    fn wave8_sccp_remaining_two_branches() {
        // L594 T / L595: Call arg substituted with constant
        // L640 F / L642: SwitchInt with Constant::Int(99) not in targets (already Constant so substitute_operand == false)
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "k".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            Instruction::Call(None, "sink".into(), vec![Operand::Copy(Local(0))]),
        ];
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(99)),
            vec![(1, b1)],
            b2,
        ));
        body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b2, ControlFlow::Conditional(false));
        assert!(SccpPass.run(&mut body));
    }

    #[test]
    fn wave10_sccp_use_subst_and_non_foldable_const_switch() {
        let mut body = MirBody::new();
        for _ in 0..3 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(8)))),
        ];
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(-1)),
            vec![(1, b1)],
            b1,
        ));
        body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
        assert!(SccpPass.run(&mut body));
    }

    #[test]
    fn test_v0660_sccp_guards_mixed_width_and_out_of_range_const_cmp() {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "ret".into(),
            ty: Type::Prim(PrimType::I64),
        }); // Local(0)
        body.locals.push(LocalData {
            name: "u".into(),
            ty: Type::Prim(PrimType::U64),
        }); // Local(1)
        body.locals.push(LocalData {
            name: "s".into(),
            ty: Type::Prim(PrimType::I64),
        }); // Local(2)
        body.locals.push(LocalData {
            name: "c1".into(),
            ty: Type::Prim(PrimType::Bool),
        }); // Local(3)
        body.locals.push(LocalData {
            name: "c2".into(),
            ty: Type::Prim(PrimType::Bool),
        }); // Local(4)
        body.locals.push(LocalData {
            name: "d1".into(),
            ty: Type::Prim(PrimType::I64),
        }); // Local(5)
        body.locals.push(LocalData {
            name: "d2".into(),
            ty: Type::Prim(PrimType::I64),
        }); // Local(6)
        let b0 = body.entry;
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
            // Out-of-range raw const on RHS and LHS vs i64 local
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Eq,
                    Operand::Copy(Local(2)),
                    Operand::Constant(Constant::Int(u64::MAX as i128)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Eq,
                    Operand::Constant(Constant::Int(u64::MAX as i128)),
                    Operand::Copy(Local(2)),
                ),
            ),
            // Mismatched operand vs dst signedness on LHS and RHS
            Instruction::Assign(
                Local(5),
                Rvalue::Binary(
                    BinOp::Div,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                Local(6),
                Rvalue::Binary(
                    BinOp::Div,
                    Operand::Constant(Constant::Int(2)),
                    Operand::Copy(Local(1)),
                ),
            ),
        ];
        body.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(5)))));
        let _ = SccpPass.run(&mut body);
        // None of the guarded instructions should have been folded to constants
        assert!(matches!(
            body.blocks[b0].instructions[2],
            Instruction::Assign(Local(3), Rvalue::Binary(..))
        ));
        assert!(matches!(
            body.blocks[b0].instructions[3],
            Instruction::Assign(Local(4), Rvalue::Binary(..))
        ));
        assert!(matches!(
            body.blocks[b0].instructions[4],
            Instruction::Assign(Local(5), Rvalue::Binary(..))
        ));
        assert!(matches!(
            body.blocks[b0].instructions[5],
            Instruction::Assign(Local(6), Rvalue::Binary(..))
        ));
    }

    #[test]
    fn test_v0670_sccp_guards_out_of_range_raw_const_arith() {
        let mut body = MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "r1".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "r2".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let b0 = body.entry;
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Constant(Constant::Int(u64::MAX as i128)),
                Operand::Constant(Constant::Int(2)),
            ),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(u64::MAX as i128)),
            ),
        ));
        body.blocks[b0].terminator = Some(Terminator::Return(None));

        SccpPass.run(&mut body);
        assert!(matches!(
            body.blocks[b0].instructions[0],
            Instruction::Assign(Local(0), Rvalue::Binary(..))
        ));
        assert!(matches!(
            body.blocks[b0].instructions[1],
            Instruction::Assign(Local(1), Rvalue::Binary(..))
        ));
    }

    #[test]
    fn test_v0680_sccp_unary_and_u128_guards() {
        let mut body = MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "a".into(),
            ty: Type::Prim(PrimType::I8),
        });
        body.locals.push(izel_mir::LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "u".into(),
            ty: Type::Prim(PrimType::U128),
        });
        let l_i8 = Local(0);
        let l_i64 = Local(1);
        let l_u128 = Local(2);

        // Out-of-range raw constant on unary op -> Overdefined
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Neg,
                Lattice::Const(ConstVal::Int(1000)),
                &body,
                l_i8,
                &Operand::Constant(Constant::Int(1000)),
            ),
            Lattice::Overdefined
        );
        // Mismatched operand width on unary op -> Overdefined
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Neg,
                Lattice::Const(ConstVal::Int(5)),
                &body,
                l_i8,
                &Operand::Copy(l_i64),
            ),
            Lattice::Overdefined
        );
        // Negative raw constant for u128 -> Overdefined; non-negative u128 fits
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Const(ConstVal::Int(-1)),
                &body,
                l_u128,
                &Operand::Constant(Constant::Int(-1)),
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Const(ConstVal::Int(-1)),
                Lattice::Const(ConstVal::Int(1)),
                &body,
                l_u128,
                &Operand::Constant(Constant::Int(-1)),
                &Operand::Constant(Constant::Int(1)),
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Const(ConstVal::Int(10)),
                Lattice::Const(ConstVal::Int(5)),
                &body,
                l_u128,
                &Operand::Constant(Constant::Int(10)),
                &Operand::Constant(Constant::Int(5)),
            ),
            Lattice::Const(ConstVal::Int(15))
        );
    }

    #[test]
    fn test_v0690_u128_overflow_to_overdefined() {
        assert_eq!(
            SccpPass::wrap_const(!0i128, 128, false),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::wrap_const(42, 128, false),
            Lattice::Const(ConstVal::Int(42))
        );
        assert_eq!(
            SccpPass::wrap_const(-1, 128, true),
            Lattice::Const(ConstVal::Int(-1))
        );
    }
    #[test]
    fn test_v0930_sccp_u128_negative_wrap_guards() {
        let mut body = MirBody::new();
        body.locals = vec![
            LocalData {
                name: "u".into(),
                ty: Type::Prim(PrimType::U128),
            },
            LocalData {
                name: "dst".into(),
                ty: Type::Prim(PrimType::U128),
            },
        ];
        assert_eq!(
            SccpPass::eval_unary(
                UnOp::Not,
                Lattice::Const(ConstVal::Int(-1)),
                &body,
                Local(1),
                &Operand::Copy(Local(0)),
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Const(ConstVal::Int(-1)),
                Lattice::Const(ConstVal::Int(1)),
                &body,
                Local(1),
                &Operand::Copy(Local(0)),
                &Operand::Copy(Local(0)),
            ),
            Lattice::Overdefined
        );
        assert_eq!(
            SccpPass::eval_binary(
                BinOp::Add,
                Lattice::Const(ConstVal::Int(1)),
                Lattice::Const(ConstVal::Int(-1)),
                &body,
                Local(1),
                &Operand::Copy(Local(0)),
                &Operand::Copy(Local(0)),
            ),
            Lattice::Overdefined
        );
    }

    #[test]
    fn test_v0960_sccp_cast_and_array_substitution() {
        let mut body = MirBody::new();
        body.arg_count = 1;
        for (name, ty) in [
            ("arg", Type::Prim(PrimType::I64)),
            ("k", Type::Prim(PrimType::I64)),
            ("c1", Type::Prim(PrimType::I32)),
            ("c2", Type::Prim(PrimType::I32)),
            ("arr", Type::Slice(Box::new(Type::Prim(PrimType::I64)))),
        ] {
            body.locals.push(LocalData {
                name: name.to_string(),
                ty,
            });
        }
        let bb = body.entry;
        body.blocks[bb].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(
                Local(2),
                Rvalue::Cast(
                    Operand::Copy(Local(1)),
                    izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
                ),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Cast(
                    Operand::Copy(Local(0)),
                    izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Array(vec![Operand::Copy(Local(1)), Operand::Copy(Local(0))]),
            ),
        ];
        body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(SccpPass.run(&mut body));
    }
}
