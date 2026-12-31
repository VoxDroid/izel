//! Ownership and Borrow Checking for Izel.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use izel_mir::*;
use izel_typeck::type_system::Type;
use rustc_hash::{FxHashMap, FxHashSet};

pub struct BorrowChecker {
    pub errors: Vec<String>,
    pub borrows: Vec<ActiveBorrow>,
}

pub struct ActiveBorrow {
    pub local: Local,
    pub is_mut: bool,
    pub origin_block: izel_mir::BlockId,
    pub origin_inst: usize,
    pub live_in_origin: bool,
    pub region: FxHashSet<izel_mir::BlockId>,
    pub last_use_in_block: FxHashMap<izel_mir::BlockId, usize>,
}

impl Default for BorrowChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl BorrowChecker {
    #[inline]
    fn is_borrow_live_at(b: &ActiveBorrow, block: petgraph::graph::NodeIndex, idx: usize) -> bool {
        if !b.region.contains(&block) {
            return false;
        }
        if block == b.origin_block && !b.live_in_origin && idx <= b.origin_inst {
            return false;
        }
        if let Some(&last_use) = b.last_use_in_block.get(&block) {
            if idx > last_use {
                return false;
            }
        }
        true
    }

    fn may_hold_ref(ty: &Type) -> bool {
        matches!(
            ty,
            Type::Pointer(..)
                | Type::Adt(..)
                | Type::Slice(..)
                | Type::Optional(..)
                | Type::Cascade(..)
                | Type::Static(..)
                | Type::Witness(..)
                | Type::BuiltinWitness(..)
                | Type::Assoc(..)
                | Type::Function { .. }
                | Type::Param(..)
                | Type::Var(..)
                | Type::Error
        )
    }

    fn find_zone_allocator_local(mir: &MirBody, name: &str, depth: usize) -> Option<Local> {
        mir.locals
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                l.name == name
                    && matches!(
                        l.ty,
                        Type::Prim(izel_typeck::type_system::PrimType::ZoneAllocator)
                    )
            })
            .nth(depth.saturating_sub(1))
            .map(|(idx, _)| Local(idx))
    }

    fn compute_zone_enter_ordinals(
        mir: &MirBody,
        order: &[izel_mir::BlockId],
    ) -> FxHashMap<(izel_mir::BlockId, usize), usize> {
        let mut sorted_order = order.to_vec();
        sorted_order.sort_by_key(|b| b.index());
        let mut enter_ordinals: FxHashMap<(izel_mir::BlockId, usize), usize> = FxHashMap::default();
        let mut seen_zone_counts: FxHashMap<String, usize> = FxHashMap::default();
        for node in sorted_order {
            for (inst_idx, instr) in mir.blocks[node].instructions.iter().enumerate() {
                if let Instruction::ZoneEnter(name) = instr {
                    let ord = seen_zone_counts
                        .entry(name.clone())
                        .and_modify(|c| *c += 1)
                        .or_insert(1);
                    enter_ordinals.insert((node, inst_idx), *ord);
                }
            }
        }
        enter_ordinals
    }

    fn update_call_ref_sources(
        ref_sources: &mut FxHashMap<Local, FxHashSet<Local>>,
        place: Local,
        args: &[Operand],
        mir: &MirBody,
    ) {
        let mut propagated: FxHashSet<Local> = FxHashSet::default();
        if mir
            .locals
            .get(place.0)
            .is_some_and(|l| Self::may_hold_ref(&l.ty))
        {
            for arg in args {
                if let Operand::Copy(l) | Operand::Move(l) = arg {
                    if let Some(srcs) = ref_sources.get(l) {
                        propagated.extend(srcs.iter().copied());
                    }
                }
            }
        }
        if propagated.is_empty() {
            ref_sources.remove(&place);
        } else {
            ref_sources.insert(place, propagated);
        }
    }

    fn operand_uses_any(op: &Operand, aliases: &FxHashSet<Local>) -> bool {
        match op {
            Operand::Copy(l) | Operand::Move(l) => aliases.contains(l),
            Operand::Constant(_) => false,
        }
    }

    fn instruction_uses_any(instr: &Instruction, aliases: &FxHashSet<Local>) -> bool {
        match instr {
            Instruction::Assign(_, rvalue) => match rvalue {
                Rvalue::Use(op) | Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                    Self::operand_uses_any(op, aliases)
                }
                Rvalue::Binary(_, l, r) => {
                    Self::operand_uses_any(l, aliases) || Self::operand_uses_any(r, aliases)
                }
                Rvalue::Array(ops) => ops.iter().any(|op| Self::operand_uses_any(op, aliases)),
                Rvalue::Ref(local, _) => aliases.contains(local),
            },
            Instruction::Phi(_, incoming) => incoming.iter().any(|(_, l)| aliases.contains(l)),
            Instruction::Call(_, _, args) => {
                args.iter().any(|a| Self::operand_uses_any(a, aliases))
            }
            Instruction::Assert(op, _) => Self::operand_uses_any(op, aliases),
            Instruction::StorageLive(_)
            | Instruction::StorageDead(_)
            | Instruction::ZoneEnter(_)
            | Instruction::ZoneExit(_) => false,
        }
    }

    fn terminator_uses_any(term: Option<&Terminator>, aliases: &FxHashSet<Local>) -> bool {
        match term {
            Some(Terminator::Return(Some(op))) | Some(Terminator::SwitchInt(op, _, _)) => {
                Self::operand_uses_any(op, aliases)
            }
            _ => false,
        }
    }

    pub fn new() -> Self {
        Self {
            errors: Vec::new(),
            borrows: Vec::new(),
        }
    }

    pub fn check(&mut self, mir: &MirBody) -> Result<(), Vec<String>> {
        self.errors.clear();
        self.borrows.clear();
        let liveness = LivenessAnalysis::compute(mir);
        let active_borrows = self.infer_borrow_regions(mir, &liveness);
        self.check_all(mir, &active_borrows);
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors.clone())
        }
    }

    fn update_origin_aliases(ins: &Instruction, live_aliases: &mut FxHashSet<Local>) {
        match ins {
            Instruction::Assign(
                dst,
                Rvalue::Use(Operand::Copy(src) | Operand::Move(src))
                | Rvalue::Unary(_, Operand::Copy(src) | Operand::Move(src))
                | Rvalue::Cast(Operand::Copy(src) | Operand::Move(src), _)
                | Rvalue::Ref(src, _),
            ) => {
                if live_aliases.contains(src) {
                    live_aliases.insert(*dst);
                } else {
                    live_aliases.remove(dst);
                }
            }
            Instruction::Assign(dst, Rvalue::Array(ops)) => {
                if ops
                    .iter()
                    .any(|op| Self::operand_uses_any(op, live_aliases))
                {
                    live_aliases.insert(*dst);
                } else {
                    live_aliases.remove(dst);
                }
            }
            Instruction::Assign(dst, Rvalue::Binary(op, lhs, rhs)) => {
                let is_cmp = matches!(
                    op,
                    izel_mir::BinOp::Eq
                        | izel_mir::BinOp::Ne
                        | izel_mir::BinOp::Lt
                        | izel_mir::BinOp::Le
                        | izel_mir::BinOp::Gt
                        | izel_mir::BinOp::Ge
                );
                if !is_cmp
                    && (Self::operand_uses_any(lhs, live_aliases)
                        || Self::operand_uses_any(rhs, live_aliases))
                {
                    live_aliases.insert(*dst);
                } else {
                    live_aliases.remove(dst);
                }
            }
            Instruction::Phi(dst, incoming) => {
                if incoming.iter().any(|(_, src)| live_aliases.contains(src)) {
                    live_aliases.insert(*dst);
                } else {
                    live_aliases.remove(dst);
                }
            }
            Instruction::Call(Some(dst), _, args) => {
                if args.iter().any(|a| Self::operand_uses_any(a, live_aliases)) {
                    live_aliases.insert(*dst);
                } else {
                    live_aliases.remove(dst);
                }
            }
            Instruction::Assign(dst, _) => {
                live_aliases.remove(dst);
            }
            Instruction::StorageDead(local) => {
                live_aliases.remove(local);
            }
            _ => {}
        }
    }

    fn infer_borrow_regions(
        &self,
        mir: &MirBody,
        liveness: &LivenessAnalysis,
    ) -> FxHashMap<Local, Vec<ActiveBorrow>> {
        // Build full copy/move/reborrow/phi alias graph (including multi-def locals so
        // soundness is never lost before a local is reassigned).
        let mut copy_edges: FxHashMap<Local, Vec<Local>> = FxHashMap::default();
        for node in mir.blocks.node_indices() {
            let block = &mir.blocks[node];
            for instr in &block.instructions {
                match instr {
                    Instruction::Assign(
                        dst,
                        Rvalue::Use(Operand::Copy(src) | Operand::Move(src))
                        | Rvalue::Unary(_, Operand::Copy(src) | Operand::Move(src))
                        | Rvalue::Cast(Operand::Copy(src) | Operand::Move(src), _)
                        | Rvalue::Ref(src, _),
                    ) => {
                        copy_edges.entry(*src).or_default().push(*dst);
                    }
                    Instruction::Assign(dst, Rvalue::Array(ops)) => {
                        for op in ops {
                            if let Operand::Copy(src) | Operand::Move(src) = op {
                                copy_edges.entry(*src).or_default().push(*dst);
                            }
                        }
                    }
                    Instruction::Assign(dst, Rvalue::Binary(op, lhs, rhs))
                        if !matches!(
                            op,
                            izel_mir::BinOp::Eq
                                | izel_mir::BinOp::Ne
                                | izel_mir::BinOp::Lt
                                | izel_mir::BinOp::Le
                                | izel_mir::BinOp::Gt
                                | izel_mir::BinOp::Ge
                        ) =>
                    {
                        for op in [lhs, rhs] {
                            if let Operand::Copy(src) | Operand::Move(src) = op {
                                copy_edges.entry(*src).or_default().push(*dst);
                            }
                        }
                    }
                    Instruction::Phi(dst, incoming) => {
                        for (_, src) in incoming {
                            copy_edges.entry(*src).or_default().push(*dst);
                        }
                    }
                    Instruction::Call(Some(dst), _, args) => {
                        for arg in args {
                            if let Operand::Copy(src) | Operand::Move(src) = arg {
                                copy_edges.entry(*src).or_default().push(*dst);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut active_borrows: FxHashMap<Local, Vec<ActiveBorrow>> = FxHashMap::default();
        for node in mir.blocks.node_indices() {
            let block = &mir.blocks[node];
            for (inst_idx, instr) in block.instructions.iter().enumerate() {
                if let Instruction::Assign(place, Rvalue::Ref(borrowed_local, is_mut)) = instr {
                    // Track live aliases flow-sensitively within the origin block so a
                    // reassigned local kills this borrow at the reassignment point rather
                    // than over-extending it, while preserving soundness before the kill.
                    let mut origin_live_aliases = FxHashSet::default();
                    origin_live_aliases.insert(*place);
                    let mut origin_last_use: Option<usize> = None;
                    for (idx, ins) in block.instructions.iter().enumerate().skip(inst_idx + 1) {
                        if Self::instruction_uses_any(ins, &origin_live_aliases) {
                            origin_last_use = Some(idx);
                        }
                        Self::update_origin_aliases(ins, &mut origin_live_aliases);
                    }
                    let origin_live_out = liveness
                        .live_out
                        .get(&node)
                        .is_some_and(|s| origin_live_aliases.iter().any(|a| s.contains(a)));
                    let origin_term_uses =
                        Self::terminator_uses_any(block.terminator.as_ref(), &origin_live_aliases);

                    let mut region = FxHashSet::default();
                    region.insert(node);
                    let mut last_use_in_block = FxHashMap::default();
                    let mut live_in_origin = false;
                    if !origin_live_out && !origin_term_uses {
                        if let Some(last_idx) = origin_last_use {
                            last_use_in_block.insert(node, last_idx);
                        }
                    } else {
                        let mut aliases = FxHashSet::default();
                        let mut queue = std::collections::VecDeque::new();
                        for &a in &origin_live_aliases {
                            aliases.insert(a);
                            queue.push_back(a);
                        }
                        while let Some(cur) = queue.pop_front() {
                            if let Some(nexts) = copy_edges.get(&cur) {
                                for &nxt in nexts {
                                    if aliases.insert(nxt) {
                                        queue.push_back(nxt);
                                    }
                                }
                            }
                        }
                        live_in_origin = liveness
                            .live_in
                            .get(&node)
                            .is_some_and(|s| aliases.iter().any(|a| s.contains(a)));

                        for (bn, live_set) in &liveness.live_out {
                            if aliases.iter().any(|a| live_set.contains(a)) {
                                region.insert(*bn);
                            }
                        }
                        for (bn, live_set) in &liveness.live_in {
                            if aliases.iter().any(|a| live_set.contains(a)) {
                                region.insert(*bn);
                            }
                        }
                        for &bn in &region {
                            let live_out_has_alias = liveness
                                .live_out
                                .get(&bn)
                                .is_some_and(|s| aliases.iter().any(|a| s.contains(a)));
                            if live_out_has_alias {
                                continue;
                            }
                            let blk = &mir.blocks[bn];
                            if Self::terminator_uses_any(blk.terminator.as_ref(), &aliases) {
                                continue;
                            }
                            last_use_in_block.extend(
                                blk.instructions
                                    .iter()
                                    .enumerate()
                                    .rev()
                                    .find(|(_, ins)| Self::instruction_uses_any(ins, &aliases))
                                    .map(|(i, _)| (bn, i)),
                            );
                        }
                    }
                    active_borrows
                        .entry(*borrowed_local)
                        .or_default()
                        .push(ActiveBorrow {
                            local: *borrowed_local,
                            is_mut: *is_mut,
                            origin_block: node,
                            origin_inst: inst_idx,
                            live_in_origin,
                            region,
                            last_use_in_block,
                        });
                }
            }
        }
        active_borrows
    }

    fn blocks_reachable_from(
        mir: &MirBody,
        start: izel_mir::BlockId,
    ) -> FxHashSet<izel_mir::BlockId> {
        let mut visited = FxHashSet::default();
        let mut queue = std::collections::VecDeque::new();
        visited.insert(start);
        queue.push_back(start);
        while let Some(cur) = queue.pop_front() {
            for succ in Self::block_successors(mir, cur) {
                if visited.insert(succ) {
                    queue.push_back(succ);
                }
            }
        }
        visited
    }

    fn block_successors(mir: &MirBody, node: izel_mir::BlockId) -> Vec<izel_mir::BlockId> {
        let mut succs: Vec<izel_mir::BlockId> = mir.blocks.neighbors(node).collect();
        let block = &mir.blocks[node];
        match &block.terminator {
            Some(Terminator::Goto(target)) => {
                if !succs.contains(target) {
                    succs.push(*target);
                }
            }
            Some(Terminator::SwitchInt(_, targets, default)) => {
                for (_, target) in targets {
                    if !succs.contains(target) {
                        succs.push(*target);
                    }
                }
                if !succs.contains(default) {
                    succs.push(*default);
                }
            }
            Some(Terminator::Return(_) | Terminator::Abort) | None => {}
        }
        succs
    }

    fn reachable_blocks(mir: &MirBody) -> Vec<izel_mir::BlockId> {
        let mut order = Vec::new();
        let mut visited = FxHashSet::default();
        let mut queue = std::collections::VecDeque::new();
        if mir.blocks.node_weight(mir.entry).is_some() {
            visited.insert(mir.entry);
            queue.push_back(mir.entry);
        }
        while let Some(node) = queue.pop_front() {
            order.push(node);
            for succ in Self::block_successors(mir, node) {
                if visited.insert(succ) {
                    queue.push_back(succ);
                }
            }
        }
        order
    }

    fn transfer_rvalue(&self, rvalue: &Rvalue, initialized: &mut FxHashSet<Local>, mir: &MirBody) {
        match rvalue {
            Rvalue::Use(op) => self.transfer_operand(op, initialized, mir),
            Rvalue::Binary(_, l, r) => {
                self.transfer_operand(l, initialized, mir);
                self.transfer_operand(r, initialized, mir);
            }
            Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                self.transfer_operand(op, initialized, mir)
            }
            Rvalue::Array(ops) => {
                for op in ops {
                    self.transfer_operand(op, initialized, mir);
                }
            }
            Rvalue::Ref(_, _) => {}
        }
    }

    fn transfer_operand(&self, op: &Operand, initialized: &mut FxHashSet<Local>, mir: &MirBody) {
        if let Operand::Move(local) = op {
            if let Some(local_decl) = mir.locals.get(local.0) {
                if !self.is_type_copyable(&local_decl.ty) {
                    initialized.remove(local);
                }
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn compute_definite_init(
        &self,
        mir: &MirBody,
        order: &[izel_mir::BlockId],
    ) -> (
        FxHashMap<izel_mir::BlockId, FxHashSet<Local>>,
        FxHashMap<izel_mir::BlockId, FxHashSet<Local>>,
        FxHashMap<izel_mir::BlockId, FxHashMap<String, Vec<usize>>>,
    ) {
        let mut params = FxHashSet::default();
        for i in 0..mir.arg_count {
            params.insert(Local(i));
        }

        let mut preds: FxHashMap<izel_mir::BlockId, Vec<izel_mir::BlockId>> = FxHashMap::default();
        for &node in order {
            for succ in Self::block_successors(mir, node) {
                preds.entry(succ).or_default().push(node);
            }
        }

        let enter_ordinals = Self::compute_zone_enter_ordinals(mir, order);

        let mut init_in: FxHashMap<izel_mir::BlockId, FxHashSet<Local>> = FxHashMap::default();
        let mut init_out: FxHashMap<izel_mir::BlockId, FxHashSet<Local>> = FxHashMap::default();
        let mut zone_stacks_in: FxHashMap<izel_mir::BlockId, FxHashMap<String, Vec<usize>>> =
            FxHashMap::default();
        let mut zone_stacks_out: FxHashMap<izel_mir::BlockId, FxHashMap<String, Vec<usize>>> =
            FxHashMap::default();

        if let Some(&entry) = order.first() {
            init_in.insert(entry, params.clone());
        }

        let mut changed = true;
        while changed {
            changed = false;
            for &node in order {
                let new_in = if let Some(node_preds) = preds.get(&node) {
                    let mut iter = node_preds.iter().filter_map(|p| init_out.get(p));
                    if let Some(first) = iter.next() {
                        let mut intersected = first.clone();
                        for other in iter {
                            intersected.retain(|l| other.contains(l));
                        }
                        if node == mir.entry {
                            intersected.retain(|l| params.contains(l));
                        }
                        intersected
                    } else {
                        debug_assert_eq!(node, mir.entry);
                        params.clone()
                    }
                } else {
                    debug_assert_eq!(node, mir.entry);
                    params.clone()
                };

                let mut state = new_in.clone();
                let mut zone_stacks: FxHashMap<String, Vec<usize>> = FxHashMap::default();
                if node != mir.entry {
                    let mut iter = preds[&node].iter().filter_map(|p| zone_stacks_out.get(p));
                    zone_stacks = iter.next().cloned().unwrap_or_default();
                    for other in iter {
                        zone_stacks.retain(|zname, stack| {
                            let common = other
                                .get(zname)
                                .map(|o_stack| {
                                    stack
                                        .iter()
                                        .zip(o_stack.iter())
                                        .take_while(|(a, b)| a == b)
                                        .count()
                                })
                                .unwrap_or(0);
                            stack.truncate(common);
                            !stack.is_empty()
                        });
                    }
                }
                zone_stacks_in.insert(node, zone_stacks.clone());
                let block = &mir.blocks[node];
                for (inst_idx, instr) in block.instructions.iter().enumerate() {
                    match instr {
                        Instruction::Assign(place, rvalue) => {
                            self.transfer_rvalue(rvalue, &mut state, mir);
                            state.insert(*place);
                        }
                        Instruction::ZoneEnter(name) => {
                            let ord = enter_ordinals[&(node, inst_idx)];
                            zone_stacks.entry(name.clone()).or_default().push(ord);
                            if let Some(loc) = Self::find_zone_allocator_local(mir, name, ord) {
                                state.insert(loc);
                            }
                        }
                        Instruction::ZoneExit(name) => {
                            if let Some(ord) = zone_stacks.get_mut(name).and_then(Vec::pop) {
                                if let Some(loc) = Self::find_zone_allocator_local(mir, name, ord) {
                                    state.remove(&loc);
                                }
                            }
                        }
                        Instruction::Call(dest, _, args) => {
                            for arg in args {
                                self.transfer_operand(arg, &mut state, mir);
                            }
                            if let Some(p) = dest {
                                state.insert(*p);
                            }
                        }
                        Instruction::StorageDead(local) => {
                            state.remove(local);
                        }
                        Instruction::Phi(dest, incoming) if !incoming.is_empty() => {
                            if incoming.iter().all(|(pred, src)| {
                                init_out.get(pred).is_some_and(|s| s.contains(src))
                            }) {
                                state.insert(*dest);
                            } else {
                                state.remove(dest);
                            }
                        }
                        Instruction::Assert(op, _) => {
                            self.transfer_operand(op, &mut state, mir);
                        }
                        _ => {}
                    }
                }
                if let Some(Terminator::SwitchInt(op, _, _)) = &block.terminator {
                    self.transfer_operand(op, &mut state, mir);
                }

                if init_in.get(&node) != Some(&new_in) {
                    init_in.insert(node, new_in);
                    changed = true;
                }
                if init_out.get(&node) != Some(&state) {
                    init_out.insert(node, state);
                    changed = true;
                }
                if zone_stacks_out.get(&node) != Some(&zone_stacks) {
                    zone_stacks_out.insert(node, zone_stacks);
                    changed = true;
                }
            }
        }

        (init_in, init_out, zone_stacks_in)
    }

    #[allow(clippy::type_complexity)]
    fn merge_zone_and_ref_inputs(
        mir: &MirBody,
        node: izel_mir::BlockId,
        block_zones_out: &FxHashMap<izel_mir::BlockId, Vec<String>>,
        block_zone_allocs_out: &FxHashMap<
            izel_mir::BlockId,
            FxHashMap<(String, usize), FxHashSet<Local>>,
        >,
        block_ref_sources_out: &FxHashMap<izel_mir::BlockId, FxHashMap<Local, FxHashSet<Local>>>,
    ) -> (
        Vec<String>,
        FxHashMap<(String, usize), FxHashSet<Local>>,
        FxHashMap<Local, FxHashSet<Local>>,
    ) {
        let mut preds: Vec<_> = mir
            .blocks
            .neighbors_directed(node, petgraph::Direction::Incoming)
            .collect();
        preds.sort_by_key(|p| p.index());
        let mut active_zones: Vec<String> = Vec::new();
        let mut zone_allocations: FxHashMap<(String, usize), FxHashSet<Local>> =
            FxHashMap::default();
        let mut ref_sources: FxHashMap<Local, FxHashSet<Local>> = FxHashMap::default();
        for p in &preds {
            if let Some(pz) = block_zones_out.get(p) {
                let mut seen: FxHashMap<&str, usize> = FxHashMap::default();
                for z in pz {
                    let needed = seen.entry(z.as_str()).or_insert(0);
                    *needed += 1;
                    let have = active_zones.iter().filter(|a| *a == z).count();
                    if have < *needed {
                        active_zones.push(z.clone());
                    }
                }
            }
            if let Some(p_allocs) = block_zone_allocs_out.get(p) {
                for (z, locals) in p_allocs {
                    zone_allocations
                        .entry(z.clone())
                        .or_default()
                        .extend(locals.iter().copied());
                }
            }
            if let Some(p_refs) = block_ref_sources_out.get(p) {
                for (r, srcs) in p_refs {
                    ref_sources
                        .entry(*r)
                        .or_default()
                        .extend(srcs.iter().copied());
                }
            }
        }
        (active_zones, zone_allocations, ref_sources)
    }

    fn current_zone_key(active_zones: &[String]) -> Option<(String, usize)> {
        let current = active_zones.last()?;
        let depth = active_zones.iter().filter(|z| *z == current).count();
        Some((current.clone(), depth))
    }

    fn update_ref_sources(
        ref_sources: &mut FxHashMap<Local, FxHashSet<Local>>,
        place: Local,
        rvalue: &Rvalue,
    ) {
        match rvalue {
            Rvalue::Ref(borrowed_local, _) => {
                let mut srcs = FxHashSet::default();
                srcs.insert(*borrowed_local);
                if let Some(transitive) = ref_sources.get(borrowed_local) {
                    srcs.extend(transitive.iter().copied());
                }
                ref_sources.insert(place, srcs);
            }
            Rvalue::Use(Operand::Move(src) | Operand::Copy(src))
            | Rvalue::Unary(_, Operand::Move(src) | Operand::Copy(src))
            | Rvalue::Cast(Operand::Move(src) | Operand::Copy(src), _) => {
                if let Some(targets) = ref_sources.get(src).cloned() {
                    ref_sources.insert(place, targets);
                } else {
                    ref_sources.remove(&place);
                }
            }
            Rvalue::Array(ops) => {
                let mut merged = FxHashSet::default();
                for op in ops {
                    if let Operand::Move(src) | Operand::Copy(src) = op {
                        if let Some(targets) = ref_sources.get(src) {
                            merged.extend(targets.iter().copied());
                        }
                    }
                }
                if merged.is_empty() {
                    ref_sources.remove(&place);
                } else {
                    ref_sources.insert(place, merged);
                }
            }
            Rvalue::Binary(op, lhs, rhs) => {
                if matches!(
                    op,
                    izel_mir::BinOp::Eq
                        | izel_mir::BinOp::Ne
                        | izel_mir::BinOp::Lt
                        | izel_mir::BinOp::Le
                        | izel_mir::BinOp::Gt
                        | izel_mir::BinOp::Ge
                ) {
                    ref_sources.remove(&place);
                } else {
                    let mut merged = FxHashSet::default();
                    for op in [lhs, rhs] {
                        if let Operand::Move(src) | Operand::Copy(src) = op {
                            if let Some(targets) = ref_sources.get(src) {
                                merged.extend(targets.iter().copied());
                            }
                        }
                    }
                    if merged.is_empty() {
                        ref_sources.remove(&place);
                    } else {
                        ref_sources.insert(place, merged);
                    }
                }
            }
            _ => {
                ref_sources.remove(&place);
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn compute_zone_and_ref_flow(
        mir: &MirBody,
        order: &[izel_mir::BlockId],
    ) -> (
        FxHashMap<izel_mir::BlockId, Vec<String>>,
        FxHashMap<izel_mir::BlockId, FxHashMap<(String, usize), FxHashSet<Local>>>,
        FxHashMap<izel_mir::BlockId, FxHashMap<Local, FxHashSet<Local>>>,
        bool,
    ) {
        let mut block_zones_out: FxHashMap<izel_mir::BlockId, Vec<String>> = FxHashMap::default();
        let mut block_zone_allocs_out: FxHashMap<
            izel_mir::BlockId,
            FxHashMap<(String, usize), FxHashSet<Local>>,
        > = FxHashMap::default();
        let mut block_ref_sources_out: FxHashMap<
            izel_mir::BlockId,
            FxHashMap<Local, FxHashSet<Local>>,
        > = FxHashMap::default();

        let max_iters = order.len().saturating_mul(4).max(16);
        let mut iters = 0usize;
        let mut changed = true;
        while changed && iters < max_iters {
            changed = false;
            iters += 1;
            for &node in order {
                let (mut active_zones, mut zone_allocations, mut ref_sources) =
                    Self::merge_zone_and_ref_inputs(
                        mir,
                        node,
                        &block_zones_out,
                        &block_zone_allocs_out,
                        &block_ref_sources_out,
                    );
                for inst in &mir.blocks[node].instructions {
                    match inst {
                        Instruction::ZoneEnter(name) => active_zones.push(name.clone()),
                        Instruction::ZoneExit(name) => {
                            if let Some(pos) = active_zones.iter().rposition(|z| z == name) {
                                let depth =
                                    active_zones[..=pos].iter().filter(|z| *z == name).count();
                                active_zones.remove(pos);
                                zone_allocations.remove(&(name.clone(), depth));
                            }
                        }
                        Instruction::Assign(place, rvalue) => {
                            Self::update_ref_sources(&mut ref_sources, *place, rvalue);
                            if let Some(zone_key) = Self::current_zone_key(&active_zones) {
                                if let Some(local_decl) = mir.locals.get(place.0) {
                                    if Self::may_hold_ref(&local_decl.ty) {
                                        zone_allocations
                                            .entry(zone_key)
                                            .or_default()
                                            .insert(*place);
                                    }
                                }
                            }
                        }
                        Instruction::Phi(dest, incoming) => {
                            let mut merged: FxHashSet<Local> = FxHashSet::default();
                            for (pred, src_local) in incoming {
                                if let Some(targets) = block_ref_sources_out
                                    .get(pred)
                                    .and_then(|m| m.get(src_local))
                                {
                                    merged.extend(targets.iter().copied());
                                }
                                if let Some(pred_zones) = block_zone_allocs_out.get(pred) {
                                    for (zkey, locals) in pred_zones {
                                        if locals.contains(src_local) {
                                            zone_allocations
                                                .entry(zkey.clone())
                                                .or_default()
                                                .insert(*dest);
                                        }
                                    }
                                }
                            }
                            if merged.is_empty() {
                                ref_sources.remove(dest);
                            } else {
                                ref_sources.insert(*dest, merged);
                            }
                        }
                        Instruction::Call(Some(place), _, args) => {
                            Self::update_call_ref_sources(&mut ref_sources, *place, args, mir);
                            if let Some(zone_key) = Self::current_zone_key(&active_zones) {
                                if let Some(local_decl) = mir.locals.get(place.0) {
                                    if Self::may_hold_ref(&local_decl.ty) {
                                        zone_allocations
                                            .entry(zone_key)
                                            .or_default()
                                            .insert(*place);
                                    }
                                }
                            }
                        }
                        Instruction::StorageDead(local) => {
                            ref_sources.remove(local);
                        }
                        _ => {}
                    }
                }
                if block_zones_out.get(&node) != Some(&active_zones) {
                    block_zones_out.insert(node, active_zones);
                    changed = true;
                }
                if block_zone_allocs_out.get(&node) != Some(&zone_allocations) {
                    block_zone_allocs_out.insert(node, zone_allocations);
                    changed = true;
                }
                if block_ref_sources_out.get(&node) != Some(&ref_sources) {
                    block_ref_sources_out.insert(node, ref_sources);
                    changed = true;
                }
            }
        }
        (
            block_zones_out,
            block_zone_allocs_out,
            block_ref_sources_out,
            !changed,
        )
    }

    fn check_all(&mut self, mir: &MirBody, active_borrows: &FxHashMap<Local, Vec<ActiveBorrow>>) {
        let order = Self::reachable_blocks(mir);
        let enter_ordinals = Self::compute_zone_enter_ordinals(mir, &order);
        let (init_in, init_out, zone_stacks_in) = self.compute_definite_init(mir, &order);
        let (block_zones_out, block_zone_allocs_out, block_ref_sources_out, converged) =
            Self::compute_zone_and_ref_flow(mir, &order);
        if !converged {
            self.errors.push(
                "Zone/reference flow analysis did not converge (possible unbalanced zone loop)"
                    .to_string(),
            );
        }

        for node in order {
            let mut initialized = init_in.get(&node).cloned().unwrap_or_default();
            let mut zone_ordinals = zone_stacks_in.get(&node).cloned().unwrap_or_default();
            let (mut active_zones, mut zone_allocations, mut ref_sources) =
                Self::merge_zone_and_ref_inputs(
                    mir,
                    node,
                    &block_zones_out,
                    &block_zone_allocs_out,
                    &block_ref_sources_out,
                );
            let block = &mir.blocks[node];

            // Check for overlapping borrow clashes at each program point in this block
            let check_points = block.instructions.len();
            for (borrowed_local, borrows) in active_borrows {
                let mut has_shared_mut = false;
                let mut has_double_mut = false;
                for pt in 0..=check_points {
                    let mut mut_count = 0;
                    let mut shared_count = 0;
                    for b in borrows {
                        if Self::is_borrow_live_at(b, node, pt) {
                            if b.is_mut {
                                mut_count += 1;
                            } else {
                                shared_count += 1;
                            }
                        }
                    }
                    has_shared_mut |= mut_count > 0 && shared_count > 0;
                    has_double_mut |= mut_count > 1;
                }
                let borrowed_name = mir
                    .locals
                    .get(borrowed_local.0)
                    .map(|l| l.name.as_str())
                    .unwrap_or("<unknown>");
                if has_shared_mut {
                    self.errors.push(format!(
                        "Cannot borrow {} as shared while it is already borrowed as mutable",
                        borrowed_name
                    ));
                }
                if has_double_mut {
                    self.errors.push(format!(
                        "Cannot borrow {} as mutable more than once at a time",
                        borrowed_name
                    ));
                }
            }

            for (inst_idx, instr) in block.instructions.iter().enumerate() {
                match instr {
                    Instruction::ZoneEnter(name) => {
                        active_zones.push(name.clone());
                        let ord = enter_ordinals[&(node, inst_idx)];
                        zone_ordinals.entry(name.clone()).or_default().push(ord);
                        if let Some(loc) = Self::find_zone_allocator_local(mir, name, ord) {
                            initialized.insert(loc);
                        }
                    }
                    Instruction::ZoneExit(name) => {
                        let Some(pos) = active_zones.iter().rposition(|z| z == name) else {
                            continue;
                        };
                        let depth = active_zones[..=pos].iter().filter(|z| *z == name).count();
                        if let Some(loc) = zone_ordinals
                            .get_mut(name)
                            .and_then(Vec::pop)
                            .and_then(|ord| Self::find_zone_allocator_local(mir, name, ord))
                        {
                            initialized.remove(&loc);
                        }
                        if let Some(alloc_locals) = zone_allocations.remove(&(name.clone(), depth))
                        {
                            let reachable_from_exit = Self::blocks_reachable_from(mir, node);
                            for local in &alloc_locals {
                                let mut escaped = false;
                                if let Some(borrows) = active_borrows.get(local) {
                                    for b in borrows {
                                        let ref_locals: FxHashSet<Local> = ref_sources
                                            .iter()
                                            .filter_map(|(&r, srcs)| {
                                                srcs.contains(local).then_some(r)
                                            })
                                            .collect();
                                        let used_after_exit_in_block = !ref_locals.is_empty()
                                            && (block.instructions[inst_idx + 1..].iter().any(
                                                |later| {
                                                    Self::instruction_uses_any(later, &ref_locals)
                                                },
                                            ) || Self::terminator_uses_any(
                                                block.terminator.as_ref(),
                                                &ref_locals,
                                            ));
                                        let escapes = b.region.iter().any(|rb| {
                                            if *rb == node {
                                                Self::is_borrow_live_at(b, node, inst_idx + 1)
                                                    || used_after_exit_in_block
                                            } else {
                                                reachable_from_exit.contains(rb)
                                            }
                                        });
                                        if escapes {
                                            self.errors.push(format!("reference to zone-allocated data escapes zone '{}'", name));
                                            escaped = true;
                                            break;
                                        }
                                    }
                                }
                                if !escaped {
                                    let mut single = FxHashSet::default();
                                    single.insert(*local);
                                    for (ref_local, srcs) in &ref_sources {
                                        if srcs.contains(local) {
                                            single.insert(*ref_local);
                                        }
                                    }
                                    let used_after_exit =
                                        block.instructions[inst_idx + 1..].iter().any(|later| {
                                            Self::instruction_uses_any(later, &single)
                                        }) || Self::terminator_uses_any(
                                            block.terminator.as_ref(),
                                            &single,
                                        ) || reachable_from_exit.iter().any(|rb| {
                                            *rb != node
                                                && (mir.blocks[*rb].instructions.iter().any(
                                                    |ins| Self::instruction_uses_any(ins, &single),
                                                ) || Self::terminator_uses_any(
                                                    mir.blocks[*rb].terminator.as_ref(),
                                                    &single,
                                                ))
                                        });
                                    if used_after_exit {
                                        self.errors.push(format!(
                                            "reference to zone-allocated data escapes zone '{}'",
                                            name
                                        ));
                                    }
                                }
                            }
                        }
                        active_zones.remove(pos);
                    }
                    Instruction::Assign(place, rvalue) => {
                        self.check_rvalue(
                            rvalue,
                            &mut initialized,
                            mir,
                            active_borrows,
                            node,
                            inst_idx,
                        );
                        if let Some(borrows) = active_borrows.get(place) {
                            if borrows
                                .iter()
                                .any(|b| Self::is_borrow_live_at(b, node, inst_idx))
                            {
                                let name = mir
                                    .locals
                                    .get(place.0)
                                    .map(|l| l.name.as_str())
                                    .unwrap_or("<unknown>");
                                self.errors.push(format!(
                                    "Cannot assign to {} because it is currently borrowed",
                                    name
                                ));
                            }
                        }
                        initialized.insert(*place);
                        Self::update_ref_sources(&mut ref_sources, *place, rvalue);

                        // If allocating a new object dynamically (e.g., calling an allocator) and we are inside a zone,
                        // we tag this local as zone-allocated.
                        // For pure analysis, any local created inside a zone that is a Pointer or Adt could be zone-allocated.
                        if let Some(zone_key) = Self::current_zone_key(&active_zones) {
                            if let Some(local_decl) = mir.locals.get(place.0) {
                                if Self::may_hold_ref(&local_decl.ty) {
                                    zone_allocations.entry(zone_key).or_default().insert(*place);
                                }
                            }
                        }
                    }
                    Instruction::Call(place, callee, args) => {
                        for arg in args {
                            self.check_operand(
                                arg,
                                &mut initialized,
                                mir,
                                active_borrows,
                                node,
                                inst_idx,
                            );
                            if callee.starts_with("tide")
                                || callee == "thread_spawn"
                                || callee.starts_with("thread_spawn")
                            {
                                if let Operand::Copy(l) | Operand::Move(l) = arg {
                                    let origins = ref_sources.get(l);
                                    let mut seen_depths: FxHashMap<&str, usize> =
                                        FxHashMap::default();
                                    for zone_name in &active_zones {
                                        let depth =
                                            seen_depths.entry(zone_name.as_str()).or_insert(0);
                                        *depth += 1;
                                        if let Some(allocs) =
                                            zone_allocations.get(&(zone_name.clone(), *depth))
                                        {
                                            let escapes_origin = origins.is_some_and(|srcs| {
                                                srcs.iter().any(|o| allocs.contains(o))
                                            });
                                            if allocs.contains(l) || escapes_origin {
                                                self.errors.push(format!(
                                                    "Cannot pass zone-allocated data to background flow '{}' because it may outlive zone '{}'",
                                                    callee, zone_name
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(p) = place {
                            if let Some(borrows) = active_borrows.get(p) {
                                if borrows
                                    .iter()
                                    .any(|b| Self::is_borrow_live_at(b, node, inst_idx))
                                {
                                    let name = mir
                                        .locals
                                        .get(p.0)
                                        .map(|l| l.name.as_str())
                                        .unwrap_or("<unknown>");
                                    self.errors.push(format!(
                                        "Cannot assign to {} because it is currently borrowed",
                                        name
                                    ));
                                }
                            }
                            initialized.insert(*p);
                            Self::update_call_ref_sources(&mut ref_sources, *p, args, mir);

                            if let Some(zone_key) = Self::current_zone_key(&active_zones) {
                                if let Some(local_decl) = mir.locals.get(p.0) {
                                    if Self::may_hold_ref(&local_decl.ty) {
                                        zone_allocations.entry(zone_key).or_default().insert(*p);
                                    }
                                }
                            }
                        }
                    }
                    Instruction::StorageDead(local) => {
                        if let Some(borrows) = active_borrows.get(local) {
                            if borrows
                                .iter()
                                .any(|b| Self::is_borrow_live_at(b, node, inst_idx))
                            {
                                let name = mir
                                    .locals
                                    .get(local.0)
                                    .map(|l| l.name.as_str())
                                    .unwrap_or("<unknown>");
                                self.errors.push(format!(
                                    "Cannot drop {} because it is currently borrowed",
                                    name
                                ));
                            }
                        }
                        initialized.remove(local);
                        ref_sources.remove(local);
                    }
                    Instruction::Assert(op, _) => {
                        self.check_operand(
                            op,
                            &mut initialized,
                            mir,
                            active_borrows,
                            node,
                            inst_idx,
                        );
                    }
                    Instruction::Phi(dest, incoming) => {
                        if let Some(borrows) = active_borrows.get(dest) {
                            if borrows
                                .iter()
                                .any(|b| Self::is_borrow_live_at(b, node, inst_idx))
                            {
                                let name = mir
                                    .locals
                                    .get(dest.0)
                                    .map(|l| l.name.as_str())
                                    .unwrap_or("<unknown>");
                                self.errors.push(format!(
                                    "Cannot assign to {} because it is currently borrowed",
                                    name
                                ));
                            }
                        }
                        let mut merged: FxHashSet<Local> = FxHashSet::default();
                        for (pred, src_local) in incoming {
                            if let Some(targets) = block_ref_sources_out
                                .get(pred)
                                .and_then(|m| m.get(src_local))
                            {
                                merged.extend(targets.iter().copied());
                            }
                            if let Some(pred_zones) = block_zone_allocs_out.get(pred) {
                                for (zkey, locals) in pred_zones {
                                    if locals.contains(src_local) {
                                        zone_allocations
                                            .entry(zkey.clone())
                                            .or_default()
                                            .insert(*dest);
                                    }
                                }
                            }
                        }
                        if merged.is_empty() {
                            ref_sources.remove(dest);
                        } else {
                            ref_sources.insert(*dest, merged);
                        }
                        if !incoming.is_empty() {
                            if incoming.iter().all(|(pred, src)| {
                                init_out.get(pred).is_some_and(|s| s.contains(src))
                            }) {
                                initialized.insert(*dest);
                            } else {
                                initialized.remove(dest);
                            }
                        }
                    }
                    _ => {}
                }
            }
            match &block.terminator {
                Some(Terminator::SwitchInt(op, _, _)) => {
                    self.check_operand(
                        op,
                        &mut initialized,
                        mir,
                        active_borrows,
                        node,
                        block.instructions.len(),
                    );
                }
                Some(Terminator::Return(Some(op))) => {
                    self.check_operand(
                        op,
                        &mut initialized,
                        mir,
                        active_borrows,
                        node,
                        block.instructions.len(),
                    );
                    if let Operand::Move(ret_local) | Operand::Copy(ret_local) = op {
                        let origins = ref_sources.get(ret_local);
                        if let Some(targets) = origins {
                            for &target in targets {
                                if target.0 >= mir.arg_count {
                                    let name = mir
                                        .locals
                                        .get(target.0)
                                        .map(|l| l.name.as_str())
                                        .unwrap_or("<unknown>");
                                    self.errors.push(format!(
                                        "Cannot return reference to local variable: {}",
                                        name
                                    ));
                                }
                            }
                        }
                        let mut seen_depths: FxHashMap<&str, usize> = FxHashMap::default();
                        for zone_name in &active_zones {
                            let depth = seen_depths.entry(zone_name.as_str()).or_insert(0);
                            *depth += 1;
                            if let Some(allocs) = zone_allocations.get(&(zone_name.clone(), *depth))
                            {
                                let escapes_origin = origins
                                    .is_some_and(|srcs| srcs.iter().any(|o| allocs.contains(o)));
                                if allocs.contains(ret_local) || escapes_origin {
                                    self.errors.push(format!(
                                        "Cannot return zone-allocated data because it would escape zone '{}'",
                                        zone_name
                                    ));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn check_rvalue(
        &mut self,
        rvalue: &Rvalue,
        initialized: &mut FxHashSet<Local>,
        mir: &MirBody,
        active_borrows: &FxHashMap<Local, Vec<ActiveBorrow>>,
        block: izel_mir::BlockId,
        inst_idx: usize,
    ) {
        match rvalue {
            Rvalue::Use(op) => {
                self.check_operand(op, initialized, mir, active_borrows, block, inst_idx)
            }
            Rvalue::Binary(_, l, r) => {
                self.check_operand(l, initialized, mir, active_borrows, block, inst_idx);
                self.check_operand(r, initialized, mir, active_borrows, block, inst_idx);
            }
            Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                self.check_operand(op, initialized, mir, active_borrows, block, inst_idx)
            }
            Rvalue::Array(ops) => {
                for op in ops {
                    self.check_operand(op, initialized, mir, active_borrows, block, inst_idx);
                }
            }
            Rvalue::Ref(local, _) => {
                if !initialized.contains(local) {
                    let name = mir
                        .locals
                        .get(local.0)
                        .map(|l| l.name.as_str())
                        .unwrap_or("<unknown>");
                    self.errors.push(format!(
                        "Cannot borrow uninitialized or moved variable: {}",
                        name
                    ));
                }
            }
        }
    }

    fn check_operand(
        &mut self,
        op: &Operand,
        initialized: &mut FxHashSet<Local>,
        mir: &MirBody,
        active_borrows: &FxHashMap<Local, Vec<ActiveBorrow>>,
        block: izel_mir::BlockId,
        inst_idx: usize,
    ) {
        match op {
            Operand::Move(local) | Operand::Copy(local) => {
                let Some(local_decl) = mir.locals.get(local.0) else {
                    return;
                };
                if !initialized.contains(local) {
                    self.errors.push(format!(
                        "Use of uninitialized or moved variable: {}",
                        local_decl.name
                    ));
                }

                // Check if moving borrowed data or reading mutably borrowed data
                if let Some(borrows) = active_borrows.get(local) {
                    let is_live_at_point =
                        |b: &ActiveBorrow| Self::is_borrow_live_at(b, block, inst_idx);
                    if let Operand::Move(_) = op {
                        if borrows.iter().any(is_live_at_point) {
                            self.errors.push(format!(
                                "Cannot move {} because it is currently borrowed",
                                local_decl.name
                            ));
                        }
                    } else if borrows.iter().any(|b| b.is_mut && is_live_at_point(b)) {
                        self.errors.push(format!(
                            "Cannot read {} because it is currently mutably borrowed",
                            local_decl.name
                        ));
                    }
                }

                let ty = &local_decl.ty;
                if !self.is_type_copyable(ty) {
                    if let Operand::Move(_) = op {
                        initialized.remove(local);
                    } else {
                        self.errors.push(format!(
                            "Cannot copy non-copyable type {:?} for variable {}",
                            ty, local_decl.name
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    fn is_type_copyable(&self, ty: &Type) -> bool {
        match ty {
            Type::Prim(p) => !matches!(p, izel_typeck::type_system::PrimType::ZoneAllocator),
            Type::Pointer(_, is_mut, _) => !*is_mut, // Shared pointers are copyable, mutable ones are NOT
            Type::Witness(_) | Type::BuiltinWitness(_, _) => true, // Zero-cost erased proof tokens are always copyable
            Type::Optional(inner) => self.is_type_copyable(inner),
            Type::Error => true, // Treat errors as copyable to avoid cascading errors
            _ => false,
        }
    }
}

pub struct LivenessAnalysis {
    pub live_in: FxHashMap<izel_mir::BlockId, FxHashSet<Local>>,
    pub live_out: FxHashMap<izel_mir::BlockId, FxHashSet<Local>>,
}

impl LivenessAnalysis {
    pub fn compute(mir: &MirBody) -> Self {
        let mut live_in: FxHashMap<_, FxHashSet<Local>> = FxHashMap::default();
        let mut live_out: FxHashMap<_, FxHashSet<Local>> = FxHashMap::default();

        let mut changed = true;
        while changed {
            changed = false;

            for node in mir.blocks.node_indices() {
                // LiveOut[n] = U { LiveIn[s] | s in successors(n) }
                let mut new_live_out = FxHashSet::default();
                for successor in BorrowChecker::block_successors(mir, node) {
                    if let Some(s_live_in) = live_in.get(&successor) {
                        new_live_out.extend(s_live_in.iter().cloned());
                    }
                }

                if live_out.get(&node) != Some(&new_live_out) {
                    live_out.insert(node, new_live_out.clone());
                    changed = true;
                }

                // LiveIn[n] = Use[n] U (LiveOut[n] - Def[n])
                let block = &mir.blocks[node];
                let (uses, defs) = Self::get_block_uses_defs(block);

                let mut new_live_in = uses;
                for local in &new_live_out {
                    if !defs.contains(local) {
                        new_live_in.insert(*local);
                    }
                }

                if live_in.get(&node) != Some(&new_live_in) {
                    live_in.insert(node, new_live_in);
                    changed = true;
                }
            }
        }

        Self { live_in, live_out }
    }

    fn get_block_uses_defs(block: &izel_mir::BasicBlock) -> (FxHashSet<Local>, FxHashSet<Local>) {
        let mut uses = FxHashSet::default();
        let mut defs = FxHashSet::default();

        for instr in &block.instructions {
            match instr {
                Instruction::Assign(local, rvalue) => {
                    Self::get_rvalue_uses(rvalue, &mut uses, &defs);
                    defs.insert(*local);
                }
                Instruction::Call(local, _, args) => {
                    for arg in args {
                        Self::get_operand_use(arg, &mut uses, &defs);
                    }
                    if let Some(l) = local {
                        defs.insert(*l);
                    }
                }
                Instruction::Assert(op, _) => {
                    Self::get_operand_use(op, &mut uses, &defs);
                }
                Instruction::Phi(dest, incoming) => {
                    for (_, src_local) in incoming {
                        if !defs.contains(src_local) {
                            uses.insert(*src_local);
                        }
                    }
                    defs.insert(*dest);
                }
                _ => {}
            }
        }

        match &block.terminator {
            Some(Terminator::SwitchInt(op, _, _)) | Some(Terminator::Return(Some(op))) => {
                Self::get_operand_use(op, &mut uses, &defs);
            }
            _ => {}
        }

        (uses, defs)
    }

    fn get_rvalue_uses(rv: &Rvalue, uses: &mut FxHashSet<Local>, defs: &FxHashSet<Local>) {
        match rv {
            Rvalue::Use(op) => Self::get_operand_use(op, uses, defs),
            Rvalue::Binary(_, l, r) => {
                Self::get_operand_use(l, uses, defs);
                Self::get_operand_use(r, uses, defs);
            }
            Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => Self::get_operand_use(op, uses, defs),
            Rvalue::Array(ops) => {
                for op in ops {
                    Self::get_operand_use(op, uses, defs);
                }
            }
            Rvalue::Ref(local, _) => {
                if !defs.contains(local) {
                    uses.insert(*local);
                }
            }
        }
    }

    fn get_operand_use(op: &Operand, uses: &mut FxHashSet<Local>, defs: &FxHashSet<Local>) {
        match op {
            Operand::Copy(local) | Operand::Move(local) if !defs.contains(local) => {
                uses.insert(*local);
            }
            _ => {}
        }
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_mir::{Instruction, Local, LocalData, MirBody, Operand, Rvalue};
    use izel_typeck::type_system::Type;

    #[test]
    fn test_move_error() {
        let mut mir = MirBody::new();
        let local0 = Local(0);
        // Using a non-copyable type (Adt)
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Adt(izel_resolve::DefId(0)),
        });
        let local1 = Local(1);
        mir.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Adt(izel_resolve::DefId(0)),
        });
        let local2 = Local(2);
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Adt(izel_resolve::DefId(0)),
        });

        let block = mir.blocks.node_weight_mut(mir.entry).unwrap();
        // x = 1
        block.instructions.push(Instruction::Assign(
            local0,
            Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
        ));
        // y = move x
        block.instructions.push(Instruction::Assign(
            local1,
            Rvalue::Use(Operand::Move(local0)),
        ));
        // z = move x (ERROR)
        block.instructions.push(Instruction::Assign(
            local2,
            Rvalue::Use(Operand::Move(local0)),
        ));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err());
        assert!(res.unwrap_err()[0].contains("Use of uninitialized or moved variable: x"));
    }

    #[test]
    fn test_borrow_clash() {
        let mut mir = MirBody::new();
        let x = Local(0);
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Adt(izel_resolve::DefId(0)),
        });
        let y = Local(1);
        mir.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                true,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        let z = Local(2);
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });

        let block = mir.blocks.node_weight_mut(mir.entry).unwrap();
        // x = 1
        block.instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
        ));
        // y = &~x (mutable borrow)
        block
            .instructions
            .push(Instruction::Assign(y, Rvalue::Ref(x, true)));
        // z = &x (immutable borrow - CLASH)
        block
            .instructions
            .push(Instruction::Assign(z, Rvalue::Ref(x, false)));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err());
        assert!(res
            .unwrap_err()
            .iter()
            .any(|e| e.contains("already borrowed as mutable")));
    }

    #[test]
    fn test_move_while_borrowed() {
        let mut mir = MirBody::new();
        let x = Local(0);
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Adt(izel_resolve::DefId(0)),
        });
        let y = Local(1);
        mir.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });

        let block = mir.blocks.node_weight_mut(mir.entry).unwrap();
        // x = ADT
        block.instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
        ));
        // y = &x (borrow)
        block
            .instructions
            .push(Instruction::Assign(y, Rvalue::Ref(x, false)));
        // z = move x (ERROR: x is borrowed)
        block
            .instructions
            .push(Instruction::Assign(Local(2), Rvalue::Use(Operand::Move(x))));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err());
        assert!(res
            .unwrap_err()
            .iter()
            .any(|e| e.contains("Cannot move x because it is currently borrowed")));
    }

    #[test]
    fn test_zone_escape_detected() {
        let mut mir = MirBody::new();
        let alloc_local = Local(0); // The local allocated inside the zone
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        let out_local = Local(1); // The local outside the zone that's borrowed into
        mir.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });

        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // zone enter
        let b2 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // inside zone
        let b3 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // zone exit

        mir.entry = b1;

        // Block 1: Enter zone, transition to B2
        mir.blocks
            .node_weight_mut(b1)
            .unwrap()
            .instructions
            .push(Instruction::ZoneEnter("temp".to_string()));
        mir.blocks.node_weight_mut(b1).unwrap().terminator = Some(Terminator::Goto(b2));
        mir.blocks.add_edge(b1, b2, ControlFlow::Unconditional);

        // Block 2: Allocate x (pointer), y = &x, transition to B3
        mir.blocks
            .node_weight_mut(b2)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                alloc_local,
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))), // Dummy alloc
            ));
        mir.blocks
            .node_weight_mut(b2)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                out_local,
                Rvalue::Ref(alloc_local, false),
            ));
        mir.blocks.node_weight_mut(b2).unwrap().terminator = Some(Terminator::Goto(b3));
        mir.blocks.add_edge(b2, b3, ControlFlow::Unconditional);

        // Block 3: Exit zone, use y
        mir.blocks
            .node_weight_mut(b3)
            .unwrap()
            .instructions
            .push(Instruction::ZoneExit("temp".to_string()));
        mir.blocks
            .node_weight_mut(b3)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Copy(out_local)), // use y
            ));
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err());
        assert!(res
            .unwrap_err()
            .iter()
            .any(|e| e.contains("escapes zone 'temp'")));
    }

    #[test]
    fn test_zone_no_escape() {
        let mut mir = MirBody::new();
        let alloc_local = Local(0); // The local allocated inside the zone
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        let ref_local = Local(1); // the reference
        mir.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });

        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // zone enter
        let b2 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // inside zone
        let b3 = mir.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        }); // zone exit

        mir.entry = b1;

        // Block 1: Enter zone, transition to B2
        mir.blocks
            .node_weight_mut(b1)
            .unwrap()
            .instructions
            .push(Instruction::ZoneEnter("temp".to_string()));
        mir.blocks.node_weight_mut(b1).unwrap().terminator = Some(Terminator::Goto(b2));
        mir.blocks.add_edge(b1, b2, ControlFlow::Unconditional);

        // Block 2: Allocate x (pointer), y = &x, use y, transition to B3
        mir.blocks
            .node_weight_mut(b2)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                alloc_local,
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))), // Dummy alloc
            ));
        mir.blocks
            .node_weight_mut(b2)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                ref_local,
                Rvalue::Ref(alloc_local, false),
            ));
        mir.blocks
            .node_weight_mut(b2)
            .unwrap()
            .instructions
            .push(Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Copy(ref_local)), // use y INSIDE zone
            ));
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        mir.blocks.node_weight_mut(b2).unwrap().terminator = Some(Terminator::Goto(b3));
        mir.blocks.add_edge(b2, b3, ControlFlow::Unconditional);

        // Block 3: Exit zone, NO usage of y
        mir.blocks
            .node_weight_mut(b3)
            .unwrap()
            .instructions
            .push(Instruction::ZoneExit("temp".to_string()));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_ok());
    }

    #[test]
    fn test_borrow_remaining_edge_paths() {
        use izel_mir::{BasicBlock, Constant, LocalData, Terminator};
        let mut checker = BorrowChecker::new();

        // Empty MirBody (no entry node in graph)
        let mut empty_mir = MirBody::new();
        empty_mir.blocks.clear();
        let _ = checker.check(&empty_mir);

        // Block with no terminator, zone call with non-zone arg, and borrow in another block
        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "x".to_string(),
            ty: Type::Adt(izel_resolve::DefId(1)),
        });
        mir.locals.push(LocalData {
            name: "r".to_string(),
            ty: Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(1))),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "p".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Call(
                    None,
                    "zone_enter".to_string(),
                    vec![Operand::Constant(Constant::Str("z".to_string()))],
                ),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Call(
                    None,
                    "tide_spawn".to_string(),
                    vec![Operand::Copy(Local(0)), Operand::Constant(Constant::Int(1))],
                ),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
                Instruction::ZoneEnter("z".to_string()),
                Instruction::Call(Some(Local(2)), "make_prim".to_string(), vec![]),
            ],
            terminator: None,
        });
        mir.blocks[mir.entry].terminator = Some(Terminator::Goto(b1));
        let b2 = mir.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Move(Local(0))),
            )],
            terminator: None,
        });
        mir.blocks[b1].terminator = Some(Terminator::Goto(b2));
        let _ = checker.check(&mir);
    }

    #[test]
    fn test_v029_storage_dead_assert_phi_and_thread_spawn_zone_escape() {
        use izel_mir::{Constant, LocalData};
        use izel_resolve::DefId;
        use izel_typeck::type_system::Lifetime;

        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "x".to_string(),
            ty: Type::Adt(DefId(1)),
        });
        mir.locals.push(LocalData {
            name: "r".to_string(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
                false,
                Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "p".to_string(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        let x = Local(0);
        let r = Local(1);
        let phi_dst = Local(2);

        let b0 = mir.entry;
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneEnter("z".to_string()));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[b0].instructions.push(Instruction::Call(
            None,
            "thread_spawn".to_string(),
            vec![Operand::Copy(x)],
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneExit("z".to_string()));
        mir.blocks[b0]
            .instructions
            .push(Instruction::StorageDead(x));
        mir.blocks[b0].instructions.push(Instruction::Assert(
            Operand::Move(x),
            "post-dead".to_string(),
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::Phi(phi_dst, vec![(b0, r)]));
        mir.blocks[b0].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(r), vec![(0, b0)], b0));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err(), "expected borrow/zone errors");
        let errs = res.unwrap_err().join("\n");
        assert!(
            errs.contains("thread_spawn"),
            "expected thread_spawn zone escape error, got: {errs}"
        );
        assert!(
            errs.contains("uninitialized or moved"),
            "expected post-StorageDead Assert use error, got: {errs}"
        );
    }

    #[test]
    fn test_v0292_borrow_full_edge_cases() {
        use izel_mir::{BasicBlock, BinOp, Constant, LocalData};
        use izel_resolve::DefId;
        use izel_typeck::type_system::Lifetime;

        let mut mir = MirBody::new();
        let l_s = Local(0);
        let l_s2 = Local(1);
        let l_rmut = Local(2);
        let l_ra1 = Local(3);
        let l_ra2 = Local(4);
        let l_opt = Local(5);
        let l_err = Local(6);
        let l_z = Local(7);
        let l_rz = Local(8);
        let l_phi = Local(9);
        mir.locals.push(LocalData {
            name: "s".into(),
            ty: Type::Adt(DefId(1)),
        });
        mir.locals.push(LocalData {
            name: "s2".into(),
            ty: Type::Adt(DefId(2)),
        });
        mir.locals.push(LocalData {
            name: "r_mut".into(),
            ty: Type::Pointer(Box::new(Type::Adt(DefId(1))), true, Lifetime::Static),
        });
        mir.locals.push(LocalData {
            name: "r_alias".into(),
            ty: Type::Pointer(Box::new(Type::Adt(DefId(1))), true, Lifetime::Static),
        });
        mir.locals.push(LocalData {
            name: "r_alias2".into(),
            ty: Type::Pointer(Box::new(Type::Adt(DefId(1))), true, Lifetime::Static),
        });
        mir.locals.push(LocalData {
            name: "opt".into(),
            ty: Type::Optional(Box::new(Type::Prim(
                izel_typeck::type_system::PrimType::I32,
            ))),
        });
        mir.locals.push(LocalData {
            name: "err".into(),
            ty: Type::Error,
        });
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        mir.locals.push(LocalData {
            name: "rz".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
                false,
                Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "phi_dst".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });

        let bb0 = mir.entry;
        let bb1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let bb2 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[bb0].instructions.extend([
            Instruction::Assign(l_s, Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(l_s2, Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            Instruction::Assign(l_opt, Rvalue::Use(Operand::Constant(Constant::Int(3)))),
            Instruction::Assign(l_err, Rvalue::Use(Operand::Constant(Constant::Int(4)))),
            Instruction::Assign(l_rmut, Rvalue::Ref(l_s, true)),
            Instruction::Assign(l_ra1, Rvalue::Use(Operand::Copy(l_rmut))),
            Instruction::Assign(l_ra2, Rvalue::Use(Operand::Copy(l_ra1))),
            Instruction::Assign(l_s, Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            Instruction::Call(Some(l_s), "make_str".into(), vec![]),
            Instruction::Assign(l_opt, Rvalue::Use(Operand::Copy(l_s))),
            Instruction::Assign(
                l_err,
                Rvalue::Binary(BinOp::Add, Operand::Move(l_s2), Operand::Copy(l_opt)),
            ),
            Instruction::Assign(l_err, Rvalue::Use(Operand::Copy(Local(999)))),
            Instruction::ZoneEnter("z".into()),
            Instruction::Assign(l_z, Rvalue::Use(Operand::Constant(Constant::Int(10)))),
            Instruction::Assign(l_rz, Rvalue::Ref(l_z, false)),
            Instruction::ZoneExit("z".into()),
            Instruction::Assign(
                l_opt,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(l_rz),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Call(None, "sink".into(), vec![Operand::Copy(l_rz)]),
        ]);
        mir.blocks[bb0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(l_rz),
            vec![(1, bb1)],
            bb2,
        ));
        mir.blocks
            .add_edge(bb0, bb1, ControlFlow::Conditional(true));
        mir.blocks
            .add_edge(bb0, bb2, ControlFlow::Conditional(false));

        mir.blocks[bb1].instructions.extend([
            Instruction::Phi(l_phi, vec![(bb0, l_ra2)]),
            Instruction::StorageDead(l_ra2),
        ]);
        mir.blocks[bb1].terminator = Some(Terminator::Goto(bb2));
        mir.blocks.add_edge(bb1, bb2, ControlFlow::Unconditional);

        mir.blocks[bb2].instructions.push(Instruction::Call(
            None,
            "use_ref".into(),
            vec![Operand::Copy(l_ra1)],
        ));
        mir.blocks[bb2].terminator = Some(Terminator::Return(Some(Operand::Copy(l_opt))));

        let mut bc = BorrowChecker::new();
        assert!(bc.is_type_copyable(&Type::Optional(Box::new(Type::Prim(
            izel_typeck::type_system::PrimType::I32
        )))));
        assert!(bc.is_type_copyable(&Type::Error));
        let res = bc.check(&mir);
        assert!(res.is_err());
        let errs = res.unwrap_err().join("\n");
        assert!(
            errs.contains("Cannot assign to s because it is currently borrowed"),
            "{errs}"
        );
        assert!(
            errs.contains("Cannot read s because it is currently mutably borrowed"),
            "{errs}"
        );
    }

    #[test]
    fn test_v0292_zone_escape_after_exit_in_binary_call_and_terminator() {
        use izel_mir::{BasicBlock, BinOp, Constant, ControlFlow, LocalData, Terminator};
        // Test Binary, Call, and SwitchInt/Return using a zone-ref after ZoneExit
        for mode in 0..3 {
            let mut mir = MirBody::new();
            let ptr_ty = Type::Pointer(
                Box::new(Type::Adt(izel_resolve::DefId(0))),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            );
            for name in ["zval", "other", "r_z", "r_other", "out"] {
                mir.locals.push(LocalData {
                    name: name.into(),
                    ty: ptr_ty.clone(),
                });
            }
            let e = mir.entry;
            let b_after = mir.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            mir.blocks.add_edge(e, b_after, ControlFlow::Unconditional);
            mir.blocks[e].instructions.extend([
                Instruction::ZoneEnter("scratch".into()),
                Instruction::StorageLive(Local(0)),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Assign(Local(2), Rvalue::Ref(Local(0), false)),
                Instruction::Assign(Local(3), Rvalue::Ref(Local(1), false)),
                Instruction::ZoneExit("scratch".into()),
            ]);
            match mode {
                0 => {
                    mir.blocks[e].instructions.push(Instruction::Assign(
                        Local(4),
                        Rvalue::Binary(
                            BinOp::Add,
                            Operand::Copy(Local(2)),
                            Operand::Constant(Constant::Int(1)),
                        ),
                    ));
                    mir.blocks[e].terminator = Some(Terminator::Goto(b_after));
                }
                1 => {
                    mir.blocks[e].instructions.push(Instruction::Call(
                        None,
                        "sink".into(),
                        vec![Operand::Copy(Local(2))],
                    ));
                    mir.blocks[e].terminator = Some(Terminator::Goto(b_after));
                }
                _ => {
                    mir.blocks[e].terminator = Some(Terminator::SwitchInt(
                        Operand::Copy(Local(2)),
                        vec![(1, b_after)],
                        b_after,
                    ));
                }
            }
            mir.blocks[b_after].terminator = Some(Terminator::Return(None));

            let mut bc = BorrowChecker::new();
            let res = bc.check(&mir);
            assert!(res.is_err(), "mode {mode} should detect zone escape");
        }
    }

    #[test]
    fn test_borrow_checker_edge_branches() {
        use izel_mir::{BasicBlock, BinOp, Constant, ControlFlow, LocalData, Terminator};
        let ptr_ty = Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(0))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        );
        // 1. Alias cycle (a = b; b = a) + borrow used in another block + Call/StorageDead before borrow
        let mut mir = MirBody::new();
        for (name, ty) in [
            ("a", Type::Prim(izel_typeck::type_system::PrimType::I64)),
            ("b", Type::Prim(izel_typeck::type_system::PrimType::I64)),
            ("r", ptr_ty.clone()),
        ] {
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
        }
        let (a, b, r) = (Local(0), Local(1), Local(2));
        let bb0 = mir.entry;
        let bb1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks.add_edge(bb0, bb1, ControlFlow::Unconditional);
        mir.blocks[bb0].instructions.extend([
            Instruction::Call(Some(a), "init_a".into(), vec![]),
            Instruction::StorageDead(a),
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(b, Rvalue::Use(Operand::Copy(a))),
            Instruction::Assign(a, Rvalue::Use(Operand::Copy(b))),
            Instruction::Assign(r, Rvalue::Ref(a, false)),
            Instruction::Phi(b, vec![(bb0, a)]),
            Instruction::Assert(Operand::Move(Local(999)), "oob".into()),
        ]);
        mir.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
        mir.blocks[bb1]
            .instructions
            .push(Instruction::Assert(Operand::Copy(r), "use_r".into()));
        mir.blocks[bb1].terminator = Some(Terminator::Return(Some(Operand::Move(a))));
        let mut bc = BorrowChecker::new();
        let _ = bc.check(&mir);

        // 2. Zone with oob Assign/Call + ZoneExit with Assert/Binary rhs ref use + thread_spawn with ref origin
        let mut mir2 = MirBody::new();
        for name in ["z_ptr", "z_ref"] {
            mir2.locals.push(LocalData {
                name: name.into(),
                ty: ptr_ty.clone(),
            });
        }
        let (z_ptr, z_ref) = (Local(0), Local(1));
        let e0 = mir2.entry;
        mir2.blocks[e0].instructions.extend([
            Instruction::ZoneEnter("z".into()),
            Instruction::Assign(z_ptr, Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Assign(Local(999), Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Call(Some(Local(999)), "mk".into(), vec![]),
            Instruction::Assign(z_ref, Rvalue::Ref(z_ptr, false)),
            Instruction::Call(None, "thread_spawn".into(), vec![Operand::Copy(z_ref)]),
            Instruction::ZoneExit("z".into()),
            Instruction::Assign(
                z_ptr,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Copy(z_ref),
                ),
            ),
            Instruction::Assert(Operand::Copy(z_ref), "after_exit".into()),
        ]);
        mir2.blocks[e0].terminator = Some(Terminator::Return(None));
        let mut bc2 = BorrowChecker::new();
        assert!(bc2.check(&mir2).is_err());

        // 3. ZoneExit where borrow has empty ref_locals (clobbered before ZoneExit)
        let mut mir3 = MirBody::new();
        mir3.locals.push(LocalData {
            name: "x".into(),
            ty: ptr_ty,
        });
        let x = Local(0);
        let e3 = mir3.entry;
        mir3.blocks[e3].instructions.extend([
            Instruction::ZoneEnter("z3".into()),
            Instruction::Assign(x, Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Assign(x, Rvalue::Ref(x, false)),
            Instruction::Call(Some(x), "clobber".into(), vec![]),
            Instruction::ZoneExit("z3".into()),
        ]);
        mir3.blocks[e3].terminator = Some(Terminator::Return(None));
        let mut bc3 = BorrowChecker::new();
        let _ = bc3.check(&mir3);
    }

    #[test]
    fn test_v0302_borrow_unit_100_percent_coverage() {
        let mut bc_def = BorrowChecker::default();
        assert!(bc_def.errors.is_empty());

        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let ptr_i64 = Type::Pointer(
            Box::new(i64_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut_ptr_i64 = Type::Pointer(
            Box::new(i64_ty.clone()),
            true,
            izel_typeck::type_system::Lifetime::Static,
        );
        // Copyable Witness type (L740)
        assert!(bc_def.is_type_copyable(&Type::Witness(Box::new(i64_ty.clone()))));

        // Cover: arg_count >= 1 (L218), Unary (L196, L662, L847), Ref (L850),
        // SwitchInt distinct default (L162), double mut borrow (L354), mismatched ZoneExit (L373),
        // returning ref to local (L625-631), borrowing uninitialized local (L666-671),
        // thread_spawn directly on zone-allocated local (L532), and post-ZoneExit ref uses (L424, L430, L438).
        let mut mir = MirBody::new();
        mir.arg_count = 1;
        for (name, ty) in [
            ("arg0", i64_ty.clone()),
            ("loc", i64_ty.clone()),
            ("uninit", i64_ty.clone()),
            ("r1", mut_ptr_i64.clone()),
            ("r2", mut_ptr_i64.clone()),
            ("u", i64_ty.clone()),
            ("zloc", i64_ty.clone()),
            ("zref", ptr_i64.clone()),
            ("zref2", ptr_i64.clone()),
            ("tmp", i64_ty.clone()),
        ] {
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
        }
        let e = mir.entry;
        let b_then = mir.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_def = mir.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks[e].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            // Unary op on initialized local (L196, L662, L847)
            Instruction::Assign(
                Local(5),
                Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Copy(Local(1))),
            ),
            // Double mut borrow (L354)
            Instruction::Assign(Local(3), Rvalue::Ref(Local(1), true)),
            Instruction::Assign(Local(4), Rvalue::Ref(Local(1), true)),
            // Borrow uninitialized local (L666-671)
            Instruction::Assign(Local(9), Rvalue::Ref(Local(2), false)),
            // Mismatched ZoneExit (L373)
            Instruction::ZoneExit("wrong_zone".into()),
            // ZoneEnter + zone-allocated local + thread_spawn on direct zone local (L532)
            Instruction::ZoneEnter("z".into()),
            Instruction::Call(Some(Local(6)), "z_alloc".into(), vec![]),
            Instruction::Call(
                None,
                "thread_spawn_bg".into(),
                vec![Operand::Copy(Local(6))],
            ),
            Instruction::Assign(Local(7), Rvalue::Ref(Local(6), false)),
            // Alias copy twice (L93)
            Instruction::Assign(Local(8), Rvalue::Use(Operand::Copy(Local(7)))),
            Instruction::Assign(Local(8), Rvalue::Use(Operand::Copy(Local(7)))),
            Instruction::ZoneExit("z".into()),
            // Use zref on RHS of Binary (L424) and in Assert (L430) after ZoneExit
            Instruction::Assign(
                Local(9),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Copy(Local(7)),
                ),
            ),
            Instruction::Assert(Operand::Copy(Local(7)), "check".into()),
        ];
        mir.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b_then)],
            b_def,
        ));
        mir.blocks[b_then].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
        mir.blocks[b_def].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(7)))));

        let res = bc_def.check(&mir);
        assert!(res.is_err());

        // Also test post-ZoneExit Terminator::Return using ref_local directly in same block (L438)
        let mut mir_ret = MirBody::new();
        mir_ret.locals.push(LocalData {
            name: "zloc".into(),
            ty: i64_ty.clone(),
        });
        mir_ret.locals.push(LocalData {
            name: "zref".into(),
            ty: ptr_i64.clone(),
        });
        let er = mir_ret.entry;
        mir_ret.blocks[er].instructions = vec![
            Instruction::ZoneEnter("z".into()),
            Instruction::Call(Some(Local(0)), "z_alloc".into(), vec![]),
            Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
            Instruction::ZoneExit("z".into()),
        ];
        mir_ret.blocks[er].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let mut bc_ret = BorrowChecker::new();
        assert!(bc_ret.check(&mir_ret).is_err());

        // Wave 5C: cover remaining borrow branches (L36, L204, L285, L375, L424, L430, L438, L532, L605, L623, L625)
        let mut mir_w5 = MirBody::new();
        mir_w5.arg_count = 1;
        mir_w5.locals.push(LocalData {
            name: "arg0".into(),
            ty: i64_ty.clone(),
        }); // Local(0) - copyable arg
        mir_w5.locals.push(LocalData {
            name: "zloc".into(),
            ty: i64_ty.clone(),
        }); // Local(1) - zone alloc
        mir_w5.locals.push(LocalData {
            name: "zref".into(),
            ty: ptr_i64.clone(),
        }); // Local(2) - ref to zloc
        mir_w5.locals.push(LocalData {
            name: "other".into(),
            ty: i64_ty.clone(),
        }); // Local(3) - non-zone
        mir_w5.locals.push(LocalData {
            name: "aref".into(),
            ty: ptr_i64.clone(),
        }); // Local(4) - ref to arg0
        mir_w5.locals.push(LocalData {
            name: "tmp".into(),
            ty: i64_ty.clone(),
        }); // Local(5)
        let e5 = mir_w5.entry;
        mir_w5.blocks[e5].instructions = vec![
            // Move copyable local (L204 false)
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Move(Local(0)))),
            // Empty Phi (L285 false, L605 false)
            Instruction::Phi(Local(5), vec![]),
            // ZoneExit for unknown zone (L375 None)
            Instruction::ZoneExit("unknown_zone".into()),
            // Active zone with zloc & zref: pass zref (origin in allocs, l not in allocs -> L532 rhs true)
            // and pass non-zone Local(3) (-> L532 both false) to tide_spawn
            Instruction::ZoneEnter("z2".into()),
            Instruction::Call(Some(Local(1)), "z_alloc".into(), vec![]),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::Call(
                None,
                "tide_spawn".into(),
                vec![Operand::Copy(Local(2)), Operand::Copy(Local(3))],
            ),
            Instruction::ZoneExit("z2".into()),
            // Binary where lhs is non-ref and rhs IS ref (L424 rhs true)
            Instruction::Assign(
                Local(5),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(3)), Operand::Copy(Local(2))),
            ),
            // Assert using ref_local (L430 true) and non-ref (L430 false)
            Instruction::Assert(Operand::Copy(Local(2)), "ref".into()),
            Instruction::Assert(Operand::Copy(Local(3)), "nonref".into()),
            // Ref to arg0 (Local(0) < arg_count -> L625 false)
            Instruction::Assign(Local(4), Rvalue::Ref(Local(0), false)),
        ];
        // Return ref to arg0 (L625 false, L438 false since Local(4) is not in z2 ref_locals)
        mir_w5.blocks[e5].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        let mut bc_w5 = BorrowChecker::new();
        let _ = bc_w5.check(&mir_w5);

        // Return constant (L623 false)
        let mut mir_const = MirBody::new();
        let ec = mir_const.entry;
        mir_const.blocks[ec].terminator = Some(Terminator::Return(Some(Operand::Constant(
            izel_mir::Constant::Int(1),
        ))));
        let mut bc_const = BorrowChecker::new();
        assert!(bc_const.check(&mir_const).is_ok());

        // Loop back-edge to same block so an earlier instruction checks a borrow from a later origin_inst (L36 false)
        let mut mir_loop = MirBody::new();
        mir_loop.locals.push(LocalData {
            name: "x".into(),
            ty: i64_ty,
        });
        mir_loop.locals.push(LocalData {
            name: "r".into(),
            ty: ptr_i64,
        });
        let el = mir_loop.entry;
        mir_loop.blocks[el].instructions = vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
            ),
            Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
        ];
        mir_loop.blocks[el].terminator = Some(Terminator::Goto(el));
        let mut bc_loop = BorrowChecker::new();
        let _ = bc_loop.check(&mir_loop);
    }

    #[test]
    fn wave7_borrow_remaining_branches() {
        use izel_mir::{
            BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody,
            Operand, Rvalue, Terminator,
        };

        // Case 1: L36 (block != b.origin_block), L424 (Binary rhs not in ref_locals & in ref_locals),
        // L430 (Assert with ref_local & non-ref_local), L438 (Return/SwitchInt with ref_local & non-ref_local)
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "ret".into(),
        }); // _0
        body.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Adt(izel_resolve::DefId(0)),
            name: "zval".into(),
        }); // _1
        body.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "r".into(),
        }); // _2
        body.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "other".into(),
        }); // _3

        let b0 = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("z".into()),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
                Instruction::ZoneExit("z".into()),
                // Binary with neither operand in ref_locals (L424 F)
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(BinOp::Add, Operand::Copy(Local(3)), Operand::Copy(Local(3))),
                ),
                // Assert with non-ref local (L430 F)
                Instruction::Assert(Operand::Copy(Local(3)), "ok".into()),
                // Assert with ref local (L430 T)
                Instruction::Assert(Operand::Copy(Local(2)), "ref".into()),
            ],
            terminator: None,
        });
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![
                // Use _1 in another block so borrow spans b0 -> b1 (L36 F when checking in b1)
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(1)))),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        body.blocks[b0].terminator = Some(Terminator::Goto(b1));
        body.entry = b0;
        body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
        let mut checker = BorrowChecker::new();
        let _ = checker.check(&body);
        assert!(!checker.errors.is_empty());

        // Case 2: L438 T and F on Return/SwitchInt after ZoneExit in same block
        let mut body2 = MirBody::new();
        body2.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "ret".into(),
        });
        body2.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Adt(izel_resolve::DefId(0)),
            name: "zval".into(),
        });
        body2.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "r".into(),
        });
        body2.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "other".into(),
        });
        let b2_0 = body2.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("z".into()),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
                Instruction::ZoneExit("z".into()),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        body2.entry = b2_0;
        let mut c2 = BorrowChecker::new();
        let _ = c2.check(&body2);
        assert!(!c2.errors.is_empty());

        let mut body3 = MirBody::new();
        body3.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "ret".into(),
        });
        body3.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Adt(izel_resolve::DefId(0)),
            name: "zval".into(),
        });
        body3.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "r".into(),
        });
        body3.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "other".into(),
        });
        let s0 = body3.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("z".into()),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
                Instruction::ZoneExit("z".into()),
            ],
            terminator: None,
        });
        let s1 = body3.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body3.blocks[s0].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(Local(3)), vec![], s1));
        body3.entry = s0;
        body3.blocks.add_edge(s0, s1, ControlFlow::Unconditional);
        let mut c3 = BorrowChecker::new();
        let _ = c3.check(&body3);

        // Case 3: L532 (allocs.contains(&origin) == true when allocs.contains(l) == false)
        // r is allocated outside zone (or not in allocs), points to zval which IS in allocs,
        // and r is passed to thread_spawn while inside zone!
        let mut body4 = MirBody::new();
        body4.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "ret".into(),
        });
        body4.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Adt(izel_resolve::DefId(0)),
            name: "zval".into(),
        });
        body4.locals.push(LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "r".into(),
        });
        let b4_0 = body4.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("z".into()),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                // r = &zval inside zone (r is Prim I64 so NOT in zone_allocations["z"], while ref_sources[r] == zval IS!)
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
                Instruction::Call(None, "thread_spawn".into(), vec![Operand::Copy(Local(2))]),
                Instruction::ZoneExit("z".into()),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        body4.entry = b4_0;
        let mut c4 = BorrowChecker::new();
        let _ = c4.check(&body4);
        assert!(c4.errors.iter().any(|e| e.contains("thread_spawn")));
    }

    #[test]
    fn wave8_borrow_remaining_three_branches() {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "out".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "z_val".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "z_ref".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let b0 = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![
                // L36 F: borrow `r` originated in b0 and is live in b1 (used below), so writing Local(0) checks is_borrow_live_at(b, b1, Some(0))
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
                // Zone with allocation + ref, followed by ZoneExit and Return of non-ref Local(2) -> L438 F
                Instruction::ZoneEnter("z1".into()),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(Local(4), Rvalue::Ref(Local(3), false)),
                Instruction::ZoneExit("z1".into()),
                // L375 F: empty zone with no allocations
                Instruction::ZoneEnter("empty_z".into()),
                Instruction::ZoneExit("empty_z".into()),
            ],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Copy(Local(4))),
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        // L438 F: SwitchInt on non-ref Local(2) while z_ref (Local(4)) is live across ZoneExit into b2
        body.blocks[b1].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(2)),
            vec![(1, b2)],
            b2,
        ));
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
        ];
        body.blocks[b0].terminator = Some(Terminator::Goto(b1));
        body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
        body.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));
        let mut bc = BorrowChecker::new();
        let _ = bc.check(&body);
    }

    #[test]
    fn wave10_zone_exit_return_non_ref_local() {
        let mut body = MirBody::new();
        for _ in 0..4 {
            body.locals.push(LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: String::new(),
            });
        }
        let b0 = body.entry;
        body.blocks[b0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::ZoneEnter("z".to_string()),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::ZoneExit("z".to_string()),
        ];
        body.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let mut bc = BorrowChecker::new();
        let _ = bc.check(&body);
    }

    #[test]
    fn test_v037_statement_level_nll_ends_borrow_after_last_use() {
        let mut mir = MirBody::new();
        let entry = mir.entry;
        let x = Local(mir.locals.len());
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        let r = Local(mir.locals.len());
        mir.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        });
        let u = Local(mir.locals.len());
        mir.locals.push(LocalData {
            name: "u".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });

        let blk = &mut mir.blocks[entry];
        // 0: x = 10
        blk.instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(10))),
        ));
        // 1: r = &x
        blk.instructions
            .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
        // 2: u = copy r  (last use of r!)
        blk.instructions
            .push(Instruction::Assign(u, Rvalue::Use(Operand::Copy(r))));
        // 3: x = 20  (write to x AFTER r's last use in the same block — valid under statement-level NLL!)
        blk.instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(20))),
        ));
        blk.terminator = Some(Terminator::Return(Some(Operand::Copy(x))));

        let mut bc = BorrowChecker::new();
        assert!(
            bc.check(&mir).is_ok(),
            "borrow should end after last use: {:?}",
            bc.errors
        );

        // Also cover instruction_uses_any / terminator_uses_any helper branches
        let mut aliases = FxHashSet::default();
        aliases.insert(r);
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Assign(
                u,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(r),
                    Operand::Constant(Constant::Int(1))
                )
            ),
            &aliases
        ));
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Assign(
                u,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Copy(r)
                )
            ),
            &aliases
        ));
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Call(None, "f".into(), vec![Operand::Copy(r)]),
            &aliases
        ));
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Assert(Operand::Copy(r), "ok".into()),
            &aliases
        ));
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Assign(x, Rvalue::Ref(r, false)),
            &aliases
        ));
        assert!(BorrowChecker::instruction_uses_any(
            &Instruction::Phi(x, vec![(entry, r)]),
            &aliases
        ));
        assert!(!BorrowChecker::instruction_uses_any(
            &Instruction::StorageLive(r),
            &aliases
        ));
        assert!(!BorrowChecker::instruction_uses_any(
            &Instruction::StorageDead(r),
            &aliases
        ));
        assert!(!BorrowChecker::instruction_uses_any(
            &Instruction::ZoneEnter("z".into()),
            &aliases
        ));
        assert!(!BorrowChecker::instruction_uses_any(
            &Instruction::ZoneExit("z".into()),
            &aliases
        ));
        assert!(BorrowChecker::terminator_uses_any(
            Some(&Terminator::Return(Some(Operand::Copy(r)))),
            &aliases
        ));
        assert!(BorrowChecker::terminator_uses_any(
            Some(&Terminator::SwitchInt(Operand::Copy(r), vec![], entry)),
            &aliases
        ));
        assert!(!BorrowChecker::terminator_uses_any(
            Some(&Terminator::Goto(entry)),
            &aliases
        ));
    }

    #[test]
    fn borrow_alias_propagates_across_phi_merge() {
        let mut mir = MirBody::new();
        let int_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ref_ty = Type::Pointer(
            Box::new(int_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let x = add_local("x", int_ty.clone());
        let r1 = add_local("r1", ref_ty.clone());
        let r2 = add_local("r2", ref_ty.clone());
        let merged = add_local("merged", ref_ty);
        let cond = add_local("cond", Type::Prim(izel_typeck::type_system::PrimType::Bool));

        let entry = mir.entry;
        let left = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[entry].instructions.push(Instruction::Assign(
            cond,
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        ));
        mir.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, left)],
            right,
        ));

        mir.blocks[left]
            .instructions
            .push(Instruction::Assign(r1, Rvalue::Ref(x, false)));
        mir.blocks[left].terminator = Some(Terminator::Goto(join));

        mir.blocks[right]
            .instructions
            .push(Instruction::Assign(r2, Rvalue::Ref(x, false)));
        mir.blocks[right].terminator = Some(Terminator::Goto(join));

        mir.blocks[join]
            .instructions
            .push(Instruction::Phi(merged, vec![(left, r1), (right, r2)]));
        // Mutating x while the Phi-merged reference is still live must fail borrow check
        mir.blocks[join].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        mir.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(merged))));

        mir.blocks
            .add_edge(entry, left, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(entry, right, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(left, join, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(right, join, izel_mir::ControlFlow::Unconditional);

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(res.is_err(), "expected borrow error across Phi merge");
    }

    #[test]
    fn phi_ref_sources_union_catches_second_branch_escape() {
        let mut mir = MirBody::new();
        mir.arg_count = 1;
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let ref_ty = Type::Pointer(
            Box::new(i64_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let param = add_local("p", i64_ty.clone());
        let y = add_local("y", i64_ty);
        let r1 = add_local("r1", ref_ty.clone());
        let r2 = add_local("r2", ref_ty.clone());
        let merged = add_local("merged", ref_ty);

        let entry = mir.entry;
        let left = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[entry].instructions.push(Instruction::Assign(
            y,
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        mir.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(param),
            vec![(0, left)],
            right,
        ));
        mir.blocks[left]
            .instructions
            .push(Instruction::Assign(r1, Rvalue::Ref(param, false)));
        mir.blocks[left].terminator = Some(Terminator::Goto(join));
        mir.blocks[right]
            .instructions
            .push(Instruction::Assign(r2, Rvalue::Ref(y, false)));
        mir.blocks[right].terminator = Some(Terminator::Goto(join));
        mir.blocks[join]
            .instructions
            .push(Instruction::Phi(merged, vec![(left, r1), (right, r2)]));
        mir.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(merged))));

        mir.blocks
            .add_edge(entry, left, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(entry, right, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(left, join, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(right, join, izel_mir::ControlFlow::Unconditional);

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("Cannot return reference to local variable: y")),
            "expected escape error for y, got: {errs:?}"
        );
    }

    #[test]
    fn phi_init_requires_all_incoming_branches_initialized() {
        let mut mir = MirBody::new();
        mir.arg_count = 1;
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let cond = add_local("c", i64_ty.clone());
        let a = add_local("a", i64_ty.clone());
        let b = add_local("b", i64_ty.clone());
        let m = add_local("m", i64_ty);

        let entry = mir.entry;
        let left = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let after = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(0, left)],
            right,
        ));
        mir.blocks[left].instructions.push(Instruction::Assign(
            a,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[left].terminator = Some(Terminator::Goto(join));
        mir.blocks[right].terminator = Some(Terminator::Goto(join));
        mir.blocks[join]
            .instructions
            .push(Instruction::Phi(m, vec![(left, a), (right, b)]));
        mir.blocks[join].terminator = Some(Terminator::Goto(after));
        mir.blocks[after].terminator = Some(Terminator::Return(Some(Operand::Copy(m))));

        mir.blocks
            .add_edge(entry, left, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(entry, right, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(left, join, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(right, join, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(join, after, izel_mir::ControlFlow::Unconditional);

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("uninitialized")),
            "expected uninitialized error on phi merge, got: {errs:?}"
        );
    }

    #[test]
    fn sequential_non_overlapping_mut_borrows_in_same_block_allowed() {
        let mut mir = MirBody::new();
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let mut_ref_ty = Type::Pointer(
            Box::new(i64_ty.clone()),
            true,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let x = add_local("x", i64_ty.clone());
        let r1 = add_local("r1", mut_ref_ty.clone());
        let r2 = add_local("r2", mut_ref_ty);
        let t = add_local("t", i64_ty);

        let entry = mir.entry;
        mir.blocks[entry].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(r1, Rvalue::Ref(x, true)));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(t, Rvalue::Use(Operand::Move(r1))));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(r2, Rvalue::Ref(x, true)));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(t, Rvalue::Use(Operand::Move(r2))));
        mir.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Constant(
            Constant::Int(0),
        ))));

        let mut bc = BorrowChecker::new();
        let res = bc.check(&mir);
        assert!(
            res.is_ok(),
            "unexpected error for sequential non-overlapping mut borrows: {res:?}"
        );
    }

    #[test]
    fn phi_assignment_to_borrowed_local_rejected() {
        let mut mir = MirBody::new();
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let ref_ty = Type::Pointer(
            Box::new(i64_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let dest = add_local("dest", i64_ty.clone());
        let r = add_local("r", ref_ty);
        let src = add_local("src", i64_ty.clone());

        let entry = mir.entry;
        mir.blocks[entry].instructions.push(Instruction::Assign(
            dest,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[entry].instructions.push(Instruction::Assign(
            src,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(dest, false)));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Phi(dest, vec![(entry, src)]));
        mir.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(r))));
        // Non-live borrow on Phi destination should not emit a conflict error
        let dead_dest = add_local("dead_dest", i64_ty.clone());
        let r_dead = add_local(
            "r_dead",
            Type::Pointer(
                Box::new(i64_ty.clone()),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        );
        let tmp = add_local("tmp", i64_ty);
        mir.blocks[entry].instructions.push(Instruction::Assign(
            dead_dest,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(r_dead, Rvalue::Ref(dead_dest, false)));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Assign(tmp, Rvalue::Use(Operand::Move(r_dead))));
        mir.blocks[entry]
            .instructions
            .push(Instruction::Phi(dead_dest, vec![(entry, src)]));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("Cannot assign to dest because it is currently borrowed")),
            "expected borrow conflict on Phi dest, got: {errs:?}"
        );
    }

    #[test]
    fn phi_uninit_use_in_same_block_rejected_and_sibling_zones_isolated() {
        let mut mir = MirBody::new();
        mir.arg_count = 1;
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(LocalData {
                name: name.into(),
                ty,
            });
            l
        };
        let cond = add_local("c", i64_ty.clone());
        let a = add_local("a", i64_ty.clone());
        let b = add_local("b", i64_ty.clone());
        let m = add_local("m", i64_ty);

        let entry = mir.entry;
        let left = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(0, left)],
            right,
        ));
        mir.blocks[left]
            .instructions
            .push(Instruction::ZoneEnter("z".to_string()));
        mir.blocks[left].instructions.push(Instruction::Assign(
            a,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[left]
            .instructions
            .push(Instruction::ZoneExit("z".to_string()));
        mir.blocks[left].terminator = Some(Terminator::Goto(join));
        mir.blocks[right].terminator = Some(Terminator::Goto(join));
        mir.blocks[join]
            .instructions
            .push(Instruction::Phi(m, vec![(left, a), (right, b)]));
        // Same-block use of `m` right after Phi must see `m` as uninitialized
        mir.blocks[join].terminator = Some(Terminator::Return(Some(Operand::Copy(m))));

        mir.blocks
            .add_edge(entry, left, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(entry, right, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(left, join, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(right, join, izel_mir::ControlFlow::Unconditional);

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("uninitialized")),
            "expected same-block uninitialized error after Phi, got: {errs:?}"
        );
    }

    #[test]
    fn backedge_ref_escape_and_partial_uninit_phi_clear_stale_init() {
        let mut mir = MirBody::new();
        mir.arg_count = 0;
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let ptr_ty = Type::Pointer(
            Box::new(i64_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            l
        };
        let local_x = add_local("x", i64_ty.clone());
        let ref_init = add_local("r0", ptr_ty.clone());
        let ref_loop = add_local("rl", ptr_ty.clone());
        let ref_back = add_local("rb", ptr_ty);
        let uninit_src = add_local("u", i64_ty.clone());
        let cond = add_local("cond", Type::Prim(izel_typeck::type_system::PrimType::Bool));
        let stale = add_local("stale", i64_ty);

        let entry = mir.entry;
        let header = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let latch = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let exit = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        mir.blocks[entry].instructions.push(Instruction::Assign(
            local_x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[entry].instructions.push(Instruction::Assign(
            ref_init,
            Rvalue::Use(Operand::Constant(Constant::Int(0))),
        ));
        mir.blocks[entry].instructions.push(Instruction::Assign(
            cond,
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        ));
        mir.blocks[entry].instructions.push(Instruction::Assign(
            stale,
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        mir.blocks[entry].terminator = Some(Terminator::Goto(header));
        mir.blocks
            .add_edge(entry, header, izel_mir::ControlFlow::Unconditional);

        mir.blocks[header].instructions.push(Instruction::Phi(
            ref_loop,
            vec![(entry, ref_init), (latch, ref_back)],
        ));
        mir.blocks[header].instructions.push(Instruction::Phi(
            stale,
            vec![(entry, local_x), (latch, uninit_src)],
        ));
        mir.blocks[header].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, latch)],
            exit,
        ));
        mir.blocks
            .add_edge(header, latch, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(header, exit, izel_mir::ControlFlow::Unconditional);

        mir.blocks[latch]
            .instructions
            .push(Instruction::Assign(ref_back, Rvalue::Ref(local_x, false)));
        mir.blocks[latch].terminator = Some(Terminator::Goto(header));
        mir.blocks
            .add_edge(latch, header, izel_mir::ControlFlow::Unconditional);

        mir.blocks[exit].instructions.push(Instruction::Assign(
            local_x,
            Rvalue::Use(Operand::Copy(stale)),
        ));
        mir.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Copy(ref_loop))));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("Cannot return reference to local variable: x")),
            "expected backedge local ref escape, got: {errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("Use of uninitialized or moved variable: stale")),
            "expected stale phi init cleared, got: {errs:?}"
        );
    }

    #[test]
    fn call_zone_allocation_storage_dead_and_nested_zone_exit() {
        let mut mir = MirBody::new();
        mir.arg_count = 0;
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ptr_ty = Type::Pointer(
            Box::new(i32_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            l
        };
        let ptr_local = add_local("zptr", ptr_ty.clone());
        let prim_local = add_local("num", i32_ty);
        let ref_local = add_local("r", ptr_ty);
        let bb0 = mir.entry;
        let bb1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks[bb0].instructions.extend([
            Instruction::ZoneEnter("outer".into()),
            Instruction::ZoneEnter("inner".into()),
            Instruction::Call(Some(ptr_local), "alloc".into(), vec![]),
            Instruction::Call(Some(prim_local), "calc".into(), vec![]),
            Instruction::Assign(ref_local, Rvalue::Ref(prim_local, false)),
            Instruction::StorageDead(ref_local),
            Instruction::ZoneExit("outer".into()),
        ]);
        mir.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
        mir.blocks
            .add_edge(bb0, bb1, izel_mir::ControlFlow::Unconditional);

        mir.blocks[bb1].instructions.extend([
            Instruction::Call(None, "thread_spawn".into(), vec![Operand::Copy(ptr_local)]),
            Instruction::ZoneExit("inner".into()),
        ]);
        mir.blocks[bb1].terminator = Some(Terminator::Return(None));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("zone 'inner'")),
            "expected cross-block zone escape for Call-allocated pointer, got: {errs:?}"
        );
    }

    #[test]
    fn shadowed_zone_preserves_outer_allocations_and_empty_phi_clears_ref_sources() {
        let mut mir = MirBody::new();
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ptr_ty = Type::Pointer(
            Box::new(i32_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            l
        };
        let p_outer = add_local("p_outer", ptr_ty.clone());
        let p_inner = add_local("p_inner", ptr_ty.clone());
        let r_outer = add_local("r_outer", ptr_ty.clone());
        let r_phi = add_local("r_phi", ptr_ty);
        let dummy = add_local("dummy", i32_ty);

        let bb0 = mir.entry;
        let bb1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks[bb0].instructions.extend([
            Instruction::ZoneEnter("z".into()),
            Instruction::Call(Some(p_outer), "alloc".into(), vec![]),
            Instruction::Assign(r_outer, Rvalue::Ref(p_outer, false)),
            Instruction::ZoneEnter("z".into()),
            Instruction::Call(Some(p_inner), "alloc".into(), vec![]),
            Instruction::Assign(r_phi, Rvalue::Ref(p_inner, false)),
            Instruction::Phi(r_phi, vec![]),
            Instruction::ZoneEnter("other".into()),
            // Non-LIFO exit of inner shadowed "z" while "other" is on top
            Instruction::ZoneExit("z".into()),
        ]);
        mir.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
        mir.blocks
            .add_edge(bb0, bb1, izel_mir::ControlFlow::Unconditional);

        // Outer "z" still tracks p_outer; exiting it while r_outer is used after exit must error,
        // while r_phi (cleared by empty Phi) passed to tide does not falsely trigger escape.
        mir.blocks[bb1].instructions.extend([
            Instruction::Call(None, "tide_spawn".into(), vec![Operand::Copy(r_phi)]),
            Instruction::ZoneExit("other".into()),
            Instruction::ZoneExit("z".into()),
            Instruction::Assign(dummy, Rvalue::Use(Operand::Copy(r_outer))),
        ]);
        mir.blocks[bb1].terminator = Some(Terminator::Return(None));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("zone 'z'")),
            "expected outer shadowed zone 'z' escape, got: {errs:?}"
        );
        assert!(
            !errs.iter().any(|e| e.contains("tide_spawn")),
            "empty Phi should clear ref_sources so r_phi does not trigger tide_spawn escape: {errs:?}"
        );
    }

    #[test]
    fn borrow_unbalanced_zone_loop_transitive_refs_and_empty_phi_borrow() {
        use izel_mir::{BinOp, Constant, UnOp};

        // 1. Unbalanced ZoneEnter in a CFG self-loop terminates cleanly via max_iters bound
        let mut loop_mir = MirBody::new();
        let bb_loop = loop_mir.entry;
        loop_mir.blocks[bb_loop]
            .instructions
            .push(Instruction::ZoneEnter("z".into()));
        loop_mir.blocks[bb_loop].terminator = Some(Terminator::Goto(bb_loop));
        loop_mir
            .blocks
            .add_edge(bb_loop, bb_loop, izel_mir::ControlFlow::Unconditional);
        let mut bc_loop = BorrowChecker::new();
        let loop_errs = bc_loop.check(&loop_mir).unwrap_err();
        assert!(
            loop_errs.iter().any(|e| e.contains("did not converge")),
            "expected non-convergence error on unbalanced zone loop, got: {loop_errs:?}"
        );

        // 2. Transitive Ref, Unary, and Binary preserve ref_sources; empty Phi checks live borrow
        let mut mir = MirBody::new();
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ptr_ty = Type::Pointer(
            Box::new(i32_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let mut add_local = |name: &str, ty: Type| {
            let l = Local(mir.locals.len());
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            l
        };
        let p_zone = add_local("p_zone", ptr_ty);
        let r1 = add_local("r1", i32_ty.clone());
        let r2 = add_local("r2", i32_ty.clone());
        let r_un = add_local("r_un", i32_ty.clone());
        let r_bin = add_local("r_bin", i32_ty.clone());
        let r_bin_const = add_local("r_bin_const", i32_ty.clone());
        let r_un_plain = add_local("r_un_plain", i32_ty.clone());
        let plain = add_local("plain", i32_ty.clone());
        let borrowed = add_local("borrowed", i32_ty.clone());
        let b_ref = add_local("b_ref", i32_ty.clone());
        let sink = add_local("sink", i32_ty);

        let bb0 = mir.entry;
        mir.blocks[bb0].instructions.extend([
            Instruction::Assign(plain, Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(borrowed, Rvalue::Use(Operand::Constant(Constant::Int(2)))),
            Instruction::Assign(b_ref, Rvalue::Ref(borrowed, false)),
            Instruction::Phi(borrowed, vec![]),
            Instruction::Assign(sink, Rvalue::Use(Operand::Copy(b_ref))),
            Instruction::ZoneEnter("z".into()),
            Instruction::Assign(p_zone, Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Assign(r1, Rvalue::Ref(p_zone, false)),
            Instruction::Assign(r2, Rvalue::Ref(r1, false)),
            Instruction::Assign(r_un, Rvalue::Use(Operand::Copy(r2))),
            Instruction::Assign(r_un_plain, Rvalue::Unary(UnOp::Neg, Operand::Copy(plain))),
            Instruction::Assign(
                r_bin,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(r_un),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                r_bin_const,
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Copy(plain),
                ),
            ),
            Instruction::Call(None, "tide_spawn".into(), vec![Operand::Copy(r_bin)]),
            Instruction::ZoneExit("z".into()),
        ]);
        mir.blocks[bb0].terminator = Some(Terminator::Return(None));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("currently borrowed")),
            "expected empty Phi live-borrow error, got: {errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("tide_spawn") && e.contains("zone 'z'")),
            "expected transitive Ref/Unary/Binary zone escape error, got: {errs:?}"
        );
    }

    #[test]
    fn test_v0500_reborrow_and_unary_binary_region_tracking() {
        let mut mir = MirBody::new();
        for i in 0..5 {
            mir.locals.push(izel_mir::LocalData {
                name: format!("v{i}"),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let bb0 = mir.entry;
        mir.blocks[bb0].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(10)))),
            Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(2)))),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    Operand::Copy(Local(3)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            // Mutate root local Local(0) while derived alias Local(4) is still live
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(20)))),
        ];
        mir.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));

        let mut bc = BorrowChecker::new();
        let errs = bc.check(&mir).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("currently borrowed")),
            "expected live-borrow error through reborrow/Unary/Binary chain, got: {errs:?}"
        );
    }

    #[test]
    fn test_v0510_reassigned_ref_local_does_not_overextend_borrow() {
        let mut mir = MirBody::new();
        for i in 0..4 {
            mir.locals.push(LocalData {
                name: format!("v{i}"),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let bb0 = mir.entry;
        mir.blocks[bb0] = BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                // Borrow Local(0) into Local(2), then copy into multi-def Local(3)
                Instruction::Assign(Local(2), Rvalue::Ref(Local(0), false)),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(2)))),
                // Reassign Local(3) via Call result so Local(3) is multi-def and no longer borrows Local(0)
                Instruction::Call(Some(Local(3)), "get_other".into(), vec![]),
                // Mutating Local(0) after Local(3) was reassigned must succeed
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(10)))),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
        };
        let _ = bb0;
        let mut bc = BorrowChecker::new();
        assert!(
            bc.check(&mir).is_ok(),
            "expected no false-positive borrow conflict after ref local reassignment"
        );
    }

    #[test]
    fn test_v0520_phi_cycle_terminates_and_multidef_soundness_preserved() {
        // 1. Phi cycle across blocks must terminate cleanly (no infinite loop)
        {
            let mut mir = MirBody::new();
            for i in 0..4 {
                mir.locals.push(LocalData {
                    name: format!("v{i}"),
                    ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                });
            }
            let bb0 = mir.entry;
            mir.blocks[bb0] = BasicBlock {
                instructions: vec![
                    Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                    Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
                ],
                terminator: None,
            };
            let bb1 = mir.blocks.add_node(BasicBlock {
                instructions: vec![
                    Instruction::Phi(Local(2), vec![(bb0, Local(1)), (bb0, Local(3))]),
                    Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(2)))),
                    Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(9)))),
                ],
                terminator: None,
            });
            // Patch phi incoming to form cycle bb1 -> bb1
            if let Instruction::Phi(_, ref mut inc) = mir.blocks[bb1].instructions[0] {
                inc[1].0 = bb1;
            }
            mir.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
            mir.blocks[bb1].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(3)),
                vec![(0, bb1)],
                bb1,
            ));
            mir.blocks
                .add_edge(bb0, bb1, izel_mir::ControlFlow::Unconditional);
            mir.blocks
                .add_edge(bb1, bb1, izel_mir::ControlFlow::Unconditional);
            let mut bc = BorrowChecker::new();
            let errs = bc.check(&mir).unwrap_err();
            assert!(
                !errs.is_empty(),
                "expected borrow conflict inside phi cycle"
            );
        }

        // 2. Multi-def ref local used BEFORE reassignment must still catch mutation of borrowed local
        {
            let mut mir = MirBody::new();
            for i in 0..5 {
                mir.locals.push(LocalData {
                    name: format!("m{i}"),
                    ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                });
            }
            let bb0 = mir.entry;
            mir.blocks[bb0] = BasicBlock {
                instructions: vec![
                    Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                    Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                    Instruction::Assign(Local(2), Rvalue::Ref(Local(0), false)),
                    Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(2)))),
                    // Mutate Local(0) while Local(3) still aliases it and is used next
                    Instruction::Assign(
                        Local(0),
                        Rvalue::Use(Operand::Constant(Constant::Int(10))),
                    ),
                    Instruction::Call(None, "use_ref".into(), vec![Operand::Copy(Local(3))]),
                    // Reassign Local(3) afterwards (makes Local(3) multi-def)
                    Instruction::Assign(Local(3), Rvalue::Ref(Local(1), false)),
                    // Exercise non-alias binary kill + alias binary propagation + StorageDead
                    Instruction::Assign(
                        Local(4),
                        Rvalue::Binary(
                            BinOp::Add,
                            Operand::Copy(Local(2)),
                            Operand::Constant(Constant::Int(1)),
                        ),
                    ),
                    Instruction::Assign(
                        Local(4),
                        Rvalue::Binary(
                            BinOp::Add,
                            Operand::Copy(Local(1)),
                            Operand::Constant(Constant::Int(1)),
                        ),
                    ),
                    Instruction::StorageDead(Local(2)),
                    Instruction::StorageLive(Local(4)),
                ],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
            };
            let mut bc = BorrowChecker::new();
            let errs = bc.check(&mir).unwrap_err();
            assert!(
                !errs.is_empty(),
                "expected borrow conflict before multi-def kill"
            );
        }
    }

    #[test]
    fn test_v0530_origin_phi_alias_propagation_and_kill() {
        let mir = MirBody::new();
        let bb0 = mir.entry;
        let mut aliases = FxHashSet::default();
        aliases.insert(Local(1));
        BorrowChecker::update_origin_aliases(
            &Instruction::Phi(Local(2), vec![(bb0, Local(1))]),
            &mut aliases,
        );
        assert!(aliases.contains(&Local(2)));
        BorrowChecker::update_origin_aliases(
            &Instruction::Phi(Local(2), vec![(bb0, Local(9))]),
            &mut aliases,
        );
        assert!(!aliases.contains(&Local(2)));
    }

    #[test]
    fn test_v0540_call_alias_and_cmp_non_alias() {
        let mut live = FxHashSet::default();
        live.insert(Local(1));
        BorrowChecker::update_origin_aliases(
            &Instruction::Call(
                Some(Local(2)),
                "id".to_string(),
                vec![Operand::Copy(Local(1))],
            ),
            &mut live,
        );
        assert!(live.contains(&Local(2)));
        BorrowChecker::update_origin_aliases(
            &Instruction::Call(
                Some(Local(2)),
                "other".to_string(),
                vec![Operand::Copy(Local(9))],
            ),
            &mut live,
        );
        assert!(!live.contains(&Local(2)));
        BorrowChecker::update_origin_aliases(
            &Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    izel_mir::BinOp::Eq,
                    Operand::Copy(Local(1)),
                    Operand::Copy(Local(9)),
                ),
            ),
            &mut live,
        );
        assert!(!live.contains(&Local(3)));
        let mut body = MirBody::new();
        for i in 0..5 {
            body.locals.push(izel_mir::LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
                name: format!("l{}", i),
            });
        }
        let bb0 = body.entry;
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
        ));
        body.blocks[bb0]
            .instructions
            .push(Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)));
        body.blocks[bb0].instructions.push(Instruction::Call(
            Some(Local(2)),
            "id".to_string(),
            vec![
                Operand::Copy(Local(1)),
                Operand::Constant(izel_mir::Constant::Int(0)),
            ],
        ));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                izel_mir::BinOp::Eq,
                Operand::Copy(Local(1)),
                Operand::Copy(Local(0)),
            ),
        ));
        body.blocks[bb0].terminator = Some(izel_mir::Terminator::Return(None));
        let mut bc = BorrowChecker::new();
        assert!(bc.check(&body).is_ok());
    }

    #[test]
    fn test_v0560_unary_ops_do_not_propagate_alias_or_ref_taint() {
        let mut body = MirBody::new();
        for i in 0..6 {
            body.locals.push(izel_mir::LocalData {
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
                name: format!("l{}", i),
            });
        }
        let bb0 = body.entry;
        body.blocks[bb0]
            .instructions
            .push(Instruction::ZoneEnter("z".to_string()));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
        ));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Copy(Local(0))),
        ));
        body.blocks[bb0]
            .instructions
            .push(Instruction::Assign(Local(2), Rvalue::Ref(Local(0), false)));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(3),
            Rvalue::Unary(izel_mir::UnOp::Not, Operand::Copy(Local(2))),
        ));
        body.blocks[bb0]
            .instructions
            .push(Instruction::ZoneExit("z".to_string()));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(4),
            Rvalue::Use(Operand::Copy(Local(1))),
        ));
        body.blocks[bb0].instructions.push(Instruction::Assign(
            Local(5),
            Rvalue::Use(Operand::Copy(Local(3))),
        ));
        body.blocks[bb0].terminator =
            Some(izel_mir::Terminator::Return(Some(Operand::Copy(Local(4)))));
        let mut bc = BorrowChecker::new();
        assert!(bc.check(&body).is_ok());
    }

    #[test]
    fn test_v0610_borrow_zone_allocator_call_ref_terminator_and_zone_enter() {
        use izel_typeck::type_system::{Lifetime, PrimType};

        let checker = BorrowChecker::new();
        assert!(!checker.is_type_copyable(&Type::Prim(PrimType::ZoneAllocator)));
        assert!(checker.is_type_copyable(&Type::Prim(izel_typeck::type_system::PrimType::I64)));

        let mut mir = MirBody::new();
        let l0 = Local(0);
        let l1 = Local(1);
        let l2 = Local(2);
        let l3 = Local(3);
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        mir.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I64)),
                false,
                Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "out".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I64)),
                false,
                Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        mir.locals.push(LocalData {
            name: "za".into(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        let b0 = mir.entry;
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneEnter("z".into()));
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneEnter("za".into()));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            l0,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::Assign(l1, Rvalue::Ref(l0, false)));
        mir.blocks[b0].instructions.push(Instruction::Call(
            Some(l2),
            "identity_ref".into(),
            vec![
                Operand::Copy(l1),
                Operand::Copy(l0),
                Operand::Constant(Constant::Int(0)),
            ],
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::Assign(l0, Rvalue::Use(Operand::Copy(l3))));
        mir.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(l2))));
        let mut bc = BorrowChecker::new();
        let _ = bc.check(&mir);
        assert!(bc
            .errors
            .iter()
            .any(|e| e.contains("Cannot return reference to local variable: x")));
        assert!(bc
            .errors
            .iter()
            .any(|e| e.contains("uninitialized") && e.contains("z")));
    }

    #[test]
    fn test_v0620_borrow_return_zone_escape_compound_ref_and_zone_exit_deinit() {
        use izel_mir::{
            Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
        };
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        // Case 1: Direct return of zone-allocated Slice inside active zone + Optional<*i64> call ref propagation
        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "z".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir.locals.push(LocalData {
            name: "x".to_string(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        mir.locals.push(LocalData {
            name: "rx".to_string(),
            ty: Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I64)),
                false,
                Lifetime::Static,
            ),
        });
        mir.locals.push(LocalData {
            name: "opt_ref".to_string(),
            ty: Type::Optional(Box::new(Type::Pointer(
                Box::new(Type::Prim(izel_typeck::type_system::PrimType::I64)),
                false,
                Lifetime::Static,
            ))),
        });
        mir.locals.push(LocalData {
            name: "z_slice".to_string(),
            ty: Type::Slice(Box::new(Type::Prim(
                izel_typeck::type_system::PrimType::I64,
            ))),
        });
        mir.blocks[mir.entry].instructions = vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::Call(
                Some(Local(3)),
                "wrap_opt".to_string(),
                vec![Operand::Copy(Local(2))],
            ),
            Instruction::Call(Some(Local(4)), "alloc_slice".to_string(), vec![]),
        ];
        mir.blocks[mir.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        let mut bc = BorrowChecker::new();
        let _ = bc.check(&mir);
        assert!(bc
            .errors
            .iter()
            .any(|e| e.contains("Cannot return zone-allocated data") && e.contains("zone 'z'")));

        // Case 1b: Return a non-zone-allocated local whose ref_sources points to a zone allocation
        let mut mir1b = mir.clone();
        mir1b.locals.push(LocalData {
            name: "alias_non_ref_ty".to_string(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        mir1b.blocks[mir1b.entry]
            .instructions
            .push(Instruction::Assign(Local(5), Rvalue::Ref(Local(4), false)));
        mir1b.blocks[mir1b.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(5)))));
        let mut bc1b = BorrowChecker::new();
        let _ = bc1b.check(&mir1b);
        assert!(bc1b
            .errors
            .iter()
            .any(|e| e.contains("Cannot return zone-allocated data") && e.contains("zone 'z'")));

        // Case 1c: Return a plain local with no zone origin while inside an active zone
        let mut mir1c = mir.clone();
        mir1c.blocks[mir1c.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let mut bc1c = BorrowChecker::new();
        let _ = bc1c.check(&mir1c);
        assert!(!bc1c
            .errors
            .iter()
            .any(|e| e.contains("Cannot return zone-allocated data")));

        // Case 2: ZoneExit de-initializes ZoneAllocator local
        let mut mir2 = MirBody::new();
        mir2.locals.push(LocalData {
            name: "z".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir2.locals.push(LocalData {
            name: "tmp".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir2.blocks[mir2.entry].instructions = vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::ZoneExit("z".to_string()),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Move(Local(0)))),
        ];
        mir2.blocks[mir2.entry].terminator = Some(Terminator::Return(None));
        let mut bc2 = BorrowChecker::new();
        let _ = bc2.check(&mir2);
        assert!(bc2
            .errors
            .iter()
            .any(|e| e.contains("uninitialized") && e.contains("z")));
    }

    #[test]
    fn test_v0630_shadowed_zone_allocator_and_witness_may_hold_ref() {
        use izel_typeck::type_system::{BuiltinWitness, PrimType};

        assert!(BorrowChecker::may_hold_ref(&Type::Witness(Box::new(
            Type::Prim(izel_typeck::type_system::PrimType::I64)
        ))));
        assert!(BorrowChecker::may_hold_ref(&Type::BuiltinWitness(
            BuiltinWitness::NonZero,
            Box::new(Type::Prim(izel_typeck::type_system::PrimType::I64)),
        )));
        assert!(BorrowChecker::may_hold_ref(&Type::Assoc(
            Box::new(Type::Param("T".to_string())),
            "Item".to_string(),
        )));

        // Nested shadowed zones with the same name: exiting inner zone must NOT de-initialize outer zone.
        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "z".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir.locals.push(LocalData {
            name: "z".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir.locals.push(LocalData {
            name: "tmp".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir.blocks[mir.entry].instructions = vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::ZoneEnter("z".to_string()),
            Instruction::ZoneExit("z".to_string()),
            // Outer z (Local(0)) is still live; reading it must succeed.
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Move(Local(0)))),
            Instruction::ZoneExit("z".to_string()),
        ];
        mir.blocks[mir.entry].terminator = Some(Terminator::Return(None));
        let mut bc = BorrowChecker::new();
        assert!(bc.check(&mir).is_ok(), "unexpected errors: {:?}", bc.errors);
    }

    #[test]
    fn test_v0650_asymmetric_diamond_zone_exit_does_not_panic() {
        use izel_typeck::type_system::PrimType;

        let mut mir = MirBody::new();
        mir.locals.push(LocalData {
            name: "z".to_string(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        mir.locals.push(LocalData {
            name: "c".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        let cond = Local(1);
        let entry = mir.entry;
        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = mir.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::ZoneEnter("z".to_string())],
            terminator: None,
        });
        let merge = mir.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::ZoneExit("z".to_string())],
            terminator: Some(Terminator::Return(None)),
        });

        mir.blocks[entry].instructions.push(Instruction::Assign(
            cond,
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        ));
        mir.blocks[entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, b1)],
            b2,
        ));
        mir.blocks[b1].terminator = Some(Terminator::Goto(merge));
        mir.blocks[b2].terminator = Some(Terminator::Goto(merge));
        mir.blocks.add_edge(entry, b1, ControlFlow::Unconditional);
        mir.blocks.add_edge(entry, b2, ControlFlow::Unconditional);
        mir.blocks.add_edge(b1, merge, ControlFlow::Unconditional);
        mir.blocks.add_edge(b2, merge, ControlFlow::Unconditional);

        let mut bc = BorrowChecker::new();
        let _ = bc.check(&mir);
    }

    #[test]
    fn test_v0640_may_hold_ref_and_cross_block_sibling_zones() {
        use izel_typeck::type_system::PrimType;
        assert!(BorrowChecker::may_hold_ref(&Type::Function {
            params: vec![],
            ret: Box::new(Type::Prim(PrimType::Void)),
            effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
        }));
        assert!(BorrowChecker::may_hold_ref(&Type::Param("T".to_string())));
        assert!(BorrowChecker::may_hold_ref(&Type::Var(0)));
        assert!(BorrowChecker::may_hold_ref(&Type::Error));

        // Cross-block nested zone + sibling shadowed zone in separate blocks
        let mut mir = MirBody::new();
        mir.locals = vec![
            izel_mir::LocalData {
                name: "z".to_string(),
                ty: Type::Prim(PrimType::ZoneAllocator),
            },
            izel_mir::LocalData {
                name: "z".to_string(),
                ty: Type::Prim(PrimType::ZoneAllocator),
            },
            izel_mir::LocalData {
                name: "z".to_string(),
                ty: Type::Prim(PrimType::ZoneAllocator),
            },
            izel_mir::LocalData {
                name: "use1".to_string(),
                ty: Type::Prim(PrimType::ZoneAllocator),
            },
            izel_mir::LocalData {
                name: "use2".to_string(),
                ty: Type::Prim(PrimType::ZoneAllocator),
            },
        ];
        let b1 = mir.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = mir.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks
            .add_edge(mir.entry, b1, izel_mir::ControlFlow::Unconditional);
        mir.blocks
            .add_edge(b1, b2, izel_mir::ControlFlow::Unconditional);
        // Entry enters outer z (ord 1 -> Local(0)) and jumps to b1
        mir.blocks[mir.entry].instructions = vec![Instruction::ZoneEnter("z".to_string())];
        mir.blocks[mir.entry].terminator = Some(Terminator::Goto(b1));
        // b1 enters inner z (ord 2 -> Local(1)), exits inner z (Local(1)), uses outer z (Local(0)), exits outer z, jumps to b2
        mir.blocks[b1].instructions = vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::ZoneExit("z".to_string()),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Move(Local(0)))),
            Instruction::ZoneExit("z".to_string()),
        ];
        mir.blocks[b1].terminator = Some(Terminator::Goto(b2));
        // b2 enters sibling z (ord 3 -> Local(2)), uses Local(2), exits sibling z
        mir.blocks[b2].instructions = vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::Assign(Local(4), Rvalue::Use(Operand::Move(Local(2)))),
            Instruction::ZoneExit("z".to_string()),
        ];
        mir.blocks[b2].terminator = Some(Terminator::Return(None));

        let mut bc = BorrowChecker::new();
        assert!(bc.check(&mir).is_ok(), "unexpected errors: {:?}", bc.errors);
    }

    #[test]
    fn test_v0960_instruction_uses_any_array() {
        let mut aliases = FxHashSet::default();
        aliases.insert(Local(1));
        let inst_hit = Instruction::Assign(
            Local(2),
            Rvalue::Array(vec![
                Operand::Constant(Constant::Int(1)),
                Operand::Copy(Local(1)),
            ]),
        );
        let inst_miss = Instruction::Assign(
            Local(2),
            Rvalue::Array(vec![Operand::Constant(Constant::Int(1))]),
        );
        assert!(BorrowChecker::instruction_uses_any(&inst_hit, &aliases));
        assert!(!BorrowChecker::instruction_uses_any(&inst_miss, &aliases));
    }

    #[test]
    fn test_v01080_alias_and_ref_source_tracking_for_array_cast_unary() {
        let mut aliases = FxHashSet::default();
        aliases.insert(Local(1));

        // Unary & Cast propagate alias when source is aliased, remove when not
        BorrowChecker::update_origin_aliases(
            &Instruction::Assign(
                Local(2),
                Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Copy(Local(1))),
            ),
            &mut aliases,
        );
        assert!(aliases.contains(&Local(2)));
        BorrowChecker::update_origin_aliases(
            &Instruction::Assign(
                Local(2),
                Rvalue::Cast(
                    Operand::Copy(Local(9)),
                    Type::Prim(izel_typeck::type_system::PrimType::I64),
                ),
            ),
            &mut aliases,
        );
        assert!(!aliases.contains(&Local(2)));

        // Array propagates alias when any element is aliased, removes when none
        BorrowChecker::update_origin_aliases(
            &Instruction::Assign(
                Local(3),
                Rvalue::Array(vec![
                    Operand::Constant(Constant::Int(0)),
                    Operand::Move(Local(1)),
                ]),
            ),
            &mut aliases,
        );
        assert!(aliases.contains(&Local(3)));
        BorrowChecker::update_origin_aliases(
            &Instruction::Assign(
                Local(3),
                Rvalue::Array(vec![Operand::Constant(Constant::Int(0))]),
            ),
            &mut aliases,
        );
        assert!(!aliases.contains(&Local(3)));

        // update_ref_sources for Unary, Cast, Array (hit and miss)
        let mut ref_sources: FxHashMap<Local, FxHashSet<Local>> = FxHashMap::default();
        let mut s = FxHashSet::default();
        s.insert(Local(0));
        ref_sources.insert(Local(1), s);

        BorrowChecker::update_ref_sources(
            &mut ref_sources,
            Local(4),
            &Rvalue::Cast(
                Operand::Copy(Local(1)),
                Type::Prim(izel_typeck::type_system::PrimType::I64),
            ),
        );
        assert!(ref_sources.get(&Local(4)).unwrap().contains(&Local(0)));
        BorrowChecker::update_ref_sources(
            &mut ref_sources,
            Local(4),
            &Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Copy(Local(9))),
        );
        assert!(!ref_sources.contains_key(&Local(4)));

        BorrowChecker::update_ref_sources(
            &mut ref_sources,
            Local(5),
            &Rvalue::Array(vec![
                Operand::Constant(Constant::Int(1)),
                Operand::Copy(Local(9)),
                Operand::Move(Local(1)),
            ]),
        );
        assert!(ref_sources.get(&Local(5)).unwrap().contains(&Local(0)));
        BorrowChecker::update_ref_sources(
            &mut ref_sources,
            Local(5),
            &Rvalue::Array(vec![Operand::Constant(Constant::Int(1))]),
        );
        assert!(!ref_sources.contains_key(&Local(5)));

        // End-to-end MIR borrow check: storing &x in array or casting &x keeps borrow live
        let mut mir = MirBody::new();
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let x = Local(0);
        mir.locals.push(LocalData {
            name: "x".into(),
            ty: i64_ty.clone(),
        });
        let r = Local(1);
        mir.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Pointer(
                Box::new(i64_ty.clone()),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        });
        let arr = Local(2);
        mir.locals.push(LocalData {
            name: "arr".into(),
            ty: i64_ty.clone(),
        });
        let cast_p = Local(3);
        mir.locals.push(LocalData {
            name: "cast_p".into(),
            ty: i64_ty.clone(),
        });
        let sink = Local(4);
        mir.locals.push(LocalData {
            name: "sink".into(),
            ty: i64_ty,
        });
        let b0 = mir.entry;
        mir.blocks[b0].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            arr,
            Rvalue::Array(vec![Operand::Constant(Constant::Int(0)), Operand::Copy(r)]),
        ));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            cast_p,
            Rvalue::Cast(
                Operand::Copy(arr),
                Type::Prim(izel_typeck::type_system::PrimType::I64),
            ),
        ));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            sink,
            Rvalue::Use(Operand::Copy(cast_p)),
        ));
        mir.blocks[b0].terminator = Some(Terminator::Return(None));

        let mut bc = BorrowChecker::new();
        assert!(
            bc.check(&mir).is_err(),
            "writing x while aliased via Array+Cast must fail"
        );
    }

    #[test]
    fn test_v01090_unborrowed_zone_local_escape_and_loop_live_in_origin() {
        let i32_ty = Type::Prim(izel_typeck::type_system::PrimType::I32);
        let ptr_ty = Type::Pointer(
            Box::new(i32_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );

        // 1a) Unborrowed zone-allocated local holding a ref escaping past ZoneExit in same block
        let mut mir = MirBody::new();
        let b0 = mir.entry;
        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let z_loc = Local(0);
        mir.locals.push(LocalData {
            name: "z_ptr".into(),
            ty: ptr_ty.clone(),
        });
        let out_loc = Local(1);
        mir.locals.push(LocalData {
            name: "out".into(),
            ty: ptr_ty.clone(),
        });
        let alloc_loc = Local(2);
        mir.locals.push(LocalData {
            name: "z_alloc".into(),
            ty: ptr_ty.clone(),
        });
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneEnter("arena".into()));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            z_loc,
            Rvalue::Use(Operand::Copy(alloc_loc)),
        ));
        mir.blocks[b0]
            .instructions
            .push(Instruction::ZoneExit("arena".into()));
        mir.blocks[b0].instructions.push(Instruction::Assign(
            out_loc,
            Rvalue::Use(Operand::Copy(z_loc)),
        ));
        mir.blocks[b0].terminator = Some(Terminator::Goto(b1));
        mir.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(out_loc))));
        mir.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
        let mut bc = BorrowChecker::new();
        assert!(
            bc.check(&mir).is_err(),
            "unborrowed ref-holding zone local escaping in same block must fail"
        );

        // 1b) Successor block escape (not used in exit block after ZoneExit, only in b1)
        let mut mir2 = MirBody::new();
        let s0 = mir2.entry;
        let s1 = mir2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let zp = Local(0);
        mir2.locals.push(LocalData {
            name: "zp".into(),
            ty: ptr_ty.clone(),
        });
        let za = Local(1);
        mir2.locals.push(LocalData {
            name: "za".into(),
            ty: ptr_ty.clone(),
        });
        mir2.blocks[s0]
            .instructions
            .push(Instruction::ZoneEnter("arena2".into()));
        mir2.blocks[s0]
            .instructions
            .push(Instruction::Assign(zp, Rvalue::Use(Operand::Copy(za))));
        mir2.blocks[s0]
            .instructions
            .push(Instruction::ZoneExit("arena2".into()));
        mir2.blocks[s0].terminator = Some(Terminator::Goto(s1));
        mir2.blocks[s1].terminator = Some(Terminator::Return(Some(Operand::Copy(zp))));
        mir2.blocks.add_edge(s0, s1, ControlFlow::Unconditional);
        let mut bc2 = BorrowChecker::new();
        assert!(
            bc2.check(&mir2).is_err(),
            "unborrowed ref-holding zone local escaping to successor must fail"
        );

        // 2) Loop-carried borrow live_in_origin: borrow created at inst 2, flows around back-edge to inst 0
        let mut mir3 = MirBody::new();
        let l0 = mir3.entry;
        let l_loop = mir3.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let l_exit = mir3.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let x = Local(0);
        mir3.locals.push(LocalData {
            name: "x".into(),
            ty: i32_ty.clone(),
        });
        let r = Local(1);
        mir3.locals.push(LocalData {
            name: "r".into(),
            ty: ptr_ty,
        });
        let sink = Local(2);
        mir3.locals.push(LocalData {
            name: "sink".into(),
            ty: i32_ty,
        });
        mir3.blocks[l0].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir3.blocks[l0]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
        mir3.blocks[l0].terminator = Some(Terminator::Goto(l_loop));
        mir3.blocks[l_loop].instructions.push(Instruction::Assign(
            x,
            Rvalue::Use(Operand::Constant(Constant::Int(2))),
        ));
        mir3.blocks[l_loop]
            .instructions
            .push(Instruction::Assign(sink, Rvalue::Use(Operand::Copy(r))));
        mir3.blocks[l_loop]
            .instructions
            .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
        mir3.blocks[l_loop].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(x),
            vec![(0, l_exit)],
            l_loop,
        ));
        mir3.blocks[l_exit].terminator = Some(Terminator::Return(Some(Operand::Copy(sink))));
        mir3.blocks.add_edge(l0, l_loop, ControlFlow::Unconditional);
        mir3.blocks
            .add_edge(l_loop, l_loop, ControlFlow::Conditional(true));
        mir3.blocks
            .add_edge(l_loop, l_exit, ControlFlow::Conditional(true));
        let mut bc3 = BorrowChecker::new();
        assert!(
            bc3.check(&mir3).is_err(),
            "mutating x before loop-carried borrow origin_inst must fail"
        );

        // Non-ref-holding zone-allocated local exiting zone (may_hold_ref == false branch)
        let mut mir4 = MirBody::new();
        let b4 = mir4.entry;
        let zprim = Local(0);
        mir4.locals.push(LocalData {
            name: "zp".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
        });
        mir4.blocks[b4]
            .instructions
            .push(Instruction::ZoneEnter("z1".to_string()));
        mir4.blocks[b4].instructions.push(Instruction::Assign(
            zprim,
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        mir4.blocks[b4].instructions.push(Instruction::Assign(
            Local(99),
            Rvalue::Use(Operand::Constant(Constant::Int(8))),
        ));
        mir4.blocks[b4]
            .instructions
            .push(Instruction::ZoneExit("z1".to_string()));
        mir4.blocks[b4].terminator = Some(Terminator::Return(None));
        let mut bc4 = BorrowChecker::new();
        assert!(bc4.check(&mir4).is_ok());
    }
    #[test]
    fn test_v0111_zone_escape_via_phi_and_derived_alias() {
        let mut mir = MirBody::new();
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let z_loc = Local(0);
        let p_loc = Local(1);
        mir.locals.push(LocalData {
            name: "z".into(),
            ty: ptr_ty.clone(),
        });
        mir.locals.push(LocalData {
            name: "p".into(),
            ty: ptr_ty.clone(),
        });
        let b1 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks
            .add_edge(mir.entry, b1, ControlFlow::Unconditional);
        mir.blocks.add_edge(b1, b2, ControlFlow::Unconditional);

        mir.blocks[mir.entry]
            .instructions
            .push(Instruction::ZoneEnter("z_phi".to_string()));
        mir.blocks[mir.entry].instructions.push(Instruction::Assign(
            z_loc,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        mir.blocks[mir.entry].terminator = Some(Terminator::Goto(b1));

        let other_loc = Local(2);
        mir.locals.push(LocalData {
            name: "other".into(),
            ty: ptr_ty.clone(),
        });
        let b_unreach = mir.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mir.blocks[b1].instructions.push(Instruction::Phi(
            p_loc,
            vec![
                (mir.entry, z_loc),
                (mir.entry, other_loc),
                (b_unreach, other_loc),
            ],
        ));
        mir.blocks[b1]
            .instructions
            .push(Instruction::ZoneExit("z_phi".to_string()));
        mir.blocks[b1].terminator = Some(Terminator::Goto(b2));
        mir.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(p_loc))));

        let mut bc = BorrowChecker::new();
        let err = bc.check(&mir).unwrap_err();
        assert!(err.iter().any(|e| e.contains("escapes zone 'z_phi'")));

        // Derived alias via Use(Copy(local)) with no active Rvalue::Ref borrow
        let mut mir2 = MirBody::new();
        let a = Local(0);
        let alias = Local(1);
        mir2.locals.push(LocalData {
            name: "a".into(),
            ty: ptr_ty.clone(),
        });
        mir2.locals.push(LocalData {
            name: "alias".into(),
            ty: ptr_ty,
        });
        mir2.blocks[mir2.entry]
            .instructions
            .push(Instruction::ZoneEnter("z_alias".to_string()));
        mir2.blocks[mir2.entry]
            .instructions
            .push(Instruction::Assign(
                a,
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            ));
        mir2.blocks[mir2.entry]
            .instructions
            .push(Instruction::Assign(alias, Rvalue::Use(Operand::Copy(a))));
        mir2.blocks[mir2.entry]
            .instructions
            .push(Instruction::ZoneExit("z_alias".to_string()));
        mir2.blocks[mir2.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(alias))));
        let mut bc2 = BorrowChecker::new();
        let err2 = bc2.check(&mir2).unwrap_err();
        assert!(err2.iter().any(|e| e.contains("escapes zone 'z_alias'")));
    }
}
