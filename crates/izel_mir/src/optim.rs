use crate::*;
use izel_typeck::type_system::PrimType;
use std::collections::{HashMap, HashSet};

pub struct ConstFold;

impl ConstFold {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut changed = false;
        for block in body.blocks.node_weights_mut() {
            for instr in &mut block.instructions {
                if let Instruction::Assign(dst, rv) = instr {
                    let dst_prim = match body.locals.get(dst.0).map(|l| &l.ty) {
                        Some(Type::Prim(p)) => Some(*p),
                        _ => None,
                    };
                    let wrap_int = |v: i128| -> i128 {
                        match dst_prim {
                            Some(PrimType::I8) => (v as i8) as i128,
                            Some(PrimType::I16) => (v as i16) as i128,
                            Some(PrimType::I32) => (v as i32) as i128,
                            Some(PrimType::I64) => (v as i64) as i128,
                            Some(PrimType::U8) => (v as u8) as i128,
                            Some(PrimType::U16) => (v as u16) as i128,
                            Some(PrimType::U32) => (v as u32) as i128,
                            Some(PrimType::U64) => (v as u64) as i128,
                            _ => v,
                        }
                    };
                    match rv {
                        Rvalue::Binary(
                            op,
                            Operand::Constant(Constant::Int(a)),
                            Operand::Constant(Constant::Int(b)),
                        ) => {
                            let folded = match op {
                                BinOp::Add => Some(Constant::Int(wrap_int(a.wrapping_add(*b)))),
                                BinOp::Sub => Some(Constant::Int(wrap_int(a.wrapping_sub(*b)))),
                                BinOp::Mul => Some(Constant::Int(wrap_int(a.wrapping_mul(*b)))),
                                BinOp::Div => {
                                    let res = match dst_prim {
                                        Some(PrimType::I8) => {
                                            (*a as i8).checked_div(*b as i8).map(|v| v as i128)
                                        }
                                        Some(PrimType::I16) => {
                                            (*a as i16).checked_div(*b as i16).map(|v| v as i128)
                                        }
                                        Some(PrimType::I32) => {
                                            (*a as i32).checked_div(*b as i32).map(|v| v as i128)
                                        }
                                        Some(PrimType::I64) => {
                                            (*a as i64).checked_div(*b as i64).map(|v| v as i128)
                                        }
                                        Some(PrimType::I128) => a.checked_div(*b),
                                        Some(PrimType::U8) => {
                                            (*a as u8).checked_div(*b as u8).map(|v| v as i128)
                                        }
                                        Some(PrimType::U16) => {
                                            (*a as u16).checked_div(*b as u16).map(|v| v as i128)
                                        }
                                        Some(PrimType::U32) => {
                                            (*a as u32).checked_div(*b as u32).map(|v| v as i128)
                                        }
                                        Some(PrimType::U64) => {
                                            (*a as u64).checked_div(*b as u64).map(|v| v as i128)
                                        }
                                        Some(PrimType::U128) => {
                                            (*a as u128).checked_div(*b as u128).map(|v| v as i128)
                                        }
                                        _ => (*a >= 0 && *b >= 0)
                                            .then(|| a.checked_div(*b))
                                            .flatten(),
                                    };
                                    res.map(Constant::Int)
                                }
                                BinOp::Rem => {
                                    let res = match dst_prim {
                                        Some(PrimType::I8) => {
                                            (*a as i8).checked_rem(*b as i8).map(|v| v as i128)
                                        }
                                        Some(PrimType::I16) => {
                                            (*a as i16).checked_rem(*b as i16).map(|v| v as i128)
                                        }
                                        Some(PrimType::I32) => {
                                            (*a as i32).checked_rem(*b as i32).map(|v| v as i128)
                                        }
                                        Some(PrimType::I64) => {
                                            (*a as i64).checked_rem(*b as i64).map(|v| v as i128)
                                        }
                                        Some(PrimType::I128) => a.checked_rem(*b),
                                        Some(PrimType::U8) => {
                                            (*a as u8).checked_rem(*b as u8).map(|v| v as i128)
                                        }
                                        Some(PrimType::U16) => {
                                            (*a as u16).checked_rem(*b as u16).map(|v| v as i128)
                                        }
                                        Some(PrimType::U32) => {
                                            (*a as u32).checked_rem(*b as u32).map(|v| v as i128)
                                        }
                                        Some(PrimType::U64) => {
                                            (*a as u64).checked_rem(*b as u64).map(|v| v as i128)
                                        }
                                        Some(PrimType::U128) => {
                                            (*a as u128).checked_rem(*b as u128).map(|v| v as i128)
                                        }
                                        _ => (*a >= 0 && *b >= 0)
                                            .then(|| a.checked_rem(*b))
                                            .flatten(),
                                    };
                                    res.map(Constant::Int)
                                }
                                BinOp::BitAnd => Some(Constant::Int(wrap_int(*a & *b))),
                                BinOp::BitOr => Some(Constant::Int(wrap_int(*a | *b))),
                                BinOp::BitXor => Some(Constant::Int(wrap_int(*a ^ *b))),
                                BinOp::Shl => {
                                    let max_bits: i128 = match dst_prim {
                                        Some(PrimType::I8 | PrimType::U8) => 8,
                                        Some(PrimType::I16 | PrimType::U16) => 16,
                                        Some(PrimType::I32 | PrimType::U32) => 32,
                                        Some(PrimType::I64 | PrimType::U64) => 64,
                                        _ => 128,
                                    };
                                    if *b < 0 || *b >= max_bits {
                                        None
                                    } else {
                                        let val = match dst_prim {
                                            Some(PrimType::I8) => {
                                                ((*a as i8).wrapping_shl((*b as u32) & 7)) as i128
                                            }
                                            Some(PrimType::I16) => {
                                                ((*a as i16).wrapping_shl((*b as u32) & 15)) as i128
                                            }
                                            Some(PrimType::I32) => {
                                                ((*a as i32).wrapping_shl((*b as u32) & 31)) as i128
                                            }
                                            Some(PrimType::I64) => {
                                                ((*a as i64).wrapping_shl((*b as u32) & 63)) as i128
                                            }
                                            Some(PrimType::U8) => {
                                                ((*a as u8).wrapping_shl((*b as u32) & 7)) as i128
                                            }
                                            Some(PrimType::U16) => {
                                                ((*a as u16).wrapping_shl((*b as u32) & 15)) as i128
                                            }
                                            Some(PrimType::U32) => {
                                                ((*a as u32).wrapping_shl((*b as u32) & 31)) as i128
                                            }
                                            Some(PrimType::U64) => {
                                                ((*a as u64).wrapping_shl((*b as u32) & 63)) as i128
                                            }
                                            Some(PrimType::U128) => {
                                                ((*a as u128).wrapping_shl((*b as u32) & 127))
                                                    as i128
                                            }
                                            _ => a.wrapping_shl((*b as u32) & 127),
                                        };
                                        Some(Constant::Int(val))
                                    }
                                }
                                BinOp::Shr => {
                                    let max_bits: i128 = match dst_prim {
                                        Some(PrimType::I8 | PrimType::U8) => 8,
                                        Some(PrimType::I16 | PrimType::U16) => 16,
                                        Some(PrimType::I32 | PrimType::U32) => 32,
                                        Some(PrimType::I64 | PrimType::U64) => 64,
                                        _ => 128,
                                    };
                                    if *b < 0 || *b >= max_bits {
                                        None
                                    } else {
                                        let val = match dst_prim {
                                            Some(PrimType::I8) => Some(
                                                ((*a as i8).wrapping_shr((*b as u32) & 7)) as i128,
                                            ),
                                            Some(PrimType::I16) => Some(
                                                ((*a as i16).wrapping_shr((*b as u32) & 15))
                                                    as i128,
                                            ),
                                            Some(PrimType::I32) => Some(
                                                ((*a as i32).wrapping_shr((*b as u32) & 31))
                                                    as i128,
                                            ),
                                            Some(PrimType::I64) => Some(
                                                ((*a as i64).wrapping_shr((*b as u32) & 63))
                                                    as i128,
                                            ),
                                            Some(PrimType::I128) => {
                                                Some(a.wrapping_shr((*b as u32) & 127))
                                            }
                                            Some(PrimType::U8) => Some(
                                                ((*a as u8).wrapping_shr((*b as u32) & 7)) as i128,
                                            ),
                                            Some(PrimType::U16) => Some(
                                                ((*a as u16).wrapping_shr((*b as u32) & 15))
                                                    as i128,
                                            ),
                                            Some(PrimType::U32) => Some(
                                                ((*a as u32).wrapping_shr((*b as u32) & 31))
                                                    as i128,
                                            ),
                                            Some(PrimType::U64) => Some(
                                                ((*a as u64).wrapping_shr((*b as u32) & 63))
                                                    as i128,
                                            ),
                                            Some(PrimType::U128) => Some(
                                                ((*a as u128).wrapping_shr((*b as u32) & 127))
                                                    as i128,
                                            ),
                                            _ => (*a >= 0)
                                                .then_some(a.wrapping_shr((*b as u32) & 127)),
                                        };
                                        val.map(Constant::Int)
                                    }
                                }
                                BinOp::Eq => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a == b)),
                                BinOp::Ne => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a != b)),
                                BinOp::Lt => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a < b)),
                                BinOp::Le => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a <= b)),
                                BinOp::Gt => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a > b)),
                                BinOp::Ge => ((0..=127).contains(a) && (0..=127).contains(b))
                                    .then_some(Constant::Bool(a >= b)),
                            };
                            if let Some(c) = folded {
                                *rv = Rvalue::Use(Operand::Constant(c));
                                changed = true;
                            }
                        }
                        Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(a))) => {
                            *rv = Rvalue::Use(Operand::Constant(Constant::Int(wrap_int(
                                a.wrapping_neg(),
                            ))));
                            changed = true;
                        }
                        Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Bool(b))) => {
                            *rv = Rvalue::Use(Operand::Constant(Constant::Bool(!*b)));
                            changed = true;
                        }
                        Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Int(a)))
                            if matches!(
                                dst_prim,
                                Some(
                                    PrimType::I8
                                        | PrimType::I16
                                        | PrimType::I32
                                        | PrimType::I64
                                        | PrimType::I128
                                        | PrimType::U8
                                        | PrimType::U16
                                        | PrimType::U32
                                        | PrimType::U64
                                        | PrimType::U128
                                )
                            ) =>
                        {
                            *rv = Rvalue::Use(Operand::Constant(Constant::Int(wrap_int(!*a))));
                            changed = true;
                        }
                        Rvalue::Binary(
                            BinOp::Eq,
                            Operand::Constant(Constant::Bool(a)),
                            Operand::Constant(Constant::Bool(b)),
                        ) => {
                            *rv = Rvalue::Use(Operand::Constant(Constant::Bool(a == b)));
                            changed = true;
                        }
                        Rvalue::Binary(
                            BinOp::Ne,
                            Operand::Constant(Constant::Bool(a)),
                            Operand::Constant(Constant::Bool(b)),
                        ) => {
                            *rv = Rvalue::Use(Operand::Constant(Constant::Bool(a != b)));
                            changed = true;
                        }
                        _ => {}
                    }
                }
            }
        }

        // Collect single-definition constant locals so SwitchInt folding can use the
        // discriminant local's declared integer width and signedness.
        let mut sw_def_counts: HashMap<Local, usize> = HashMap::new();
        let mut sw_ref_taken: HashSet<Local> = HashSet::new();
        let mut sw_const_defs: HashMap<Local, Constant> = HashMap::new();
        for block in body.blocks.node_weights() {
            for instr in &block.instructions {
                match instr {
                    Instruction::Assign(dst, rv) => {
                        *sw_def_counts.entry(*dst).or_insert(0) += 1;
                        match rv {
                            Rvalue::Use(Operand::Constant(c)) => {
                                sw_const_defs.insert(*dst, c.clone());
                            }
                            Rvalue::Ref(l, _) => {
                                sw_ref_taken.insert(*l);
                            }
                            _ => {}
                        }
                    }
                    Instruction::Phi(dst, _) | Instruction::Call(Some(dst), _, _) => {
                        *sw_def_counts.entry(*dst).or_insert(0) += 1;
                    }
                    _ => {}
                }
            }
        }
        sw_const_defs.retain(|l, _| {
            l.0 >= body.arg_count
                && sw_def_counts.get(l).copied().unwrap_or(0) == 1
                && !sw_ref_taken.contains(l)
        });

        let fold_switch_int = |v: i128,
                               bit_info: Option<(u32, bool)>,
                               targets: &[(u128, BlockId)],
                               otherwise: BlockId|
         -> BlockId {
            if let Some((bits, is_unsigned)) = bit_info {
                let mask = if bits == 128 {
                    u128::MAX
                } else {
                    (1u128 << bits) - 1
                };
                let val = (v as u128) & mask;
                if is_unsigned {
                    return targets
                        .iter()
                        .find(|(case_val, _)| *case_val <= mask && *case_val == val)
                        .map(|(_, tgt)| *tgt)
                        .unwrap_or(otherwise);
                }
                let max_s = mask >> 1;
                let min_s = -(max_s as i128) - 1;
                return targets
                    .iter()
                    .find(|(case_val, _)| {
                        let norm = if *case_val <= max_s {
                            Some(*case_val)
                        } else if (*case_val as i128) >= min_s && (*case_val as i128) < 0 {
                            Some(*case_val & mask)
                        } else {
                            None
                        };
                        norm == Some(val)
                    })
                    .map(|(_, tgt)| *tgt)
                    .unwrap_or(otherwise);
            }
            let (min_s, max_s, mask) = if v >= i32::MIN as i128 && v <= i32::MAX as i128 {
                (i32::MIN as i128, i32::MAX as u128, u32::MAX as u128)
            } else if v >= i64::MIN as i128 && v <= i64::MAX as i128 {
                (i64::MIN as i128, i64::MAX as u128, u64::MAX as u128)
            } else {
                (i128::MIN, i128::MAX as u128, u128::MAX)
            };
            let val = (v as u128) & mask;
            targets
                .iter()
                .find(|(case_val, _)| {
                    let norm = if *case_val <= max_s {
                        Some(*case_val)
                    } else if (*case_val as i128) >= min_s && (*case_val as i128) < 0 {
                        Some(*case_val & mask)
                    } else {
                        None
                    };
                    norm == Some(val)
                })
                .map(|(_, tgt)| *tgt)
                .unwrap_or(otherwise)
        };

        // Fold constant-condition SwitchInt terminators into direct Goto edges.
        let block_ids: Vec<BlockId> = body.blocks.node_indices().collect();
        for bid in block_ids {
            let chosen_target = match &body.blocks[bid].terminator {
                Some(Terminator::SwitchInt(op, targets, otherwise)) => {
                    let resolved: Option<(&Constant, Option<(u32, bool)>)> = match op {
                        Operand::Constant(c) => Some((c, None)),
                        Operand::Copy(l) | Operand::Move(l) => sw_const_defs.get(l).map(|c| {
                            let info = body.locals.get(l.0).and_then(|ld| {
                                ld.int_bit_width()
                                    .map(|bits| (bits, ld.is_unsigned_integer()))
                            });
                            (c, info)
                        }),
                    };
                    match resolved {
                        Some((Constant::Bool(b), _)) => {
                            let val = if *b { 1u128 } else { 0u128 };
                            Some(
                                targets
                                    .iter()
                                    .find(|(case_val, _)| *case_val == val)
                                    .map(|(_, tgt)| *tgt)
                                    .unwrap_or(*otherwise),
                            )
                        }
                        Some((Constant::Int(v), bit_info)) => {
                            Some(fold_switch_int(*v, bit_info, targets, *otherwise))
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(chosen) = chosen_target {
                let pruned_succs: Vec<BlockId> = body
                    .blocks
                    .neighbors(bid)
                    .filter(|&dst| dst != chosen)
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();

                body.blocks[bid].terminator = Some(Terminator::Goto(chosen));
                body.blocks
                    .retain_edges(|g, e| g.edge_endpoints(e).unwrap().0 != bid);
                body.blocks
                    .add_edge(bid, chosen, ControlFlow::Unconditional);

                for succ in pruned_succs {
                    for instr in &mut body.blocks[succ].instructions {
                        if let Instruction::Phi(_, incoming) = instr {
                            incoming.retain(|(pred, _)| *pred != bid);
                        }
                    }
                }
                changed = true;
            }
        }

        // Phi-aware constant & trivial-copy propagation:
        // Fold Phi nodes whose incoming locals all evaluate to the same single-def
        // constant (with matching LocalData.ty), or all refer to the same single
        // incoming local without violating parallel-Phi or non-SSA semantics.
        let mut def_counts: HashMap<Local, usize> = HashMap::new();
        let mut ref_taken: HashSet<Local> = HashSet::new();
        let mut const_defs: HashMap<Local, Constant> = HashMap::new();
        let mut entry_defs: HashSet<Local> = HashSet::new();
        for node_idx in body.blocks.node_indices() {
            let block = &body.blocks[node_idx];
            let is_entry = node_idx == body.entry;
            for instr in &block.instructions {
                match instr {
                    Instruction::Assign(dst, rv) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                        if is_entry {
                            entry_defs.insert(*dst);
                        }
                        if let Rvalue::Ref(target, _) = rv {
                            ref_taken.insert(*target);
                        }
                        if let Rvalue::Use(Operand::Constant(c)) = rv {
                            if !matches!(c, Constant::Float(_)) && dst.0 >= body.arg_count {
                                const_defs.insert(*dst, c.clone());
                            }
                        }
                    }
                    Instruction::Phi(dst, _) | Instruction::Call(Some(dst), _, _) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                        if is_entry {
                            entry_defs.insert(*dst);
                        }
                    }
                    _ => {}
                }
            }
        }
        const_defs.retain(|local, _| {
            def_counts.get(local).copied().unwrap_or(0) == 1 && !ref_taken.contains(local)
        });

        let same_exact_const = |a: &Constant, b: &Constant| -> bool {
            match (a, b) {
                (Constant::Int(x), Constant::Int(y)) => x == y,
                (Constant::Bool(x), Constant::Bool(y)) => x == y,
                (Constant::Str(x), Constant::Str(y)) => x == y,
                (Constant::Bytes(x), Constant::Bytes(y)) => x == y,
                (Constant::Nil, Constant::Nil) => true,
                _ => false,
            }
        };

        let local_types: Vec<_> = body.locals.iter().map(|d| d.ty.clone()).collect();

        for block in body.blocks.node_weights_mut() {
            let mut phi_defs_in_block: HashSet<Local> = HashSet::new();
            let mut phi_uses_in_block: HashSet<Local> = HashSet::new();
            for instr in &block.instructions {
                if let Instruction::Phi(dst, incoming) = instr {
                    phi_defs_in_block.insert(*dst);
                    for (_, l) in incoming {
                        if l != dst {
                            phi_uses_in_block.insert(*l);
                        }
                    }
                }
            }

            for instr in &mut block.instructions {
                let replacement = if let Instruction::Phi(dst, incoming) = instr {
                    if phi_uses_in_block.contains(dst) {
                        None
                    } else {
                        let dst_is_single_def_ssa = def_counts.get(dst).copied().unwrap_or(0) == 1
                            && !ref_taken.contains(dst)
                            && dst.0 >= body.arg_count;
                        let had_self_ref =
                            dst_is_single_def_ssa && incoming.iter().any(|(_, l)| l == dst);
                        let non_self: Vec<Local> = if dst_is_single_def_ssa {
                            incoming
                                .iter()
                                .map(|(_, l)| *l)
                                .filter(|l| l != dst)
                                .collect()
                        } else {
                            incoming.iter().map(|(_, l)| *l).collect()
                        };
                        let dst_ty = local_types.get(dst.0);
                        let types_match = dst_ty.is_some()
                            && non_self.iter().all(|l| local_types.get(l.0) == dst_ty);

                        if types_match {
                            if let Some(&first) = non_self.first() {
                                let first_immutable_dominating = !ref_taken.contains(&first)
                                    && if first.0 < body.arg_count {
                                        def_counts.get(&first).copied().unwrap_or(0) == 0
                                    } else {
                                        def_counts.get(&first).copied().unwrap_or(0) == 1
                                            && entry_defs.contains(&first)
                                    };
                                if let Some(first_c) = const_defs.get(&first) {
                                    if non_self.iter().all(|l| {
                                        const_defs
                                            .get(l)
                                            .is_some_and(|c| same_exact_const(first_c, c))
                                    }) {
                                        Some(Instruction::Assign(
                                            *dst,
                                            Rvalue::Use(Operand::Constant(first_c.clone())),
                                        ))
                                    } else {
                                        None
                                    }
                                } else if non_self.iter().all(|&l| l == first)
                                    && !phi_defs_in_block.contains(&first)
                                    && (!had_self_ref || first_immutable_dominating)
                                {
                                    Some(Instruction::Assign(
                                        *dst,
                                        Rvalue::Use(Operand::Copy(first)),
                                    ))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    }
                } else {
                    None
                };
                if let Some(new_instr) = replacement {
                    *instr = new_instr;
                    changed = true;
                }
            }
        }

        changed
    }
}

fn int_width_and_min(dest: Local, locals: &[crate::LocalData]) -> (i128, Option<i128>) {
    use izel_typeck::type_system::{PrimType, Type};
    match locals.get(dest.0).map(|l| &l.ty) {
        Some(Type::Prim(PrimType::I8)) => (8, Some(i8::MIN as i128)),
        Some(Type::Prim(PrimType::I16)) => (16, Some(i16::MIN as i128)),
        Some(Type::Prim(PrimType::I32)) => (32, Some(i32::MIN as i128)),
        Some(Type::Prim(izel_typeck::type_system::PrimType::I64)) => (64, Some(i64::MIN as i128)),
        Some(Type::Prim(PrimType::I128)) => (128, Some(i128::MIN)),
        Some(Type::Prim(PrimType::U8)) => (8, None),
        Some(Type::Prim(PrimType::U16)) => (16, None),
        Some(Type::Prim(PrimType::U32)) => (32, None),
        Some(Type::Prim(PrimType::U64)) => (64, None),
        Some(Type::Prim(PrimType::U128)) => (128, None),
        _ => (64, Some(i64::MIN as i128)),
    }
}

fn rvalue_blocks_licm(rv: &Rvalue) -> bool {
    match rv {
        Rvalue::Ref(_, _) | Rvalue::Array(_) => true,
        Rvalue::Use(op) | Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
            matches!(op, Operand::Move(_))
        }
        Rvalue::Binary(_, l, r) => matches!(l, Operand::Move(_)) || matches!(r, Operand::Move(_)),
    }
}

fn rvalue_may_trap(rv: &Rvalue, dest: Local, locals: &[crate::LocalData]) -> bool {
    let type_local = match rv {
        Rvalue::Binary(_, Operand::Copy(l) | Operand::Move(l), _)
        | Rvalue::Binary(_, _, Operand::Copy(l) | Operand::Move(l))
        | Rvalue::Unary(_, Operand::Copy(l) | Operand::Move(l)) => *l,
        _ => dest,
    };
    let (width, min_val) = int_width_and_min(type_local, locals);
    match rv {
        Rvalue::Binary(BinOp::Div | BinOp::Rem, lhs, Operand::Constant(Constant::Int(c))) => {
            let lhs_neg_const = matches!(lhs, Operand::Constant(Constant::Int(v)) if *v < 0);
            *c == 0 || (*c == -1 && (min_val.is_some() || lhs_neg_const))
        }
        Rvalue::Binary(BinOp::Div | BinOp::Rem, _, _) => true,
        Rvalue::Binary(BinOp::Shl | BinOp::Shr, _, Operand::Constant(Constant::Int(c))) => {
            *c < 0 || *c >= width
        }
        Rvalue::Binary(BinOp::Shl | BinOp::Shr, _, _) => true,
        Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(c))) => match min_val {
            Some(m) => *c == m,
            None => *c != 0,
        },
        Rvalue::Unary(UnOp::Neg, _) => true,
        _ => false,
    }
}

pub struct Dce;

impl Dce {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut any_changed = false;
        let mut changed = true;
        while changed {
            changed = false;

            // 1. Identify used locals
            let mut used_locals = HashSet::new();
            for block in body.blocks.node_weights() {
                for instr in &block.instructions {
                    self::collect_used_locals_instr(instr, &mut used_locals);
                }
                if let Some(term) = &block.terminator {
                    self::collect_used_locals_term(term, &mut used_locals);
                }
            }

            // 2. Sweep unused assignments
            for bid in body.blocks.node_indices().collect::<Vec<_>>() {
                let mut i = 0;
                while i < body.blocks[bid].instructions.len() {
                    let mut remove = false;
                    if let Instruction::Assign(local, rv) = &body.blocks[bid].instructions[i] {
                        let may_trap = rvalue_may_trap(rv, *local, &body.locals);
                        if !may_trap && !used_locals.contains(local) {
                            remove = true;
                        }
                    } else if let Instruction::Phi(local, _) = &body.blocks[bid].instructions[i] {
                        if !used_locals.contains(local) {
                            remove = true;
                        }
                    }

                    if remove {
                        body.remove_instruction(bid, i);
                        changed = true;
                        any_changed = true;
                    } else {
                        i += 1;
                    }
                }
            }
        }

        // 3. Remove unreachable blocks
        let mut reachable = HashSet::new();
        let mut stack = vec![body.entry];
        while let Some(node) = stack.pop() {
            if reachable.insert(node) {
                for succ in body.blocks.neighbors(node) {
                    stack.push(succ);
                }
            }
        }

        for idx in body.blocks.node_indices().collect::<Vec<_>>() {
            if !reachable.contains(&idx) {
                let dead_succs: Vec<BlockId> = body
                    .blocks
                    .neighbors(idx)
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();
                let had_content = !body.blocks[idx].instructions.is_empty()
                    || body.blocks[idx].terminator.is_some()
                    || !dead_succs.is_empty();
                if had_content {
                    body.clear_block_instructions(idx);
                    body.blocks[idx].terminator = None;
                    if !dead_succs.is_empty() {
                        body.blocks
                            .retain_edges(|g, e| g.edge_endpoints(e).unwrap().0 != idx);
                        for succ in dead_succs {
                            for instr in &mut body.blocks[succ].instructions {
                                if let Instruction::Phi(_, incoming) = instr {
                                    incoming.retain(|(pred, _)| *pred != idx);
                                }
                            }
                        }
                    }
                    any_changed = true;
                }
            }
        }

        any_changed
    }
}

pub struct PipelineFusion;

impl PipelineFusion {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        fn fused_callee(first: &str, second: &str) -> Option<&'static str> {
            match (first, second) {
                ("map", "filter") => Some("map_filter"),
                ("map", "map") => Some("map_map"),
                ("filter", "filter") => Some("filter_filter"),
                ("filter", "map") => Some("filter_map"),
                ("map", "collect") => Some("map_collect"),
                ("filter", "collect") => Some("filter_collect"),
                ("map_filter", "collect") => Some("map_filter_collect"),
                _ => None,
            }
        }

        let mut any_changed = false;
        let mut changed = true;
        while changed {
            changed = false;
            let mut use_counts: HashMap<Local, usize> = HashMap::new();
            for b in body.blocks.node_weights() {
                for instr in &b.instructions {
                    let mut used = HashSet::new();
                    match instr {
                        Instruction::Assign(_, rv) => {
                            collect_used_locals_rvalue(rv, &mut used);
                        }
                        Instruction::Call(_, _, args) => {
                            for a in args {
                                collect_used_locals_operand(a, &mut used);
                            }
                        }
                        Instruction::Phi(_, incoming) => {
                            for (_, l) in incoming {
                                used.insert(*l);
                            }
                        }
                        Instruction::Assert(op, _) => {
                            collect_used_locals_operand(op, &mut used);
                        }
                        _ => {}
                    }
                    for l in used {
                        *use_counts.entry(l).or_insert(0) += 1;
                    }
                }
                if let Some(term) = &b.terminator {
                    let mut used = HashSet::new();
                    match term {
                        Terminator::Return(Some(op)) | Terminator::SwitchInt(op, _, _) => {
                            collect_used_locals_operand(op, &mut used);
                        }
                        _ => {}
                    }
                    for l in used {
                        *use_counts.entry(l).or_insert(0) += 1;
                    }
                }
            }
            for bid in body.blocks.node_indices().collect::<Vec<_>>() {
                let mut i = 0;
                while i + 1 < body.blocks[bid].instructions.len() {
                    let fused = match (
                        &body.blocks[bid].instructions[i],
                        &body.blocks[bid].instructions[i + 1],
                    ) {
                        (
                            Instruction::Call(Some(tmp), first_fn, first_args),
                            Instruction::Call(dest, second_fn, second_args),
                        ) if use_counts.get(tmp).copied().unwrap_or(0) == 1
                            && !second_args.iter().skip(1).any(
                                |a| matches!(a, Operand::Copy(l) | Operand::Move(l) if l == tmp),
                            )
                            && matches!(
                                second_args.first(),
                                Some(Operand::Copy(l) | Operand::Move(l)) if l == tmp
                            ) =>
                        {
                            fused_callee(first_fn, second_fn).map(|fused_name| {
                                let mut merged_args = first_args.clone();
                                merged_args.extend(second_args.iter().skip(1).cloned());
                                Instruction::Call(*dest, fused_name.to_string(), merged_args)
                            })
                        }
                        _ => None,
                    };

                    if let Some(fused_instr) = fused {
                        body.blocks[bid].instructions[i] = fused_instr;
                        body.remove_instruction(bid, i + 1);
                        changed = true;
                        any_changed = true;
                    } else {
                        i += 1;
                    }
                }
            }
        }
        any_changed
    }
}

pub struct Licm;

impl Licm {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut any_changed = false;
        let doms = petgraph::algo::dominators::simple_fast(&body.blocks, body.entry);
        let mut back_edges = Vec::new();
        for edge_idx in body.blocks.edge_indices() {
            let (src, dst) = body
                .blocks
                .edge_endpoints(edge_idx)
                .expect("edge index must have endpoints");
            if doms
                .dominators(src)
                .is_some_and(|mut it| it.any(|d| d == dst))
            {
                back_edges.push((src, dst));
            }
        }

        for (tail, header) in back_edges {
            let mut loop_nodes = HashSet::new();
            loop_nodes.insert(header);
            let mut work = Vec::new();
            if tail != header {
                loop_nodes.insert(tail);
                work.push(tail);
            }
            while let Some(node) = work.pop() {
                for pred in body
                    .blocks
                    .neighbors_directed(node, petgraph::Direction::Incoming)
                {
                    if pred != header && loop_nodes.insert(pred) {
                        work.push(pred);
                    }
                }
            }

            let outside_preds: Vec<BlockId> = body
                .blocks
                .neighbors_directed(header, petgraph::Direction::Incoming)
                .filter(|pred| !loop_nodes.contains(pred))
                .collect();
            if outside_preds.len() != 1 {
                continue;
            }
            let preheader_id = outside_preds[0];
            if !matches!(
                body.blocks[preheader_id].terminator,
                Some(Terminator::Goto(_))
            ) {
                continue;
            }

            // Blocks that can reach `preheader_id` without passing through the loop.
            let mut pre_reach = HashSet::new();
            let mut pre_work = vec![preheader_id];
            pre_reach.insert(preheader_id);
            while let Some(n) = pre_work.pop() {
                for pred in body
                    .blocks
                    .neighbors_directed(n, petgraph::Direction::Incoming)
                {
                    if !loop_nodes.contains(&pred) && pre_reach.insert(pred) {
                        pre_work.push(pred);
                    }
                }
            }

            let mut loop_def_counts: HashMap<Local, usize> = HashMap::new();
            let mut outer_defs: HashSet<Local> = (0..body.arg_count).map(Local).collect();
            let mut mut_ref_taken: HashSet<Local> = HashSet::new();
            for node in body.blocks.node_indices() {
                let in_loop = loop_nodes.contains(&node);
                let in_pre = pre_reach.contains(&node);
                for instr in &body.blocks[node].instructions {
                    if let Instruction::Assign(_, Rvalue::Ref(target, true)) = instr {
                        mut_ref_taken.insert(*target);
                    }
                    match instr {
                        Instruction::Assign(l, _)
                        | Instruction::Phi(l, _)
                        | Instruction::Call(Some(l), _, _) => {
                            if in_loop {
                                *loop_def_counts.entry(*l).or_insert(0) += 1;
                            } else if in_pre {
                                outer_defs.insert(*l);
                            }
                        }
                        _ => {}
                    }
                }
            }

            if loop_nodes.iter().any(|&n| {
                body.blocks[n]
                    .instructions
                    .iter()
                    .any(|i| matches!(i, Instruction::ZoneEnter(_) | Instruction::ZoneExit(_)))
            }) {
                continue;
            }
            let exit_blocks: Vec<BlockId> = loop_nodes
                .iter()
                .copied()
                .filter(|&n| {
                    body.blocks
                        .neighbors_directed(n, petgraph::Direction::Outgoing)
                        .any(|s| !loop_nodes.contains(&s))
                })
                .collect();

            let mut loop_storage_locals: HashSet<Local> = HashSet::new();
            for &n in &loop_nodes {
                for instr in &body.blocks[n].instructions {
                    if let Instruction::StorageLive(l) | Instruction::StorageDead(l) = instr {
                        loop_storage_locals.insert(*l);
                    }
                }
            }
            let mut outer_uses: HashSet<Local> = HashSet::new();
            for node in body.blocks.node_indices() {
                if !loop_nodes.contains(&node) {
                    for instr in &body.blocks[node].instructions {
                        match instr {
                            Instruction::Assign(_, rv) => {
                                collect_used_locals_rvalue(rv, &mut outer_uses);
                            }
                            Instruction::Call(_, _, args) => {
                                for a in args {
                                    collect_used_locals_operand(a, &mut outer_uses);
                                }
                            }
                            Instruction::Phi(_, incoming) => {
                                for (_, l) in incoming {
                                    outer_uses.insert(*l);
                                }
                            }
                            Instruction::Assert(op, _) => {
                                collect_used_locals_operand(op, &mut outer_uses);
                            }
                            _ => {}
                        }
                    }
                    if let Some(term) = &body.blocks[node].terminator {
                        collect_used_locals_term(term, &mut outer_uses);
                    }
                }
            }

            let mut sorted_nodes: Vec<BlockId> = loop_nodes.iter().copied().collect();
            sorted_nodes.sort_by_key(|n| n.index());

            for node in sorted_nodes {
                let dominates_all_exits = if node != header && !exit_blocks.is_empty() {
                    let mut seen = HashSet::new();
                    let mut stack = vec![header];
                    seen.insert(header);
                    while let Some(cur) = stack.pop() {
                        for succ in body
                            .blocks
                            .neighbors_directed(cur, petgraph::Direction::Outgoing)
                        {
                            if succ != node && loop_nodes.contains(&succ) && seen.insert(succ) {
                                stack.push(succ);
                            }
                        }
                    }
                    !exit_blocks.iter().any(|e| seen.contains(e))
                } else {
                    true
                };
                let mut hoisted = Vec::new();
                let mut hoisted_spans = Vec::new();
                let mut hoisted_locals: HashSet<Local> = HashSet::new();
                let mut remaining: Vec<(Instruction, Option<u32>)> = body.blocks[node]
                    .instructions
                    .drain(..)
                    .enumerate()
                    .map(|(old_idx, instr)| (instr, body.instr_spans.remove(&(node, old_idx))))
                    .collect();
                loop {
                    let mut round_changed = false;
                    let mut next_remaining = Vec::with_capacity(remaining.len());
                    for (instr, sp) in remaining {
                        let hoist_dest = match &instr {
                            Instruction::Assign(dest, rv)
                                if !rvalue_blocks_licm(rv)
                                    && !rvalue_may_trap(rv, *dest, &body.locals) =>
                            {
                                let mut used = HashSet::new();
                                collect_used_locals_rvalue(rv, &mut used);
                                let mut operands_ok = true;
                                for l in &used {
                                    let def_ok = !loop_def_counts.contains_key(l)
                                        || hoisted_locals.contains(l);
                                    if !def_ok || mut_ref_taken.contains(l) {
                                        operands_ok = false;
                                        break;
                                    }
                                }
                                let ok = (dominates_all_exits || !outer_uses.contains(dest))
                                    && !outer_defs.contains(dest)
                                    && !mut_ref_taken.contains(dest)
                                    && !loop_storage_locals.contains(dest)
                                    && loop_def_counts.get(dest).copied().unwrap_or(0) == 1
                                    && operands_ok;
                                if ok {
                                    Some(*dest)
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if let Some(d) = hoist_dest {
                            hoisted_locals.insert(d);
                            hoisted.push(instr);
                            hoisted_spans.push(sp);
                            round_changed = true;
                        } else {
                            next_remaining.push((instr, sp));
                        }
                    }
                    remaining = next_remaining;
                    if !round_changed {
                        break;
                    }
                }
                let (kept, kept_spans): (Vec<Instruction>, Vec<Option<u32>>) =
                    remaining.into_iter().unzip();
                if !hoisted.is_empty() {
                    any_changed = true;
                }
                for (new_idx, sp) in kept_spans.into_iter().enumerate() {
                    if let Some(lo) = sp {
                        body.instr_spans.insert((node, new_idx), lo);
                    }
                }
                let pre_base = body.blocks[preheader_id].instructions.len();
                for (offset, sp) in hoisted_spans.into_iter().enumerate() {
                    if let Some(lo) = sp {
                        body.instr_spans
                            .insert((preheader_id, pre_base + offset), lo);
                    }
                }
                body.blocks[node].instructions = kept;
                body.blocks[preheader_id].instructions.extend(hoisted);
            }
        }
        any_changed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ValueKey {
    Binary(Option<crate::Type>, BinOp, OperandKey, OperandKey),
    Unary(Option<crate::Type>, UnOp, OperandKey),
    Cast(Option<crate::Type>, OperandKey, crate::Type),
    Ref(Option<crate::Type>, Local),
}

fn is_copy_type(ty: &crate::Type) -> bool {
    match ty {
        crate::Type::Prim(p) => !matches!(
            p,
            izel_typeck::type_system::PrimType::ZoneAllocator
                | izel_typeck::type_system::PrimType::Str
        ),
        crate::Type::Pointer(_, is_mut, _) => !is_mut,
        crate::Type::Function { .. } => true,
        crate::Type::Optional(inner) | crate::Type::Cascade(inner) => is_copy_type(inner),
        crate::Type::Static(fields) => fields.iter().all(|(_, t)| is_copy_type(t)),
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum OperandKey {
    Local(Local),
    Int(i128),
    FloatBits(u64),
    Bool(bool),
    Str(String),
    Bytes(Vec<u8>),
    Nil,
}

fn operand_to_key(op: &Operand) -> Option<OperandKey> {
    match op {
        Operand::Copy(l) => Some(OperandKey::Local(*l)),
        Operand::Move(_) => None,
        Operand::Constant(Constant::Int(i)) => Some(OperandKey::Int(*i)),
        Operand::Constant(Constant::Float(f)) => {
            (!f.is_nan()).then(|| OperandKey::FloatBits(f.to_bits()))
        }
        Operand::Constant(Constant::Bool(b)) => Some(OperandKey::Bool(*b)),
        Operand::Constant(Constant::Str(s)) => Some(OperandKey::Str(s.clone())),
        Operand::Constant(Constant::Bytes(b)) => Some(OperandKey::Bytes(b.clone())),
        Operand::Constant(Constant::Nil) => Some(OperandKey::Nil),
    }
}

fn rvalue_to_key(rv: &Rvalue, dst_ty: Option<crate::Type>) -> Option<ValueKey> {
    match rv {
        Rvalue::Binary(op, l, r) => Some(ValueKey::Binary(
            dst_ty,
            *op,
            operand_to_key(l)?,
            operand_to_key(r)?,
        )),
        Rvalue::Unary(op, inner) => Some(ValueKey::Unary(dst_ty, *op, operand_to_key(inner)?)),
        Rvalue::Cast(inner, ty) => Some(ValueKey::Cast(dst_ty, operand_to_key(inner)?, ty.clone())),
        Rvalue::Ref(l, false) => Some(ValueKey::Ref(dst_ty, *l)),
        Rvalue::Ref(_, true) | Rvalue::Use(_) | Rvalue::Array(_) => None,
    }
}

fn key_uses_local(key: &ValueKey, target: Local) -> bool {
    match key {
        ValueKey::Binary(_, _, l, r) => {
            matches!(l, OperandKey::Local(x) if *x == target)
                || matches!(r, OperandKey::Local(x) if *x == target)
        }
        ValueKey::Unary(_, _, inner) | ValueKey::Cast(_, inner, _) => {
            matches!(inner, OperandKey::Local(x) if *x == target)
        }
        ValueKey::Ref(_, l) => *l == target,
    }
}
fn invalidate_cse_local(table: &mut HashMap<ValueKey, Local>, local: Local) {
    table.retain(|k, v| *v != local && !key_uses_local(k, local));
}

/// Global Value Numbering (per-block pure expression deduplication).
pub struct Gvn;

impl Gvn {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut changed = false;
        let mut mut_ref_taken: HashSet<Local> = HashSet::new();
        for b in body.blocks.node_weights() {
            for instr in &b.instructions {
                if let Instruction::Assign(_, Rvalue::Ref(target, true)) = instr {
                    mut_ref_taken.insert(*target);
                }
            }
        }
        for block in body.blocks.node_weights_mut() {
            let mut table: HashMap<ValueKey, Local> = HashMap::new();
            for instr in &mut block.instructions {
                match instr {
                    Instruction::Assign(dst, rv) => {
                        let dst_local = *dst;
                        let mut moved_in_rv = Vec::new();
                        match rv {
                            Rvalue::Use(Operand::Move(l)) | Rvalue::Unary(_, Operand::Move(l)) => {
                                moved_in_rv.push(*l)
                            }
                            Rvalue::Binary(_, a, b) => {
                                if let Operand::Move(l) = a {
                                    moved_in_rv.push(*l);
                                }
                                if let Operand::Move(l) = b {
                                    moved_in_rv.push(*l);
                                }
                            }
                            _ => {}
                        }
                        let dst_ty = body.locals.get(dst_local.0).map(|l| l.ty.clone());
                        let dst_copyable = dst_ty.as_ref().is_some_and(is_copy_type);
                        let key_opt = dst_ty.and_then(|ty| rvalue_to_key(rv, Some(ty)));
                        if let Some(key) = key_opt {
                            if let Some(&prev) = table.get(&key) {
                                if prev != dst_local {
                                    *rv = Rvalue::Use(Operand::Copy(prev));
                                    changed = true;
                                }
                                invalidate_cse_local(&mut table, dst_local);
                            } else {
                                invalidate_cse_local(&mut table, dst_local);
                                if dst_copyable
                                    && !key_uses_local(&key, dst_local)
                                    && !mut_ref_taken.contains(&dst_local)
                                {
                                    table.insert(key, dst_local);
                                }
                            }
                        } else {
                            invalidate_cse_local(&mut table, dst_local);
                        }
                        for l in moved_in_rv {
                            invalidate_cse_local(&mut table, l);
                        }
                    }
                    Instruction::Phi(dst, _) => {
                        invalidate_cse_local(&mut table, *dst);
                    }
                    Instruction::Call(dst_opt, _, args) => {
                        for arg in args {
                            if let Operand::Move(l) = arg {
                                invalidate_cse_local(&mut table, *l);
                            }
                        }
                        if let Some(dst_local) = *dst_opt {
                            invalidate_cse_local(&mut table, dst_local);
                        }
                        for &l in &mut_ref_taken {
                            invalidate_cse_local(&mut table, l);
                        }
                    }
                    Instruction::Assert(Operand::Move(l), _) => {
                        invalidate_cse_local(&mut table, *l);
                    }
                    Instruction::StorageLive(l) | Instruction::StorageDead(l) => {
                        invalidate_cse_local(&mut table, *l);
                    }
                    Instruction::ZoneExit(_) => {
                        table.clear();
                    }
                    _ => {}
                }
            }
        }
        changed
    }
}

/// Scalar Replacement of Aggregates / Single-Assignment Copy Propagation.
pub struct Sroa;

impl Sroa {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut def_counts: HashMap<Local, usize> = HashMap::new();
        let mut def_loc: HashMap<Local, (BlockId, usize)> = HashMap::new();
        let mut ref_taken: HashSet<Local> = HashSet::new();
        let mut moved_locals: HashSet<Local> = HashSet::new();
        let mut storage_dead_locals: HashSet<Local> = HashSet::new();
        let mut copy_map: HashMap<Local, Local> = HashMap::new();
        let mut record_move = |op: &Operand| {
            if let Operand::Move(l) = op {
                moved_locals.insert(*l);
            }
        };

        for block_id in body.blocks.node_indices() {
            for (idx, instr) in body.blocks[block_id].instructions.iter().enumerate() {
                match instr {
                    Instruction::Assign(dst, rv) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                        def_loc.insert(*dst, (block_id, idx));
                        match rv {
                            Rvalue::Ref(target, _) => {
                                ref_taken.insert(*target);
                            }
                            Rvalue::Use(op) | Rvalue::Unary(_, op) | Rvalue::Cast(op, _) => {
                                record_move(op);
                                if let Rvalue::Use(Operand::Copy(src)) = rv {
                                    if dst.0 >= body.arg_count && dst != src {
                                        copy_map.insert(*dst, *src);
                                    }
                                }
                            }
                            Rvalue::Array(ops) => {
                                for op in ops {
                                    record_move(op);
                                }
                            }
                            Rvalue::Binary(_, l, r) => {
                                record_move(l);
                                record_move(r);
                            }
                        }
                    }
                    Instruction::Phi(dst, _) => {
                        *def_counts.entry(*dst).or_insert(0) += 1;
                        def_loc.insert(*dst, (block_id, idx));
                    }
                    Instruction::Call(dst, _, args) => {
                        for arg in args {
                            record_move(arg);
                        }
                        if let Some(d) = dst {
                            *def_counts.entry(*d).or_insert(0) += 1;
                            def_loc.insert(*d, (block_id, idx));
                        }
                    }
                    Instruction::Assert(op, _) => record_move(op),
                    Instruction::StorageDead(l) => {
                        storage_dead_locals.insert(*l);
                    }
                    _ => {}
                }
            }
            match &body.blocks[block_id].terminator {
                Some(Terminator::SwitchInt(op, _, _)) | Some(Terminator::Return(Some(op))) => {
                    record_move(op);
                }
                _ => {}
            }
        }

        let block_in_loop = |start: BlockId| -> bool {
            let mut visited = HashSet::new();
            let mut stack = Vec::new();
            let push_succs = |b: BlockId, stack: &mut Vec<BlockId>| {
                for n in body.blocks.neighbors(b) {
                    stack.push(n);
                }
                match &body.blocks[b].terminator {
                    Some(Terminator::Goto(t)) => stack.push(*t),
                    Some(Terminator::SwitchInt(_, targets, default)) => {
                        for (_, t) in targets {
                            stack.push(*t);
                        }
                        stack.push(*default);
                    }
                    _ => {}
                }
            };
            push_succs(start, &mut stack);
            while let Some(cur) = stack.pop() {
                if cur == start {
                    return true;
                }
                if visited.insert(cur) {
                    push_succs(cur, &mut stack);
                }
            }
            false
        };

        copy_map.retain(|dst, src| {
            let src_defs = def_counts.get(src).copied().unwrap_or(0);
            let is_mutated_arg = src.0 < body.arg_count && src_defs > 0;
            let same_type = match (body.locals.get(dst.0), body.locals.get(src.0)) {
                (Some(dl), Some(sl)) => dl.ty == sl.ty,
                _ => false,
            };
            let src_in_loop = def_loc
                .get(src)
                .map(|(sb, _)| block_in_loop(*sb))
                .unwrap_or(false);
            let same_block_before = matches!(
                (def_loc.get(src), def_loc.get(dst)),
                (Some((sb, si)), Some((db, di))) if sb == db && si < di
            );
            let src_dominates = src_defs == 0 || same_block_before;
            !is_mutated_arg
                && (!src_in_loop || same_block_before)
                && same_type
                && def_counts.get(dst).copied().unwrap_or(0) == 1
                && src_defs <= 1
                && src_dominates
                && !ref_taken.contains(dst)
                && !ref_taken.contains(src)
                && !moved_locals.contains(src)
                && (!moved_locals.contains(dst)
                    || body.locals.get(src.0).is_some_and(|l| is_copy_type(&l.ty)))
                && !storage_dead_locals.contains(src)
        });

        if copy_map.is_empty() {
            return false;
        }

        let mut changed = false;
        let rewrite_op = |op: &mut Operand, changed: &mut bool| match op {
            Operand::Copy(l) | Operand::Move(l) => {
                if let Some(&src) = copy_map.get(l) {
                    *l = src;
                    *changed = true;
                }
            }
            Operand::Constant(_) => {}
        };

        for block in body.blocks.node_weights_mut() {
            for instr in &mut block.instructions {
                match instr {
                    Instruction::Assign(_, rv) => match rv {
                        Rvalue::Use(op) => rewrite_op(op, &mut changed),
                        Rvalue::Binary(_, l, r) => {
                            rewrite_op(l, &mut changed);
                            rewrite_op(r, &mut changed);
                        }
                        Rvalue::Unary(_, inner) | Rvalue::Cast(inner, _) => {
                            rewrite_op(inner, &mut changed)
                        }
                        Rvalue::Array(ops) => {
                            for op in ops {
                                rewrite_op(op, &mut changed);
                            }
                        }
                        Rvalue::Ref(_, _) => {}
                    },
                    Instruction::Call(_, _, args) => {
                        for arg in args {
                            rewrite_op(arg, &mut changed);
                        }
                    }
                    Instruction::Assert(op, _) => rewrite_op(op, &mut changed),
                    Instruction::Phi(_, entries) => {
                        for (_, l) in entries {
                            if let Some(&src) = copy_map.get(l) {
                                *l = src;
                                changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(term) = &mut block.terminator {
                match term {
                    Terminator::Return(Some(op)) | Terminator::SwitchInt(op, _, _) => {
                        rewrite_op(op, &mut changed);
                    }
                    Terminator::Return(None) | Terminator::Goto(_) | Terminator::Abort => {}
                }
            }
        }

        changed
    }
}

/// Escape Analysis: prunes empty zones and dead non-escaping storage markers.
pub struct Escape;

impl Escape {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut changed = false;
        let mut active_locals = HashSet::new();
        for block in body.blocks.node_weights() {
            for instr in &block.instructions {
                match instr {
                    Instruction::Assign(dst, rv) => {
                        active_locals.insert(*dst);
                        collect_used_locals_rvalue(rv, &mut active_locals);
                    }
                    Instruction::Phi(dst, entries) => {
                        active_locals.insert(*dst);
                        for (_, l) in entries {
                            active_locals.insert(*l);
                        }
                    }
                    Instruction::Call(dst, _, args) => {
                        if let Some(d) = dst {
                            active_locals.insert(*d);
                        }
                        for op in args {
                            collect_used_locals_operand(op, &mut active_locals);
                        }
                    }
                    Instruction::Assert(op, _) => {
                        collect_used_locals_operand(op, &mut active_locals);
                    }
                    _ => {}
                }
            }
            if let Some(term) = &block.terminator {
                collect_used_locals_term(term, &mut active_locals);
            }
        }

        for bid in body.blocks.node_indices().collect::<Vec<_>>() {
            let mut i = 0;
            while i < body.blocks[bid].instructions.len() {
                if i + 1 < body.blocks[bid].instructions.len() {
                    if let (Instruction::ZoneEnter(z1), Instruction::ZoneExit(z2)) = (
                        &body.blocks[bid].instructions[i],
                        &body.blocks[bid].instructions[i + 1],
                    ) {
                        if z1 == z2 {
                            body.remove_instruction(bid, i + 1);
                            body.remove_instruction(bid, i);
                            changed = true;
                            continue;
                        }
                    }
                }
                match &body.blocks[bid].instructions[i] {
                    Instruction::StorageLive(l) | Instruction::StorageDead(l)
                        if !active_locals.contains(l) =>
                    {
                        body.remove_instruction(bid, i);
                        changed = true;
                    }
                    _ => i += 1,
                }
            }
        }

        changed
    }
}

/// CFG Block Inlining and Small-Function Module Inlining.
pub struct Inline;

impl Inline {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut changed = false;
        let candidates: Vec<BlockId> = body.blocks.node_indices().collect();
        for src in candidates {
            let Some(Terminator::Goto(dst)) = body.blocks[src].terminator else {
                continue;
            };
            if dst == src || dst == body.entry {
                continue;
            }
            let in_degree = body
                .blocks
                .neighbors_directed(dst, petgraph::Direction::Incoming)
                .count();
            if in_degree != 1 {
                continue;
            }
            if body.blocks[dst]
                .instructions
                .iter()
                .any(|i| matches!(i, Instruction::Phi(_, _)))
            {
                continue;
            }
            let dst_instrs = std::mem::take(&mut body.blocks[dst].instructions);
            let dst_term = body.blocks[dst].terminator.take();
            if dst_term.is_none() && dst_instrs.is_empty() {
                continue;
            }
            let base_len = body.blocks[src].instructions.len();
            body.blocks[src].instructions.extend(dst_instrs);
            body.merge_block_spans(src, dst, base_len);
            body.blocks[src].terminator = dst_term;
            use petgraph::visit::EdgeRef;
            let mut moved = Vec::new();
            while let Some((edge, succ)) = body
                .blocks
                .edges_directed(dst, petgraph::Direction::Outgoing)
                .next()
                .map(|e| (e.id(), e.target()))
            {
                let weight = body.blocks.remove_edge(edge).unwrap();
                moved.push((succ, weight));
            }
            for (succ, weight) in moved {
                body.blocks.add_edge(src, succ, weight);
            }
            while let Some(edge) = body.blocks.find_edge(src, dst) {
                body.blocks.remove_edge(edge);
            }
            for blk in body.blocks.node_weights_mut() {
                for instr in &mut blk.instructions {
                    if let Instruction::Phi(_, entries) = instr {
                        for (pred_blk, _) in entries {
                            if *pred_blk == dst {
                                *pred_blk = src;
                            }
                        }
                    }
                }
            }
            changed = true;
        }
        changed
    }

    fn inline_candidate_block(b: &MirBody) -> Option<BlockId> {
        let entry_blk = &b.blocks[b.entry];
        let target_id = if entry_blk.instructions.is_empty() {
            if let Some(Terminator::Goto(hdr)) = entry_blk.terminator {
                hdr
            } else {
                b.entry
            }
        } else {
            b.entry
        };
        let target_blk = &b.blocks[target_id];
        if target_blk.instructions.len() <= 6
            && matches!(target_blk.terminator, Some(Terminator::Return(_)))
        {
            Some(target_id)
        } else {
            None
        }
    }

    pub fn run_module(bodies: &mut [(String, MirBody)]) -> bool {
        let small_bodies: HashMap<String, (BlockId, MirBody)> = bodies
            .iter()
            .filter_map(|(name, b)| {
                let blk_id = Self::inline_candidate_block(b)?;
                let blk = &b.blocks[blk_id];
                let has_disallowed = blk.instructions.iter().any(|i| {
                    matches!(i, Instruction::Phi(_, _))
                        || matches!(i, Instruction::Call(_, callee, _) if callee == name)
                });
                if has_disallowed {
                    None
                } else {
                    Some((name.clone(), (blk_id, b.clone())))
                }
            })
            .collect();

        if small_bodies.is_empty() {
            return false;
        }

        let mut changed = false;
        for (caller_name, body) in bodies.iter_mut() {
            let mut next_local = body.locals.len();
            let block_ids: Vec<BlockId> = body.blocks.node_indices().collect();
            for block_id in block_ids {
                let mut new_instrs = Vec::new();
                let mut new_spans: Vec<Option<u32>> = Vec::new();
                let old_instrs = std::mem::take(&mut body.blocks[block_id].instructions);
                for (old_idx, instr) in old_instrs.into_iter().enumerate() {
                    let orig_span = body.instr_spans.remove(&(block_id, old_idx));
                    if let Instruction::Call(dest, ref callee, ref args) = instr {
                        if callee != caller_name {
                            if let Some((callee_blk_id, callee_body)) = small_bodies.get(callee) {
                                let callee_blk = &callee_body.blocks[*callee_blk_id];
                                let args_compatible = args.len() == callee_body.arg_count
                                    && args.iter().enumerate().all(|(idx, arg)| {
                                        let Some(param_ld) = callee_body.locals.get(idx) else {
                                            return false;
                                        };
                                        match arg {
                                            Operand::Copy(l) | Operand::Move(l) => body
                                                .locals
                                                .get(l.0)
                                                .is_some_and(|al| al.ty == param_ld.ty),
                                            Operand::Constant(_) => true,
                                        }
                                    });
                                let ret_compatible = match (dest, &callee_blk.terminator) {
                                    (Some(dest_local), Some(Terminator::Return(Some(ret_op)))) => {
                                        match ret_op {
                                            Operand::Copy(rl) | Operand::Move(rl) => {
                                                match (
                                                    body.locals.get(dest_local.0),
                                                    callee_body.locals.get(rl.0),
                                                ) {
                                                    (Some(dl), Some(rld)) => dl.ty == rld.ty,
                                                    _ => false,
                                                }
                                            }
                                            Operand::Constant(_) => true,
                                        }
                                    }
                                    _ => true,
                                };
                                if args_compatible && ret_compatible {
                                    let base = next_local;
                                    for ld in &callee_body.locals {
                                        body.locals.push(ld.clone());
                                    }
                                    next_local += callee_body.locals.len();

                                    for (idx, arg) in args.iter().enumerate() {
                                        new_instrs.push(Instruction::Assign(
                                            Local(base + idx),
                                            Rvalue::Use(arg.clone()),
                                        ));
                                    }

                                    let remap_local = |l: Local| Local(base + l.0);
                                    let remap_op = |op: &Operand| match op {
                                        Operand::Copy(l) => Operand::Copy(remap_local(*l)),
                                        Operand::Move(l) => Operand::Move(remap_local(*l)),
                                        Operand::Constant(c) => Operand::Constant(c.clone()),
                                    };

                                    let entry_blk = &callee_body.blocks[*callee_blk_id];
                                    for c_instr in &entry_blk.instructions {
                                        remap_inlined_instruction(
                                            c_instr,
                                            &remap_local,
                                            &remap_op,
                                            &mut new_instrs,
                                        );
                                    }
                                    if let (
                                        Some(dest_local),
                                        Some(Terminator::Return(Some(ret_op))),
                                    ) = (dest, &entry_blk.terminator)
                                    {
                                        new_instrs.push(Instruction::Assign(
                                            dest_local,
                                            Rvalue::Use(remap_op(ret_op)),
                                        ));
                                    }
                                    new_spans.resize(new_instrs.len(), orig_span);
                                    changed = true;
                                    continue;
                                }
                            }
                        }
                    }
                    new_instrs.push(instr);
                    new_spans.push(orig_span);
                }
                for (new_idx, sp) in new_spans.into_iter().enumerate() {
                    if let Some(lo) = sp {
                        body.instr_spans.insert((block_id, new_idx), lo);
                    }
                }
                body.blocks[block_id].instructions = new_instrs;
            }
        }
        changed
    }
}

/// Tail Call Optimization on MIR.
pub struct Tco;

impl Tco {
    pub fn run(body: &mut MirBody) {
        let _ = Self::run_changed(body);
    }

    pub fn run_changed(body: &mut MirBody) -> bool {
        let mut changed = false;
        let block_ids: Vec<BlockId> = body.blocks.node_indices().collect();
        for bid in block_ids {
            if let Some(Terminator::Goto(target)) = body.blocks[bid].terminator {
                if target != bid
                    && body.blocks[target].instructions.is_empty()
                    && matches!(body.blocks[target].terminator, Some(Terminator::Return(_)))
                {
                    body.blocks[bid].terminator = body.blocks[target].terminator.clone();
                    while let Some(edge) = body.blocks.find_edge(bid, target) {
                        body.blocks.remove_edge(edge);
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn run_for_name(body: &mut MirBody, fn_name: &str) -> bool {
        let arg_count = body.arg_count;
        let has_zone_or_addr_taken_param = body.blocks.node_weights().any(|bb| {
            bb.instructions.iter().any(|inst| {
                matches!(inst, Instruction::ZoneEnter(_))
                    || matches!(
                        inst,
                        Instruction::Assign(_, Rvalue::Ref(l, _)) if l.0 < arg_count
                    )
            })
        });
        if has_zone_or_addr_taken_param {
            return false;
        }
        let mut changed = false;
        let entry = body.entry;
        let block_ids: Vec<BlockId> = body.blocks.node_indices().collect();
        for bid in block_ids {
            let (pop_count, args) = match body.blocks[bid].terminator {
                Some(Terminator::Return(Some(Operand::Copy(ret_l) | Operand::Move(ret_l)))) => {
                    let Some(Instruction::Call(Some(call_dest), callee, args)) =
                        body.blocks[bid].instructions.last().cloned()
                    else {
                        continue;
                    };
                    if callee != fn_name || call_dest != ret_l || args.len() != body.arg_count {
                        continue;
                    }
                    (1usize, args)
                }
                Some(Terminator::Goto(join_id)) => {
                    let Some(Terminator::Return(Some(Operand::Copy(ret_l) | Operand::Move(ret_l)))) =
                        body.blocks[join_id].terminator
                    else {
                        continue;
                    };
                    if !body.blocks[join_id].instructions.is_empty() {
                        continue;
                    }
                    let instrs = &body.blocks[bid].instructions;
                    let len = instrs.len();
                    if len < 2 {
                        continue;
                    }
                    let Instruction::Assign(
                        dst_l,
                        Rvalue::Use(Operand::Copy(src_l) | Operand::Move(src_l)),
                    ) = &instrs[len - 1]
                    else {
                        continue;
                    };
                    let Instruction::Call(Some(call_dest), callee, args) = &instrs[len - 2] else {
                        continue;
                    };
                    if *dst_l != ret_l
                        || *src_l != *call_dest
                        || callee != fn_name
                        || args.len() != body.arg_count
                    {
                        continue;
                    }
                    (2usize, args.clone())
                }
                _ => continue,
            };
            let target_candidate = if body.blocks[entry].instructions.is_empty() {
                if let Some(Terminator::Goto(hdr)) = body.blocks[entry].terminator {
                    hdr
                } else {
                    entry
                }
            } else {
                entry
            };
            if body.blocks[target_candidate]
                .instructions
                .iter()
                .any(|i| matches!(i, Instruction::Phi(_, _)))
            {
                continue;
            }
            for _ in 0..pop_count {
                body.blocks[bid].instructions.pop();
            }
            let mut tmps = Vec::with_capacity(args.len());
            for (idx, arg) in args.into_iter().enumerate() {
                let tmp = Local(body.locals.len());
                let ty = body
                    .locals
                    .get(idx)
                    .map(|l| l.ty.clone())
                    .unwrap_or(Type::Error);
                body.locals.push(LocalData {
                    name: format!("tco_opt_tmp_{}", idx),
                    ty,
                });
                body.blocks[bid]
                    .instructions
                    .push(Instruction::Assign(tmp, Rvalue::Use(arg)));
                tmps.push(tmp);
            }
            for (idx, tmp) in tmps.into_iter().enumerate() {
                body.blocks[bid].instructions.push(Instruction::Assign(
                    Local(idx),
                    Rvalue::Use(Operand::Move(tmp)),
                ));
            }
            let loop_target = if body.blocks[entry].instructions.is_empty() {
                if let Some(Terminator::Goto(hdr)) = body.blocks[entry].terminator {
                    hdr
                } else {
                    entry
                }
            } else {
                entry
            };
            body.blocks[bid].terminator = Some(Terminator::Goto(loop_target));
            body.blocks
                .add_edge(bid, loop_target, ControlFlow::Unconditional);
            changed = true;
        }
        changed
    }
}

/// General-purpose 1-level self-recursion unrolling for small pure functions.
pub struct SelfRecInline;

#[derive(Clone)]
enum InlineableInstr {
    Assign(Local, Rvalue),
    Call(Option<Local>, String, Vec<Operand>),
    StorageLive(Local),
    StorageDead(Local),
}

impl SelfRecInline {
    pub fn run_for_name(body: &mut MirBody, fn_name: &str) -> bool {
        let block_count = body.blocks.node_count();
        let total_instrs: usize = body
            .blocks
            .node_weights()
            .map(|b| b.instructions.len())
            .sum();
        if block_count > 12 || total_instrs > 36 || body.arg_count == 0 {
            return false;
        }

        let mut self_calls = 0usize;
        let mut cloned_instrs: HashMap<BlockId, Vec<InlineableInstr>> = HashMap::new();
        for bid in body.blocks.node_indices() {
            let mut list = Vec::with_capacity(body.blocks[bid].instructions.len());
            for instr in &body.blocks[bid].instructions {
                match instr {
                    Instruction::Assign(l, rv) => {
                        list.push(InlineableInstr::Assign(*l, rv.clone()))
                    }
                    Instruction::Call(Some(d), callee, args)
                        if callee == fn_name && args.len() == body.arg_count =>
                    {
                        self_calls += 1;
                        list.push(InlineableInstr::Call(
                            Some(*d),
                            callee.clone(),
                            args.clone(),
                        ));
                    }
                    Instruction::StorageLive(l) => list.push(InlineableInstr::StorageLive(*l)),
                    Instruction::StorageDead(l) => list.push(InlineableInstr::StorageDead(*l)),
                    Instruction::Call(_, _, _)
                    | Instruction::Phi(_, _)
                    | Instruction::Assert(_, _)
                    | Instruction::ZoneEnter(_)
                    | Instruction::ZoneExit(_) => return false,
                }
            }
            cloned_instrs.insert(bid, list);
        }
        if self_calls == 0 || self_calls > 3 {
            return false;
        }

        let orig = body.clone();
        let orig_blocks: Vec<BlockId> = body.blocks.node_indices().collect();

        for bid in orig_blocks {
            let mut cur_bid = bid;
            while let Some((pos, dest, args)) = body.blocks[cur_bid]
                .instructions
                .iter()
                .enumerate()
                .find_map(|(i, instr)| match instr {
                    // All remaining Call instructions were validated at L1497-1513 to be self-calls with arg_count args
                    Instruction::Call(Some(d), _, a) => Some((i, *d, a.clone())),
                    _ => None,
                })
            {
                let tail_instrs = body.blocks[cur_bid].instructions.split_off(pos + 1);
                body.blocks[cur_bid].instructions.pop();
                let orig_term = body.blocks[cur_bid].terminator.take();
                let cont_bb = body.blocks.add_node(BasicBlock {
                    instructions: tail_instrs,
                    terminator: orig_term,
                });
                use petgraph::visit::EdgeRef;
                let mut moved = Vec::new();
                while let Some((eid, succ)) = body
                    .blocks
                    .edges_directed(cur_bid, petgraph::Direction::Outgoing)
                    .next()
                    .map(|e| (e.id(), e.target()))
                {
                    let w = body.blocks.remove_edge(eid).unwrap();
                    moved.push((succ, w));
                }
                for (succ, w) in moved {
                    body.blocks.add_edge(cont_bb, succ, w);
                }

                let local_offset = body.locals.len();
                body.locals.extend(orig.locals.iter().cloned());
                let remap_local = |l: Local| Local(l.0 + local_offset);
                let remap_op = |op: &Operand| match op {
                    Operand::Copy(l) => Operand::Copy(remap_local(*l)),
                    Operand::Move(l) => Operand::Move(remap_local(*l)),
                    Operand::Constant(c) => Operand::Constant(c.clone()),
                };

                let mut block_map: HashMap<BlockId, BlockId> = HashMap::new();
                for ob in orig.blocks.node_indices() {
                    let nb = body.blocks.add_node(BasicBlock {
                        instructions: Vec::new(),
                        terminator: None,
                    });
                    block_map.insert(ob, nb);
                }

                let cloned_entry = block_map[&orig.entry];
                for (idx, arg) in args.into_iter().enumerate() {
                    body.blocks[cur_bid].instructions.push(Instruction::Assign(
                        Local(local_offset + idx),
                        Rvalue::Use(arg),
                    ));
                }
                body.blocks[cur_bid].terminator = Some(Terminator::Goto(cloned_entry));
                body.blocks
                    .add_edge(cur_bid, cloned_entry, ControlFlow::Unconditional);

                for ob in orig.blocks.node_indices() {
                    let nb = block_map[&ob];
                    for instr in &cloned_instrs[&ob] {
                        let mapped = match instr {
                            InlineableInstr::Assign(l, rv) => {
                                let mrv = match rv {
                                    Rvalue::Use(o) => Rvalue::Use(remap_op(o)),
                                    Rvalue::Binary(op, l1, r1) => {
                                        Rvalue::Binary(*op, remap_op(l1), remap_op(r1))
                                    }
                                    Rvalue::Unary(op, o) => Rvalue::Unary(*op, remap_op(o)),
                                    Rvalue::Cast(o, ty) => Rvalue::Cast(remap_op(o), ty.clone()),
                                    Rvalue::Array(ops) => {
                                        Rvalue::Array(ops.iter().map(&remap_op).collect())
                                    }
                                    Rvalue::Ref(l1, m) => Rvalue::Ref(remap_local(*l1), *m),
                                };
                                Instruction::Assign(remap_local(*l), mrv)
                            }
                            InlineableInstr::Call(d, callee, cargs) => Instruction::Call(
                                d.map(remap_local),
                                callee.clone(),
                                cargs.iter().map(remap_op).collect(),
                            ),
                            InlineableInstr::StorageLive(l) => {
                                Instruction::StorageLive(remap_local(*l))
                            }
                            InlineableInstr::StorageDead(l) => {
                                Instruction::StorageDead(remap_local(*l))
                            }
                        };
                        body.blocks[nb].instructions.push(mapped);
                    }

                    match &orig.blocks[ob].terminator {
                        Some(Terminator::Return(Some(op))) => {
                            body.blocks[nb]
                                .instructions
                                .push(Instruction::Assign(dest, Rvalue::Use(remap_op(op))));
                            body.blocks[nb].terminator = Some(Terminator::Goto(cont_bb));
                            body.blocks
                                .add_edge(nb, cont_bb, ControlFlow::Unconditional);
                        }
                        Some(Terminator::Return(None)) => {
                            body.blocks[nb].terminator = Some(Terminator::Goto(cont_bb));
                            body.blocks
                                .add_edge(nb, cont_bb, ControlFlow::Unconditional);
                        }
                        Some(Terminator::Goto(t)) => {
                            let mt = block_map[t];
                            body.blocks[nb].terminator = Some(Terminator::Goto(mt));
                            body.blocks.add_edge(nb, mt, ControlFlow::Unconditional);
                        }
                        Some(Terminator::SwitchInt(op, targets, otherwise)) => {
                            let mtargets: Vec<_> =
                                targets.iter().map(|(v, t)| (*v, block_map[t])).collect();
                            let motherwise = block_map[otherwise];
                            for &(_, mt) in &mtargets {
                                body.blocks.add_edge(nb, mt, ControlFlow::Conditional(true));
                            }
                            body.blocks
                                .add_edge(nb, motherwise, ControlFlow::Conditional(false));
                            body.blocks[nb].terminator =
                                Some(Terminator::SwitchInt(remap_op(op), mtargets, motherwise));
                        }
                        Some(Terminator::Abort) => {
                            body.blocks[nb].terminator = Some(Terminator::Abort);
                        }
                        None => {}
                    }
                }

                cur_bid = cont_bb;
            }
        }
        true
    }
}

fn collect_used_locals_instr(instr: &Instruction, used: &mut HashSet<Local>) {
    match instr {
        Instruction::Assign(_, rv) => collect_used_locals_rvalue(rv, used),
        Instruction::Phi(_, operands) => {
            for (_, local) in operands {
                used.insert(*local);
            }
        }
        Instruction::Call(_, _, ops) => {
            for op in ops {
                collect_used_locals_operand(op, used);
            }
        }
        Instruction::Assert(op, _) => collect_used_locals_operand(op, used),
        _ => {}
    }
}

fn collect_used_locals_term(term: &Terminator, used: &mut HashSet<Local>) {
    match term {
        Terminator::Return(op) => {
            if let Some(o) = op {
                collect_used_locals_operand(o, used);
            }
        }
        Terminator::Goto(_) => {}
        Terminator::SwitchInt(op, _, _) => collect_used_locals_operand(op, used),
        Terminator::Abort => {}
    }
}

fn collect_used_locals_rvalue(rv: &Rvalue, used: &mut HashSet<Local>) {
    match rv {
        Rvalue::Use(op) => collect_used_locals_operand(op, used),
        Rvalue::Binary(_, l, r) => {
            collect_used_locals_operand(l, used);
            collect_used_locals_operand(r, used);
        }
        Rvalue::Unary(_, inner) | Rvalue::Cast(inner, _) => {
            collect_used_locals_operand(inner, used)
        }
        Rvalue::Array(ops) => {
            for op in ops {
                collect_used_locals_operand(op, used);
            }
        }
        Rvalue::Ref(local, _) => {
            used.insert(*local);
        }
    }
}

fn collect_used_locals_operand(op: &Operand, used: &mut HashSet<Local>) {
    match op {
        Operand::Copy(l) | Operand::Move(l) => {
            used.insert(*l);
        }
        _ => {}
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
fn remap_inlined_instruction(
    ci: &Instruction,
    remap_local: &dyn Fn(Local) -> Local,
    remap_op: &dyn Fn(&Operand) -> Operand,
    out: &mut Vec<Instruction>,
) {
    match ci {
        Instruction::Assign(d, rv) => {
            let remapped_rv = match rv {
                Rvalue::Use(op) => Rvalue::Use(remap_op(op)),
                Rvalue::Binary(op, l, r) => Rvalue::Binary(*op, remap_op(l), remap_op(r)),
                Rvalue::Unary(op, inner) => Rvalue::Unary(*op, remap_op(inner)),
                Rvalue::Cast(inner, ty) => Rvalue::Cast(remap_op(inner), ty.clone()),
                Rvalue::Array(ops) => Rvalue::Array(ops.iter().map(&remap_op).collect()),
                Rvalue::Ref(l, m) => Rvalue::Ref(remap_local(*l), *m),
            };
            out.push(Instruction::Assign(remap_local(*d), remapped_rv));
        }
        Instruction::Call(d, c, c_args) => {
            out.push(Instruction::Call(
                d.map(remap_local),
                c.clone(),
                c_args.iter().map(remap_op).collect(),
            ));
        }
        Instruction::Assert(op, msg) => {
            out.push(Instruction::Assert(remap_op(op), msg.clone()));
        }
        Instruction::ZoneEnter(z) => out.push(Instruction::ZoneEnter(z.clone())),
        Instruction::ZoneExit(z) => out.push(Instruction::ZoneExit(z.clone())),
        Instruction::StorageLive(l) => out.push(Instruction::StorageLive(remap_local(*l))),
        Instruction::StorageDead(l) => out.push(Instruction::StorageDead(remap_local(*l))),
        Instruction::Phi(_, _) => {}
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod v0292_coverage_tests {
    use super::*;
    use crate::{
        BasicBlock, BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };
    use izel_typeck::type_system::Type;

    #[test]
    fn test_v0292_const_fold_all_integer_widths_and_ops() {
        let prims = [
            PrimType::I8,
            PrimType::I16,
            PrimType::I32,
            PrimType::I64,
            PrimType::U8,
            PrimType::U16,
            PrimType::U32,
            PrimType::U64,
            PrimType::I128,
        ];
        let ops = [
            BinOp::Add,
            BinOp::Sub,
            BinOp::Mul,
            BinOp::Div,
            BinOp::Rem,
            BinOp::BitAnd,
            BinOp::BitOr,
            BinOp::BitXor,
            BinOp::Shl,
            BinOp::Shr,
            BinOp::Eq,
            BinOp::Ne,
            BinOp::Lt,
            BinOp::Le,
            BinOp::Gt,
            BinOp::Ge,
        ];
        for prim in prims {
            let mut body = MirBody::new();
            for (i, op) in ops.iter().enumerate() {
                body.locals.push(LocalData {
                    name: format!("v{i}"),
                    ty: Type::Prim(prim),
                });
                body.blocks[body.entry]
                    .instructions
                    .push(Instruction::Assign(
                        Local(i),
                        Rvalue::Binary(
                            *op,
                            Operand::Constant(Constant::Int(12)),
                            Operand::Constant(Constant::Int(3)),
                        ),
                    ));
            }
            let last = Local(ops.len() - 1);
            body.blocks[body.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(last))));
            ConstFold::run(&mut body);
        }
        let _ = BasicBlock {
            instructions: vec![],
            terminator: None,
        };
    }

    #[test]
    fn test_v0292_mir_optim_all_passes_comprehensive() {
        use crate::{
            BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody,
            Operand, Rvalue, Terminator,
        };
        use izel_typeck::type_system::Type;

        let mut body = MirBody::new();
        let a = Local(0);
        let b = Local(1);
        let c = Local(2);
        let d = Local(3);
        let e = Local(4);
        for name in ["a", "b", "c", "d", "e"] {
            body.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let bb0 = body.entry;
        let bb1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let bb2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        body.blocks[bb0].instructions.extend([
            Instruction::Assign(a, Rvalue::Use(Operand::Constant(Constant::Int(10)))),
            Instruction::Assign(b, Rvalue::Use(Operand::Constant(Constant::Int(20)))),
            // Duplicate expression for GVN
            Instruction::Assign(
                c,
                Rvalue::Binary(BinOp::Add, Operand::Copy(a), Operand::Copy(b)),
            ),
            Instruction::Assign(
                d,
                Rvalue::Binary(BinOp::Add, Operand::Copy(a), Operand::Copy(b)),
            ),
            // Dead assignment for DCE
            Instruction::Assign(e, Rvalue::Use(Operand::Constant(Constant::Int(999)))),
            // Shape alloc/set/get for SROA & Escape
            Instruction::Call(
                Some(e),
                "izel_rt_shape_alloc".into(),
                vec![Operand::Constant(Constant::Int(2))],
            ),
            Instruction::Call(
                None,
                "izel_rt_shape_set".into(),
                vec![
                    Operand::Copy(e),
                    Operand::Constant(Constant::Int(0)),
                    Operand::Copy(c),
                ],
            ),
            Instruction::Call(
                Some(d),
                "izel_rt_shape_get".into(),
                vec![Operand::Copy(e), Operand::Constant(Constant::Int(0))],
            ),
        ]);
        body.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
        body.blocks.add_edge(bb0, bb1, ControlFlow::Unconditional);

        // Loop block for LICM
        body.blocks[bb1].instructions.push(Instruction::Assign(
            c,
            Rvalue::Binary(BinOp::Add, Operand::Copy(a), Operand::Copy(b)),
        ));
        body.blocks[bb1].terminator =
            Some(Terminator::SwitchInt(Operand::Copy(d), vec![(0, bb2)], bb1));
        body.blocks
            .add_edge(bb1, bb2, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(bb1, bb1, ControlFlow::Conditional(false));

        body.blocks[bb2].terminator = Some(Terminator::Return(Some(Operand::Copy(d))));

        Gvn::run(&mut body);
        Sroa::run(&mut body);
        Escape::run(&mut body);
        Licm::run(&mut body);
        PipelineFusion::run(&mut body);
        Dce::run(&mut body);
        Inline::run(&mut body);
        Tco::run(&mut body);

        // Inline::run_module with small leaf callee + caller
        let mut callee = MirBody::new();
        callee.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee.blocks[callee.entry]
            .instructions
            .push(Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ));
        callee.blocks[callee.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        let mut caller = MirBody::new();
        caller.locals.push(LocalData {
            name: "v".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        caller.blocks[caller.entry]
            .instructions
            .push(Instruction::Call(
                Some(Local(0)),
                "leaf_inc".into(),
                vec![Operand::Constant(Constant::Int(41))],
            ));
        caller.blocks[caller.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let mut module_bodies = vec![
            ("leaf_inc".to_string(), callee),
            ("caller".to_string(), caller),
        ];
        let _ = Inline::run_module(&mut module_bodies);
        assert_eq!(module_bodies.len(), 2);
    }

    #[test]
    fn test_v0292_optim_const_fold_u128_and_edge_branches() {
        let mut body = MirBody::new();
        let u128_ty = Type::Prim(PrimType::U128);
        for name in [
            "d", "r", "shl_ok", "shl_oob", "shr_ok", "shr_oob", "b1", "b2", "s1", "s2", "c0",
        ] {
            body.locals.push(LocalData {
                name: name.into(),
                ty: u128_ty.clone(),
            });
        }
        let e = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks.add_edge(e, b1, ControlFlow::Unconditional);
        body.blocks.add_edge(e, b2, ControlFlow::Unconditional);

        body.blocks[e].instructions.extend([
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Div,
                    Operand::Constant(Constant::Int(100)),
                    Operand::Constant(Constant::Int(7)),
                ),
            ),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Rem,
                    Operand::Constant(Constant::Int(100)),
                    Operand::Constant(Constant::Int(7)),
                ),
            ),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(4)),
                ),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(200)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Shr,
                    Operand::Constant(Constant::Int(64)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                Local(5),
                Rvalue::Binary(
                    BinOp::Shr,
                    Operand::Constant(Constant::Int(64)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
            Instruction::Assign(
                Local(6),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(
                Local(7),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(
                Local(8),
                Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
            ),
            Instruction::Assign(
                Local(9),
                Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
            ),
            Instruction::Call(Some(Local(10)), "ext".into(), vec![]),
        ]);
        body.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(10)),
            vec![(1, b1)],
            b2,
        ));
        body.blocks[b1].instructions.push(Instruction::Assign(
            Local(6),
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        ));
        body.blocks[b1].instructions.push(Instruction::Assign(
            Local(8),
            Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
        ));
        body.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));

        ConstFold::run(&mut body);
    }

    #[test]
    fn test_v0292_optim_dce_single_use_licm_gvn_copy_cfg_inline_tco() {
        // 1. DCE with non-constant div + SingleUseLocalElim with Phi, Assert, StorageLive
        let mut body = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        for i in 0..5 {
            body.locals.push(LocalData {
                name: format!("l{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let e = body.entry;
        let b1 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks.add_edge(e, b1, ControlFlow::Unconditional);
        body.blocks[e].instructions.extend([
            Instruction::StorageLive(Local(1)),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(BinOp::Div, Operand::Copy(Local(0)), Operand::Copy(Local(0))),
            ),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assert(Operand::Copy(Local(2)), "ok".into()),
            Instruction::Phi(Local(3), vec![(e, Local(2))]),
            Instruction::StorageDead(Local(1)),
        ]);
        body.blocks[e].terminator = Some(Terminator::Goto(b1));
        body.blocks[b1]
            .instructions
            .push(Instruction::Phi(Local(4), vec![(e, Local(2))]));
        body.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        Dce::run(&mut body);
        PipelineFusion::run(&mut body);
        let _ = Inline::run_changed(&mut body);

        // 2. LICM with non-Goto preheader, mut_ref_taken, and non-const Div in loop
        let mut lbody = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        for i in 0..5 {
            lbody.locals.push(LocalData {
                name: format!("v{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let le = lbody.entry;
        let hdr = lbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let exit = lbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        lbody.blocks.add_edge(le, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(le, exit, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, exit, ControlFlow::Unconditional);
        lbody.blocks[le].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr)],
            exit,
        ));
        lbody.blocks[hdr].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Ref(Local(2), true)),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(BinOp::Div, Operand::Copy(Local(0)), Operand::Copy(Local(0))),
            ),
        ]);
        lbody.blocks[hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr)],
            exit,
        ));
        lbody.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
        Licm::run(&mut lbody);

        // 2b. LICM with Goto preheader + mut_ref_taken + non-const div
        let mut lbody2 = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        for i in 0..5 {
            lbody2.locals.push(LocalData {
                name: format!("w{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let pre = lbody2.entry;
        let hdr2 = lbody2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let ex2 = lbody2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        lbody2
            .blocks
            .add_edge(pre, hdr2, ControlFlow::Unconditional);
        lbody2
            .blocks
            .add_edge(hdr2, hdr2, ControlFlow::Unconditional);
        lbody2
            .blocks
            .add_edge(hdr2, ex2, ControlFlow::Unconditional);
        lbody2.blocks[pre].terminator = Some(Terminator::Goto(hdr2));
        lbody2.blocks[hdr2].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Ref(Local(2), true)),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(BinOp::Div, Operand::Copy(Local(0)), Operand::Copy(Local(0))),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
        ]);
        lbody2.blocks[hdr2].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr2)],
            ex2,
        ));
        lbody2.blocks[ex2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        Licm::run(&mut lbody2);

        // 3. GVN with mut_ref_taken + Call + StorageLive/Dead + ZoneExit
        let mut gbody = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        for i in 0..6 {
            gbody.locals.push(LocalData {
                name: format!("g{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let ge = gbody.entry;
        gbody.blocks[ge].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(5)),
                ),
            ),
            Instruction::Call(
                Some(Local(3)),
                "mutate".into(),
                vec![Operand::Copy(Local(1))],
            ),
            Instruction::StorageLive(Local(2)),
            Instruction::StorageDead(Local(2)),
            Instruction::ZoneExit("z".into()),
        ]);
        gbody.blocks[ge].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
        Gvn::run(&mut gbody);

        // 4. CopyPropagation with Phi rewrite + loop check + out-of-bounds local
        let mut cbody = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        for i in 0..4 {
            cbody.locals.push(LocalData {
                name: format!("c{i}"),
                ty: Type::Prim(PrimType::I32),
            });
        }
        let ce = cbody.entry;
        let cb1 = cbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let cb2 = cbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        cbody.blocks.add_edge(ce, cb1, ControlFlow::Unconditional);
        cbody.blocks.add_edge(cb1, cb2, ControlFlow::Unconditional);
        cbody.blocks[ce].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(Local(99), Rvalue::Use(Operand::Copy(Local(0)))),
        ]);
        cbody.blocks[ce].terminator = Some(Terminator::Goto(cb1));
        cbody.blocks[cb1]
            .instructions
            .push(Instruction::Phi(Local(2), vec![(ce, Local(1))]));
        cbody.blocks[cb1].terminator = Some(Terminator::Goto(cb2));
        cbody.blocks[cb2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
        Sroa::run(&mut cbody);

        // 5. InlinePass with Assert, ZoneEnter, ZoneExit, StorageDead, Phi
        let mut callee = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        callee.locals.push(LocalData {
            name: "p".into(),
            ty: Type::Prim(PrimType::I32),
        });
        callee.locals.push(LocalData {
            name: "t".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let c_ent = callee.entry;
        callee.blocks[c_ent].instructions.extend([
            Instruction::ZoneEnter("z".into()),
            Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
            Instruction::StorageDead(Local(1)),
            Instruction::Phi(Local(1), vec![]),
            Instruction::ZoneExit("z".into()),
        ]);
        callee.blocks[c_ent].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let mut caller = MirBody::new();
        caller.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let cr_ent = caller.entry;
        caller.blocks[cr_ent].instructions.push(Instruction::Call(
            Some(Local(0)),
            "callee_full".into(),
            vec![Operand::Constant(Constant::Int(7))],
        ));
        caller.blocks[cr_ent].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let mut bodies = vec![
            ("callee_full".to_string(), callee),
            ("caller_full".to_string(), caller),
        ];
        let _ = Inline::run_module(&mut bodies);

        // 6. TCO with empty entry block -> Goto(hdr) + Phi header (skipped) and non-Phi header (transformed)
        let mut tco_phi = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        tco_phi.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(PrimType::I32),
        });
        tco_phi.locals.push(LocalData {
            name: "res".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let te = tco_phi.entry;
        let th = tco_phi.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        tco_phi.blocks.add_edge(te, th, ControlFlow::Unconditional);
        tco_phi.blocks[te].terminator = Some(Terminator::Goto(th));
        tco_phi.blocks[th].instructions.extend([
            Instruction::Phi(Local(1), vec![(te, Local(0))]),
            Instruction::Call(
                Some(Local(1)),
                "rec_phi".into(),
                vec![Operand::Copy(Local(0))],
            ),
        ]);
        tco_phi.blocks[th].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let _ = Tco::run_for_name(&mut tco_phi, "rec_phi");

        let mut tco_ok = {
            let mut _b = MirBody::new();
            _b.arg_count = 1;
            _b
        };
        tco_ok.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(PrimType::I32),
        });
        tco_ok.locals.push(LocalData {
            name: "res".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let te2 = tco_ok.entry;
        let th2 = tco_ok.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        tco_ok.blocks.add_edge(te2, th2, ControlFlow::Unconditional);
        tco_ok.blocks[te2].terminator = Some(Terminator::Goto(th2));
        tco_ok.blocks[th2].instructions.push(Instruction::Call(
            Some(Local(1)),
            "rec_ok".into(),
            vec![Operand::Copy(Local(0))],
        ));
        tco_ok.blocks[th2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let _ = Tco::run_for_name(&mut tco_ok, "rec_ok");
    }

    #[test]
    fn test_v0292_optim_const_switch_phi_prop_cfg_merge_and_module_inline() {
        use crate::{
            BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody,
            Operand, Rvalue, Terminator, UnOp,
        };
        use izel_typeck::type_system::Type;

        // 0. LocalData::is_bool (lib.rs L53-56)
        assert!(LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::Bool)
        }
        .is_bool());
        assert!(!LocalData {
            name: "i".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64)
        }
        .is_bool());

        // 1. Constant-condition SwitchInt folding (optim.rs L272-312)
        //    with pruned successor containing a Phi referencing entry
        let mut sw = MirBody::new();
        sw.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        sw.locals.push(LocalData {
            name: "p".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let b1 = sw.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = sw.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        sw.blocks[sw.entry].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
        sw.blocks[sw.entry].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Bool(true)),
            vec![(1, b1)],
            b2,
        ));
        sw.blocks
            .add_edge(sw.entry, b1, ControlFlow::Conditional(true));
        sw.blocks
            .add_edge(sw.entry, b2, ControlFlow::Conditional(false));
        sw.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        sw.blocks[b2]
            .instructions
            .push(Instruction::Phi(Local(1), vec![(sw.entry, Local(0))]));
        sw.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        ConstFold::run(&mut sw);

        // 2. Phi-aware constant & trivial-copy propagation (optim.rs L378-438)
        let mut pp = MirBody::new();
        pp.arg_count = 1;
        pp.locals.push(LocalData {
            name: "arg0".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 0
        pp.locals.push(LocalData {
            name: "c1".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 1
        pp.locals.push(LocalData {
            name: "c2".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 2
        pp.locals.push(LocalData {
            name: "phi_c".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 3
        pp.locals.push(LocalData {
            name: "phi_v".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 4
        pp.locals.push(LocalData {
            name: "phi_u".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        }); // 5
        let left = pp.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let right = pp.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let merge = pp.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        pp.blocks[pp.entry].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, left)],
            right,
        ));
        pp.blocks
            .add_edge(pp.entry, left, ControlFlow::Conditional(true));
        pp.blocks
            .add_edge(pp.entry, right, ControlFlow::Conditional(false));
        pp.blocks[left].instructions.push(Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        ));
        pp.blocks[left].terminator = Some(Terminator::Goto(merge));
        pp.blocks.add_edge(left, merge, ControlFlow::Unconditional);
        pp.blocks[right].instructions.push(Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        ));
        pp.blocks[right].terminator = Some(Terminator::Goto(merge));
        pp.blocks.add_edge(right, merge, ControlFlow::Unconditional);
        // Phi with identical constants -> folds to Constant(42)
        pp.blocks[merge].instructions.push(Instruction::Phi(
            Local(3),
            vec![(left, Local(1)), (right, Local(2))],
        ));
        // Phi with self-ref + dominating arg0 -> folds to Copy(Local(0))
        pp.blocks[merge].instructions.push(Instruction::Phi(
            Local(4),
            vec![(left, Local(0)), (merge, Local(4))],
        ));
        // Phi using Local(3) in same block -> exercises phi_uses_in_block
        pp.blocks[merge].instructions.push(Instruction::Phi(
            Local(5),
            vec![(left, Local(3)), (right, Local(4))],
        ));
        pp.blocks[merge].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(5)))));
        ConstFold::run(&mut pp);

        // 3. CfgCleanup block merge with outgoing edge & Phi pred rewrite (optim.rs L1185-1225)
        let mut cfg = MirBody::new();
        cfg.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        cfg.locals.push(LocalData {
            name: "y".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let mid = cfg.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let end = cfg.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        cfg.blocks[cfg.entry].terminator = Some(Terminator::Goto(mid));
        cfg.blocks
            .add_edge(cfg.entry, mid, ControlFlow::Unconditional);
        cfg.blocks[mid].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(9))),
        ));
        cfg.blocks[mid].terminator = Some(Terminator::Goto(end));
        cfg.blocks.add_edge(mid, end, ControlFlow::Unconditional);
        cfg.blocks[end]
            .instructions
            .push(Instruction::Phi(Local(1), vec![(mid, Local(0))]));
        cfg.blocks[end].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        Inline::run(&mut cfg);

        // 4. Inline::run_module covering all remapped instructions (optim.rs L1230-1350)
        // Small callee A (6 instructions): Use, Binary, Unary, Ref, Call, Assert
        let mut callee_a = MirBody::new();
        callee_a.arg_count = 1;
        callee_a.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee_a.locals.push(LocalData {
            name: "b".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee_a.locals.push(LocalData {
            name: "c".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee_a.blocks[callee_a.entry].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Move(Local(1)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(Local(1), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(2)))),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
            Instruction::Call(
                Some(Local(1)),
                "ext_fn".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
        ]);
        callee_a.blocks[callee_a.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        // Small callee B (4 instructions): ZoneEnter, StorageLive, StorageDead, ZoneExit
        let mut callee_b = MirBody::new();
        callee_b.arg_count = 1;
        callee_b.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        callee_b.blocks[callee_b.entry].instructions.extend([
            Instruction::ZoneEnter("z".into()),
            Instruction::StorageLive(Local(0)),
            Instruction::StorageDead(Local(0)),
            Instruction::ZoneExit("z".into()),
        ]);
        callee_b.blocks[callee_b.entry].terminator =
            Some(Terminator::Return(Some(Operand::Move(Local(0)))));

        let mut caller = MirBody::new();
        caller.arg_count = 1;
        caller.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        caller.locals.push(LocalData {
            name: "r1".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        caller.locals.push(LocalData {
            name: "r2".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        caller.blocks[caller.entry].instructions.extend([
            Instruction::Call(
                Some(Local(1)),
                "callee_a".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(2)),
                "callee_b".into(),
                vec![Operand::Copy(Local(1))],
            ),
        ]);
        caller.blocks[caller.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(2)))));

        let mut bodies = vec![
            ("callee_a".into(), callee_a),
            ("callee_b".into(), callee_b),
            ("caller".into(), caller),
        ];
        let _ = Inline::run_module(&mut bodies);
    }

    #[test]
    fn test_v0292_optim_near_100_all_remaining_branches() {
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let bool_ty = Type::Prim(PrimType::Bool);
        let str_ty = Type::Prim(PrimType::Str);

        // 1. ConstFold: Unary Not on Int, Bool Eq/Ne, SwitchInt on Int (pos & neg) with Phi pruning,
        //    and Phi-aware const/copy propagation (Int/Bool/Str, mismatched types, arg, non-const copy, Ref, StorageLive).
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            b.locals.push(LocalData {
                name: "arg0".into(),
                ty: i64_ty.clone(),
            }); // 0
            b.locals.push(LocalData {
                name: "int_not".into(),
                ty: i64_ty.clone(),
            }); // 1
            b.locals.push(LocalData {
                name: "beq".into(),
                ty: bool_ty.clone(),
            }); // 2
            b.locals.push(LocalData {
                name: "bne".into(),
                ty: bool_ty.clone(),
            }); // 3
            b.locals.push(LocalData {
                name: "c_i1".into(),
                ty: i64_ty.clone(),
            }); // 4
            b.locals.push(LocalData {
                name: "c_i2".into(),
                ty: i64_ty.clone(),
            }); // 5
            b.locals.push(LocalData {
                name: "c_b1".into(),
                ty: bool_ty.clone(),
            }); // 6
            b.locals.push(LocalData {
                name: "c_b2".into(),
                ty: bool_ty.clone(),
            }); // 7
            b.locals.push(LocalData {
                name: "c_s1".into(),
                ty: str_ty.clone(),
            }); // 8
            b.locals.push(LocalData {
                name: "c_s2".into(),
                ty: str_ty.clone(),
            }); // 9
            b.locals.push(LocalData {
                name: "c_diff".into(),
                ty: i64_ty.clone(),
            }); // 10
            b.locals.push(LocalData {
                name: "ref_dst".into(),
                ty: i64_ty.clone(),
            }); // 11
            b.locals.push(LocalData {
                name: "phi_i".into(),
                ty: i64_ty.clone(),
            }); // 12
            b.locals.push(LocalData {
                name: "phi_b".into(),
                ty: bool_ty.clone(),
            }); // 13
            b.locals.push(LocalData {
                name: "phi_s".into(),
                ty: str_ty.clone(),
            }); // 14
            b.locals.push(LocalData {
                name: "phi_diff".into(),
                ty: i64_ty.clone(),
            }); // 15
            b.locals.push(LocalData {
                name: "phi_copy".into(),
                ty: i64_ty.clone(),
            }); // 16
            b.locals.push(LocalData {
                name: "phi_mism".into(),
                ty: bool_ty.clone(),
            }); // 17
            b.locals.push(LocalData {
                name: "phi_pruned".into(),
                ty: i64_ty.clone(),
            }); // 18

            let bb0 = b.entry;
            let bb_chosen = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_pruned = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_neg = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });

            b.blocks[bb0].instructions.extend([
                Instruction::StorageLive(Local(1)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Int(5))),
                ),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Binary(
                        BinOp::Eq,
                        Operand::Constant(Constant::Bool(true)),
                        Operand::Constant(Constant::Bool(false)),
                    ),
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Ne,
                        Operand::Constant(Constant::Bool(true)),
                        Operand::Constant(Constant::Bool(false)),
                    ),
                ),
                Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(Local(5), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(
                    Local(6),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(
                    Local(7),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(
                    Local(8),
                    Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
                ),
                Instruction::Assign(
                    Local(9),
                    Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
                ),
                Instruction::Assign(Local(10), Rvalue::Use(Operand::Constant(Constant::Int(99)))),
                Instruction::Assign(Local(11), Rvalue::Ref(Local(1), false)),
            ]);
            b.blocks[bb0].terminator = Some(Terminator::SwitchInt(
                Operand::Constant(Constant::Int(1)),
                vec![(1, bb_chosen)],
                bb_pruned,
            ));
            b.blocks
                .add_edge(bb0, bb_chosen, ControlFlow::Conditional(true));
            b.blocks
                .add_edge(bb0, bb_pruned, ControlFlow::Conditional(false));

            b.blocks[bb_pruned]
                .instructions
                .push(Instruction::Phi(Local(18), vec![(bb0, Local(4))]));
            b.blocks[bb_pruned].terminator = Some(Terminator::Return(None));

            b.blocks[bb_chosen].instructions.extend([
                Instruction::Phi(Local(12), vec![(bb0, Local(4)), (bb_chosen, Local(5))]),
                Instruction::Phi(Local(13), vec![(bb0, Local(6)), (bb_chosen, Local(7))]),
                Instruction::Phi(Local(14), vec![(bb0, Local(8)), (bb_chosen, Local(9))]),
                Instruction::Phi(Local(15), vec![(bb0, Local(4)), (bb_chosen, Local(10))]),
                Instruction::Phi(Local(16), vec![(bb0, Local(0)), (bb_chosen, Local(0))]),
                Instruction::Phi(Local(17), vec![(bb0, Local(4)), (bb_chosen, Local(5))]), // mismatched ty
            ]);
            b.blocks[bb_chosen].terminator = Some(Terminator::Goto(bb_neg));
            b.blocks
                .add_edge(bb_chosen, bb_neg, ControlFlow::Unconditional);

            // Negative constant SwitchInt -> discr is None
            b.blocks[bb_neg].terminator = Some(Terminator::SwitchInt(
                Operand::Constant(Constant::Int(-1)),
                vec![(0, bb_chosen)],
                bb_pruned,
            ));
            b.blocks
                .add_edge(bb_neg, bb_chosen, ControlFlow::Conditional(true));
            b.blocks
                .add_edge(bb_neg, bb_pruned, ControlFlow::Conditional(false));

            assert!(ConstFold::run_changed(&mut b));
        }

        // 2. DeadCodeElim: unreachable block with edge to live successor containing Phi
        {
            let mut b = MirBody::new();
            b.locals.push(LocalData {
                name: "x".into(),
                ty: i64_ty.clone(),
            });
            let bb0 = b.entry;
            let bb_dead = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b.blocks[bb0]
                .instructions
                .push(Instruction::Phi(Local(0), vec![(bb_dead, Local(0))]));
            b.blocks[bb0].terminator = Some(Terminator::Return(None));
            b.blocks[bb_dead].terminator = Some(Terminator::Goto(bb0));
            b.blocks.add_edge(bb_dead, bb0, ControlFlow::Unconditional);
            assert!(Dce::run_changed(&mut b));
        }

        // 3. LICM: non-Goto preheader (SwitchInt), mut_ref_taken, Div by 0, StorageLive/Assert in loop
        {
            let mut b = MirBody::new();
            b.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            }); // 0
            b.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            }); // 1
            b.locals.push(LocalData {
                name: "d".into(),
                ty: i64_ty.clone(),
            }); // 2
            let bb0 = b.entry;
            let bb_hdr = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_exit = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b.blocks[bb0].terminator = Some(Terminator::SwitchInt(
                Operand::Constant(Constant::Bool(true)),
                vec![(1, bb_hdr)],
                bb_exit,
            ));
            b.blocks
                .add_edge(bb0, bb_hdr, ControlFlow::Conditional(true));
            b.blocks
                .add_edge(bb0, bb_exit, ControlFlow::Conditional(false));
            b.blocks[bb_hdr].terminator = Some(Terminator::Goto(bb_hdr));
            b.blocks
                .add_edge(bb_hdr, bb_hdr, ControlFlow::Unconditional);
            b.blocks[bb_exit].terminator = Some(Terminator::Return(None));
            Licm::run(&mut b); // hits non-Goto preheader continue (L727)

            // Now with Goto preheader + mut ref + Div by 0 + StorageLive
            let mut b2 = MirBody::new();
            b2.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            }); // 0
            b2.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            }); // 1
            b2.locals.push(LocalData {
                name: "d".into(),
                ty: i64_ty.clone(),
            }); // 2
            let p0 = b2.entry;
            let hdr = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b2.blocks[p0].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(10))),
            ));
            b2.blocks[p0].terminator = Some(Terminator::Goto(hdr));
            b2.blocks.add_edge(p0, hdr, ControlFlow::Unconditional);
            b2.blocks[hdr].instructions.extend([
                Instruction::StorageLive(Local(1)),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
            ]);
            b2.blocks[hdr].terminator = Some(Terminator::Goto(hdr));
            b2.blocks.add_edge(hdr, hdr, ControlFlow::Unconditional);
            Licm::run(&mut b2);
        }

        // 4. GVN: Move, Bool, Str, Float, Unary, Ref(false), Ref(true), duplicate expr, self-use, Phi, StorageLive, ZoneExit, Assert
        {
            let mut b = MirBody::new();
            for i in 0..10 {
                b.locals.push(LocalData {
                    name: format!("v{i}"),
                    ty: i64_ty.clone(),
                });
            }
            let bb0 = b.entry;
            b.blocks[bb0].instructions.extend([
                Instruction::Assign(Local(1), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(0)))),
                Instruction::Assign(Local(2), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(0)))), // dup -> Copy(1)
                Instruction::Assign(Local(3), Rvalue::Ref(Local(0), false)),
                Instruction::Assign(Local(4), Rvalue::Ref(Local(0), false)), // dup -> Copy(3)
                Instruction::Assign(Local(5), Rvalue::Ref(Local(0), true)),  // mut ref -> None
                Instruction::Assign(
                    Local(6),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Move(Local(1)),
                        Operand::Constant(Constant::Float(1.0)),
                    ),
                ),
                Instruction::Assign(
                    Local(7),
                    Rvalue::Binary(
                        BinOp::Eq,
                        Operand::Constant(Constant::Bool(true)),
                        Operand::Constant(Constant::Str("x".into())),
                    ),
                ),
                Instruction::Assign(
                    Local(8),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(8)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ), // self-use
                Instruction::Phi(Local(9), vec![(bb0, Local(1))]),
                Instruction::StorageLive(Local(1)),
                Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
                Instruction::ZoneExit("z0".into()),
            ]);
            b.blocks[bb0].terminator = Some(Terminator::Return(None));
            assert!(Gvn::run_changed(&mut b));
        }

        // 5. CopyProp: loop detection (Goto & SwitchInt), Ref, Binary, Unary, Call, Assert, Phi, Return(Some), SwitchInt
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            for i in 0..8 {
                b.locals.push(LocalData {
                    name: format!("c{i}"),
                    ty: i64_ty.clone(),
                });
            }
            let bb0 = b.entry;
            let bb1 = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b.blocks[bb0].instructions.extend([
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))), // copy_map: 1 -> 0
                Instruction::Assign(Local(2), Rvalue::Ref(Local(3), false)),
                Instruction::Assign(
                    Local(4),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(1)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
                Instruction::Assign(Local(5), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(1)))),
                Instruction::Call(Some(Local(6)), "f".into(), vec![Operand::Copy(Local(1))]),
                Instruction::Assert(Operand::Copy(Local(1)), "m".into()),
                Instruction::Phi(Local(7), vec![(bb0, Local(1))]),
                Instruction::StorageLive(Local(1)),
            ]);
            b.blocks[bb0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(1)),
                vec![(1, bb1)],
                bb1,
            ));
            b.blocks.add_edge(bb0, bb1, ControlFlow::Conditional(true));
            b.blocks[bb1].terminator = Some(Terminator::Goto(bb0));
            b.blocks.add_edge(bb1, bb0, ControlFlow::Unconditional);
            assert!(Sroa::run_changed(&mut b));
        }

        // 6. ZoneElim: Phi, Assert, consecutive ZoneEnter+ZoneExit, dead StorageLive/StorageDead
        {
            let mut b = MirBody::new();
            b.locals.push(LocalData {
                name: "used".into(),
                ty: i64_ty.clone(),
            });
            b.locals.push(LocalData {
                name: "dead".into(),
                ty: i64_ty.clone(),
            });
            let bb0 = b.entry;
            b.blocks[bb0].instructions.extend([
                Instruction::Phi(Local(0), vec![(bb0, Local(0))]),
                Instruction::Assert(Operand::Copy(Local(0)), "ok".into()),
                Instruction::ZoneEnter("z7".into()),
                Instruction::ZoneExit("z7".into()),
                Instruction::StorageLive(Local(1)),
                Instruction::StorageDead(Local(1)),
            ]);
            b.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            assert!(Escape::run_changed(&mut b));
        }

        // 7. Inline::run (CFG merge): dst == src, empty dst (None term), Phi pred rewrite
        {
            let mut b = MirBody::new();
            b.locals.push(LocalData {
                name: "x".into(),
                ty: i64_ty.clone(),
            });
            let bb0 = b.entry;
            let bb_mid = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_phi = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_empty = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let bb_self = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });

            b.blocks[bb0].terminator = Some(Terminator::Goto(bb_mid));
            b.blocks.add_edge(bb0, bb_mid, ControlFlow::Unconditional);

            b.blocks[bb_mid].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            ));
            b.blocks[bb_mid].terminator = Some(Terminator::Goto(bb_phi));
            b.blocks
                .add_edge(bb_mid, bb_phi, ControlFlow::Unconditional);

            b.blocks[bb_phi]
                .instructions
                .push(Instruction::Phi(Local(0), vec![(bb_mid, Local(0))]));
            b.blocks[bb_phi].terminator = Some(Terminator::Goto(bb_empty));
            b.blocks
                .add_edge(bb_phi, bb_empty, ControlFlow::Unconditional);

            // bb_empty has no instrs and no terminator -> L1194
            b.blocks[bb_self].terminator = Some(Terminator::Goto(bb_self)); // dst == src -> L1175
            b.blocks
                .add_edge(bb_self, bb_self, ControlFlow::Unconditional);

            assert!(Inline::run_changed(&mut b));
        }

        // 8. Inline::run_module: empty small_bodies, callee with Phi & Return(None), unknown callee
        {
            let mut empty_bodies: Vec<(String, MirBody)> = vec![];
            assert!(!Inline::run_module(&mut empty_bodies));

            let mut callee = MirBody::new();
            callee.locals.push(LocalData {
                name: "p".into(),
                ty: i64_ty.clone(),
            });
            let ce = callee.entry;
            callee.blocks[ce]
                .instructions
                .push(Instruction::Phi(Local(0), vec![]));
            callee.blocks[ce].terminator = Some(Terminator::Return(None));

            let mut caller = MirBody::new();
            let cr = caller.entry;
            caller.blocks[cr].instructions.extend([
                Instruction::Call(None, "tiny_void".into(), vec![]),
                Instruction::Call(None, "unknown_fn".into(), vec![]),
            ]);
            caller.blocks[cr].terminator = Some(Terminator::Return(None));

            let mut bodies = vec![("tiny_void".into(), callee), ("caller".into(), caller)];
            let _ = Inline::run_module(&mut bodies);
        }

        // 9. Tco: Goto -> empty Return block, and run_self_tail_call non-call / wrong-callee / non-empty entry / SwitchInt entry
        {
            let mut b = MirBody::new();
            let bb0 = b.entry;
            let bb_ret = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b.blocks[bb0].terminator = Some(Terminator::Goto(bb_ret));
            b.blocks.add_edge(bb0, bb_ret, ControlFlow::Unconditional);
            b.blocks[bb_ret].terminator = Some(Terminator::Return(None));
            assert!(Tco::run_changed(&mut b));

            // Self tail call with non-empty entry block (L1420, L1460) + non-call block (L1407) + wrong callee block (L1411)
            let mut b2 = MirBody::new();
            b2.arg_count = 1;
            b2.locals.push(LocalData {
                name: "n".into(),
                ty: i64_ty.clone(),
            });
            b2.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            let e = b2.entry;
            let b_noncall = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_wrong = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b_tail = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b2.blocks[e]
                .instructions
                .push(Instruction::StorageLive(Local(1)));
            b2.blocks[e].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(0, b_noncall), (1, b_wrong)],
                b_tail,
            ));
            b2.blocks[b_noncall]
                .instructions
                .push(Instruction::StorageDead(Local(1)));
            b2.blocks[b_noncall].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            b2.blocks[b_wrong].instructions.push(Instruction::Call(
                Some(Local(1)),
                "other".into(),
                vec![Operand::Copy(Local(0))],
            ));
            b2.blocks[b_wrong].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            b2.blocks[b_tail].instructions.push(Instruction::Call(
                Some(Local(1)),
                "rec_fn".into(),
                vec![Operand::Copy(Local(0))],
            ));
            b2.blocks[b_tail].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            assert!(Tco::run_for_name(&mut b2, "rec_fn"));

            // Empty entry block with SwitchInt terminator (L1417, L1457)
            let mut b3 = MirBody::new();
            b3.arg_count = 1;
            b3.locals.push(LocalData {
                name: "n".into(),
                ty: i64_ty.clone(),
            });
            b3.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            let e3 = b3.entry;
            let t3 = b3.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b3.blocks[e3].terminator =
                Some(Terminator::SwitchInt(Operand::Copy(Local(0)), vec![], t3));
            b3.blocks[t3].instructions.push(Instruction::Call(
                Some(Local(1)),
                "rec2".into(),
                vec![Operand::Copy(Local(0))],
            ));
            b3.blocks[t3].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            assert!(Tco::run_for_name(&mut b3, "rec2"));
        }
    }

    #[test]
    fn test_v0292_mir_optim_licm_gvn_copyprop_and_phi_edges() {
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let f64_ty = Type::Prim(PrimType::F64);

        // 1. LICM: SwitchInt preheader (L727), mut_ref_taken (L737), Call(None) (L749, L779), Div by 0 (L767)
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            body.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "d".into(),
                ty: i64_ty.clone(),
            });
            let e = body.entry;
            let hdr = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let exit = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[e].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, hdr)],
                exit,
            ));
            body.blocks.add_edge(e, hdr, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(e, exit, ControlFlow::Conditional(false));
            body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, hdr)],
                exit,
            ));
            body.blocks
                .add_edge(hdr, hdr, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(hdr, exit, ControlFlow::Conditional(false));
            body.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            Licm::run(&mut body);

            let mut b2 = MirBody::new();
            b2.arg_count = 1;
            for n in ["a", "refm", "div0"] {
                b2.locals.push(LocalData {
                    name: n.into(),
                    ty: i64_ty.clone(),
                });
            }
            let e2 = b2.entry;
            let h2 = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let x2 = b2.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            b2.blocks[e2].terminator = Some(Terminator::Goto(h2));
            b2.blocks.add_edge(e2, h2, ControlFlow::Unconditional);
            b2.blocks[h2].instructions.extend([
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)),
                Instruction::Call(None, "side_eff".into(), vec![]),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
            ]);
            b2.blocks[h2].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, h2)],
                x2,
            ));
            b2.blocks.add_edge(h2, h2, ControlFlow::Conditional(true));
            b2.blocks.add_edge(h2, x2, ControlFlow::Conditional(false));
            b2.blocks[x2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
            Licm::run(&mut b2);
        }

        // 2. GVN: Float constant operand (L820) + Sroa multi-block acyclic Goto/Return reachability (L978..997)
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            body.locals.push(LocalData {
                name: "x".into(),
                ty: f64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "y".into(),
                ty: f64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "z".into(),
                ty: i64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "w".into(),
                ty: i64_ty.clone(),
            });
            let e = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[e].instructions.extend([
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Float(1.5)),
                    ),
                ),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(2)))),
            ]);
            body.blocks[e].terminator = Some(Terminator::Goto(b1));
            body.blocks.add_edge(e, b1, ControlFlow::Unconditional);
            body.blocks[b1].instructions.push(Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Int(8))),
            ));
            body.blocks[b1].terminator = Some(Terminator::Goto(b2));
            body.blocks.add_edge(b1, b2, ControlFlow::Unconditional);
            body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
            Gvn::run(&mut body);
            Sroa::run(&mut body);
        }

        // 3. ConstFold Phi simplification where dst is NOT single-def SSA (L396)
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            body.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "v".into(),
                ty: i64_ty.clone(),
            });
            let e = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[e].instructions.push(Instruction::Assign(
                Local(1),
                Rvalue::Use(Operand::Copy(Local(0))),
            ));
            body.blocks[e].terminator = Some(Terminator::Goto(b1));
            body.blocks.add_edge(e, b1, ControlFlow::Unconditional);
            body.blocks[b1].instructions.push(Instruction::Phi(
                Local(1),
                vec![(e, Local(0)), (b1, Local(0))],
            ));
            body.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            ConstFold::run(&mut body);
        }
    }

    #[test]
    fn test_v0301_optim_all_remaining_branches() {
        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let bool_ty = Type::Prim(PrimType::Bool);

        // 1. ConstFold: Shl/Shr out-of-range (<0 and >=64), SwitchInt Bool(false), Float const,
        //    arg const def, same_exact_const mismatch (Int vs Bool), ref_taken on phi dst & first, oob dst_ty
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            for (name, ty) in [
                ("arg0", i64_ty.clone()),
                ("shl_neg", i64_ty.clone()),
                ("shl_big", i64_ty.clone()),
                ("shr_neg", i64_ty.clone()),
                ("shr_big", i64_ty.clone()),
                ("flt", Type::Prim(PrimType::F64)),
                ("c_int", i64_ty.clone()),
                ("c_bool", bool_ty.clone()),
                ("phi_mis", i64_ty.clone()),
                ("phi_ref", i64_ty.clone()),
                ("ptr", i64_ty.clone()),
            ] {
                body.locals.push(LocalData {
                    name: name.into(),
                    ty,
                });
            }
            let e = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks.add_edge(e, b1, ControlFlow::Conditional(true));
            body.blocks.add_edge(e, b2, ControlFlow::Conditional(false));
            body.blocks.add_edge(b1, b2, ControlFlow::Unconditional);
            body.blocks[e].instructions.extend([
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Constant(Constant::Int(1)),
                        Operand::Constant(Constant::Int(-1)),
                    ),
                ),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Constant(Constant::Int(1)),
                        Operand::Constant(Constant::Int(64)),
                    ),
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Shr,
                        Operand::Constant(Constant::Int(8)),
                        Operand::Constant(Constant::Int(-1)),
                    ),
                ),
                Instruction::Assign(
                    Local(4),
                    Rvalue::Binary(
                        BinOp::Shr,
                        Operand::Constant(Constant::Int(8)),
                        Operand::Constant(Constant::Int(64)),
                    ),
                ),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
                ),
                Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(
                    Local(7),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(Local(10), Rvalue::Ref(Local(9), true)),
                Instruction::Assign(Local(10), Rvalue::Ref(Local(6), false)),
            ]);
            body.blocks[e].terminator = Some(Terminator::SwitchInt(
                Operand::Constant(Constant::Bool(false)),
                vec![(1, b1)],
                b2,
            ));
            body.blocks[b1].terminator = Some(Terminator::Goto(b2));
            body.blocks[b2].instructions.extend([
                // same_exact_const mismatch (c_int vs c_bool) + type mismatch
                Instruction::Phi(Local(8), vec![(e, Local(6)), (b1, Local(7))]),
                // ref_taken contains dst (Local(9))
                Instruction::Phi(Local(9), vec![(e, Local(6)), (b1, Local(6))]),
                // dst_ty.is_none() (Local(999))
                Instruction::Phi(Local(999), vec![(e, Local(6))]),
            ]);
            body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(8)))));
            ConstFold::run(&mut body);

            // Also hit same_exact_const(Int, Bool) with matching local types (both i64_ty)
            let mut body2 = MirBody::new();
            for name in ["c1", "c2", "p"] {
                body2.locals.push(LocalData {
                    name: name.into(),
                    ty: i64_ty.clone(),
                });
            }
            let e2 = body2.entry;
            body2.blocks[e2].instructions.extend([
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Phi(Local(2), vec![(e2, Local(0)), (e2, Local(1))]),
            ]);
            body2.blocks[e2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
            ConstFold::run(&mut body2);
        }

        // 2. DCE (Div by 0 and -1, dead_succs with non-Phi), LICM (mut ref + Div by 0/-1 in loop),
        //    GVN (mut_ref_taken + key_uses_local invalidation), CopyProp (arg, self-copy, ref_taken, phi non-mapped)
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            for name in ["arg0", "x", "y", "z", "r", "d0", "dm1", "k"] {
                body.locals.push(LocalData {
                    name: name.into(),
                    ty: i64_ty.clone(),
                });
            }
            let e = body.entry;
            let hdr = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let dead = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let exit = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks.add_edge(e, hdr, ControlFlow::Unconditional);
            body.blocks
                .add_edge(hdr, hdr, ControlFlow::Conditional(true));
            body.blocks
                .add_edge(hdr, exit, ControlFlow::Conditional(false));
            body.blocks.add_edge(dead, exit, ControlFlow::Unconditional);

            body.blocks[e].instructions.extend([
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Copy(Local(0)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(10)))),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
                Instruction::Assign(Local(4), Rvalue::Ref(Local(2), true)),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(BinOp::Add, Operand::Copy(Local(1)), Operand::Copy(Local(2))),
                ),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(20)))),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Copy(Local(1)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
                Instruction::Assign(
                    Local(6),
                    Rvalue::Binary(
                        BinOp::Rem,
                        Operand::Copy(Local(1)),
                        Operand::Constant(Constant::Int(-1)),
                    ),
                ),
                Instruction::Call(Some(Local(2)), "clobber".into(), vec![]),
            ]);
            body.blocks[e].terminator = Some(Terminator::Goto(hdr));

            body.blocks[hdr].instructions.extend([
                Instruction::Assign(
                    Local(7),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
                Instruction::Assign(
                    Local(7),
                    Rvalue::Binary(
                        BinOp::Rem,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(-1)),
                    ),
                ),
                Instruction::Assign(Local(4), Rvalue::Ref(Local(7), true)),
            ]);
            body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, hdr)],
                exit,
            ));

            // Dead block with non-Phi instruction pointing to exit
            body.blocks[dead].instructions.push(Instruction::Assign(
                Local(3),
                Rvalue::Use(Operand::Constant(Constant::Int(99))),
            ));
            body.blocks[dead].terminator = Some(Terminator::Goto(exit));

            body.blocks[exit].instructions.extend([
                Instruction::Phi(Local(3), vec![(hdr, Local(1)), (dead, Local(2))]),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(3)))),
            ]);
            body.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

            Licm::run(&mut body);
            Gvn::run(&mut body);
            Sroa::run(&mut body);
            Dce::run(&mut body);
        }

        // 3. SimplifyCfg edge branches: self-loop (dst == src), goto entry (dst == body.entry),
        //    non-empty target block, phi with other pred, and entry with >6 instructions
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "x".into(),
                ty: i64_ty.clone(),
            });
            let e = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks.add_edge(e, b1, ControlFlow::Unconditional);
            body.blocks.add_edge(b1, e, ControlFlow::Unconditional);
            body.blocks.add_edge(b2, b2, ControlFlow::Unconditional);
            for i in 0..7 {
                body.blocks[e].instructions.push(Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Int(i))),
                ));
            }
            body.blocks[e].terminator = Some(Terminator::Goto(b1));
            body.blocks[b1].terminator = Some(Terminator::Goto(e));
            body.blocks[b2].terminator = Some(Terminator::Goto(b2));
            Inline::run(&mut body);
        }

        // 4. TailCallOpt & SelfRecursionUnroll negative branches:
        //    - non-self call, mismatched call_dest != ret_l, wrong arg count, arg_count == 0,
        //      block_count > 12, self_calls > 3
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            body.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            body.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            let e = body.entry;
            body.blocks[e].instructions.push(Instruction::Call(
                Some(Local(1)),
                "other_fn".into(),
                vec![Operand::Copy(Local(0))],
            ));
            body.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            Tco::run(&mut body);
            let _ = SelfRecInline::run_for_name(&mut body, "self_fn");

            // Wrong arg count in self call
            let mut body2 = MirBody::new();
            body2.arg_count = 2;
            body2.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            body2.locals.push(LocalData {
                name: "b".into(),
                ty: i64_ty.clone(),
            });
            body2.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            let e2 = body2.entry;
            body2.blocks[e2].instructions.push(Instruction::Call(
                Some(Local(2)),
                "self_fn".into(),
                vec![Operand::Copy(Local(0))],
            ));
            body2.blocks[e2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
            Tco::run(&mut body2);
            let _ = SelfRecInline::run_for_name(&mut body2, "self_fn");

            // arg_count == 0
            let mut body3 = MirBody::new();
            body3.arg_count = 0;
            body3.blocks[body3.entry].terminator = Some(Terminator::Return(None));
            let _ = SelfRecInline::run_for_name(&mut body3, "self_fn");

            // >3 self_calls
            let mut body4 = MirBody::new();
            body4.arg_count = 1;
            body4.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            body4.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty.clone(),
            });
            let e4 = body4.entry;
            for _ in 0..4 {
                body4.blocks[e4].instructions.push(Instruction::Call(
                    Some(Local(1)),
                    "self_fn".into(),
                    vec![Operand::Copy(Local(0))],
                ));
            }
            body4.blocks[e4].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            let _ = SelfRecInline::run_for_name(&mut body4, "self_fn");

            // >12 blocks
            let mut body5 = MirBody::new();
            body5.arg_count = 1;
            body5.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty.clone(),
            });
            for _ in 0..13 {
                body5.blocks.add_node(BasicBlock {
                    instructions: vec![],
                    terminator: Some(Terminator::Return(None)),
                });
            }
            let _ = SelfRecInline::run_for_name(&mut body5, "self_fn");
        }
    }
    #[test]
    fn optim_edge_branches_trap_fusion_licm_and_cse() {
        assert!(rvalue_may_trap(
            &Rvalue::Binary(
                BinOp::Div,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(0)),
            ),
            Local(0),
            &[]
        ));
        assert!(rvalue_may_trap(
            &Rvalue::Binary(
                BinOp::Rem,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(-1)),
            ),
            Local(0),
            &[]
        ));
        assert!(!rvalue_may_trap(
            &Rvalue::Binary(
                BinOp::Div,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(2)),
            ),
            Local(0),
            &[]
        ));
        assert!(rvalue_may_trap(
            &Rvalue::Binary(BinOp::Div, Operand::Copy(Local(0)), Operand::Copy(Local(1)),),
            Local(0),
            &[]
        ));
        assert!(!rvalue_may_trap(
            &Rvalue::Use(Operand::Constant(Constant::Int(1))),
            Local(0),
            &[]
        ));

        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let mut body = MirBody::new();
        body.arg_count = 1;
        for i in 0..5 {
            body.locals.push(LocalData {
                name: format!("l{}", i),
                ty: i64_ty.clone(),
            });
        }
        let e = body.entry;
        body.blocks[e].instructions = vec![
            Instruction::Call(
                Some(Local(1)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(2)),
                "not_a_sink".into(),
                vec![Operand::Copy(Local(1))],
            ),
            Instruction::Call(
                Some(Local(3)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(4)),
                "iter_collect".into(),
                vec![Operand::Copy(Local(0)), Operand::Copy(Local(3))],
            ),
        ];
        body.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        PipelineFusion::run(&mut body);

        let mut lbody = MirBody::new();
        lbody.arg_count = 1;
        for i in 0..4 {
            lbody.locals.push(LocalData {
                name: format!("v{}", i),
                ty: i64_ty.clone(),
            });
        }
        let pre = lbody.entry;
        let hdr = lbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(0), true)),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
            ],
            terminator: None,
        });
        let exit = lbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
        });
        lbody.blocks[pre].terminator = Some(Terminator::Goto(hdr));
        lbody.blocks[hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr)],
            exit,
        ));
        lbody.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, exit, ControlFlow::Unconditional);
        Licm::run(&mut lbody);
    }

    #[test]
    fn test_v0302_mir_optim_remaining_branches() {
        // 1) Licm with mutable ref taken inside loop (L742-743, L774) and trapping Div (L769)
        let mut lbody = MirBody::new();
        lbody.arg_count = 1;
        for name in ["n", "x", "r", "d"] {
            lbody.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let pre = lbody.entry;
        let hdr = lbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Constant(Constant::Int(10)),
                        Operand::Copy(Local(0)),
                    ),
                ),
            ],
            terminator: None,
        });
        let exit = lbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        lbody.blocks[pre].terminator = Some(Terminator::Goto(hdr));
        lbody.blocks[hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, hdr)],
            exit,
        ));
        lbody.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, hdr, ControlFlow::Unconditional);
        lbody.blocks.add_edge(hdr, exit, ControlFlow::Unconditional);
        Licm::run(&mut lbody);

        // 2) CopyProp: dst == src (L951), ref_taken dst (L1018), mutated arg (L1012), src not dominating (L1017)
        let mut cbody = MirBody::new();
        cbody.arg_count = 1;
        for name in ["arg", "a", "b", "r"] {
            cbody.locals.push(LocalData {
                name: name.into(),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let ce = cbody.entry;
        let cb2 = cbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(1)))),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(0)))),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        cbody.blocks[ce].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Assign(Local(3), Rvalue::Ref(Local(2), false)),
        ];
        cbody.blocks[ce].terminator = Some(Terminator::Goto(cb2));
        cbody.blocks.add_edge(ce, cb2, ControlFlow::Unconditional);
        Sroa::run(&mut cbody);

        // 3) BlockMerge: Goto(entry) (L1169), empty terminator-less dst (L1188)
        let mut mbody = MirBody::new();
        mbody.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let me = mbody.entry;
        let empty_dst = mbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let loop_b = mbody.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Goto(me)),
        });
        mbody.blocks[me].terminator = Some(Terminator::Goto(empty_dst));
        mbody
            .blocks
            .add_edge(me, empty_dst, ControlFlow::Unconditional);
        mbody
            .blocks
            .add_edge(loop_b, me, ControlFlow::Unconditional);
        Inline::run(&mut mbody);

        // 4) TailCallElim: wrong callee (L1405)
        let mut tbody = MirBody::new();
        tbody.arg_count = 1;
        tbody.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        tbody.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let te = tbody.entry;
        tbody.blocks[te].instructions = vec![Instruction::Call(
            Some(Local(1)),
            "other_fn".into(),
            vec![Operand::Copy(Local(0))],
        )];
        tbody.blocks[te].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!Tco::run_for_name(&mut tbody, "self_fn"));

        // 5) RecursiveSelfInline: total_instrs > 36 (L1485)
        let mut rbody = MirBody::new();
        rbody.arg_count = 1;
        rbody.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let re = rbody.entry;
        for _ in 0..38 {
            rbody.blocks[re].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            ));
        }
        rbody.blocks[re].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(!SelfRecInline::run_for_name(&mut rbody, "rec"));
    }

    #[test]
    fn test_v0302_mir_optim_unit_100_percent_coverage() {
        use izel_typeck::type_system::Type;

        // 1) ConstFold: all integer widths for trunc, Div, Rem, Shl, Shr (including out-of-range shifts)
        let int_types = [
            Type::Prim(PrimType::I8),
            Type::Prim(PrimType::I16),
            Type::Prim(PrimType::I32),
            Type::Prim(izel_typeck::type_system::PrimType::I64),
            Type::Prim(PrimType::U8),
            Type::Prim(PrimType::U16),
            Type::Prim(PrimType::U32),
            Type::Prim(PrimType::U64),
            Type::Prim(PrimType::U128),
            Type::Prim(PrimType::I128),
            Type::Error,
        ];
        for ty in &int_types {
            let mut b = MirBody::new();
            b.locals.push(LocalData {
                name: "r".into(),
                ty: ty.clone(),
            });
            let e = b.entry;
            for op in [BinOp::Add, BinOp::Div, BinOp::Rem, BinOp::Shl, BinOp::Shr] {
                b.blocks[e].instructions.push(Instruction::Assign(
                    Local(0),
                    Rvalue::Binary(
                        op,
                        Operand::Constant(Constant::Int(12)),
                        Operand::Constant(Constant::Int(2)),
                    ),
                ));
            }
            b.blocks[e].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ));
            b.blocks[e].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Shr,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(200)),
                ),
            ));
            b.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            ConstFold::run(&mut b);
        }

        // ConstFold: SwitchInt with Bool(true/false), Str, Int(-1), and Phi with Bool/Str/mismatch
        let mut cf = MirBody::new();
        cf.locals.push(LocalData {
            name: "b0".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        cf.locals.push(LocalData {
            name: "b1".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        cf.locals.push(LocalData {
            name: "s0".into(),
            ty: Type::Prim(PrimType::Str),
        });
        cf.locals.push(LocalData {
            name: "s1".into(),
            ty: Type::Prim(PrimType::Str),
        });
        cf.locals.push(LocalData {
            name: "f0".into(),
            ty: Type::Prim(PrimType::F64),
        });
        let e = cf.entry;
        let t1 = cf.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
                ),
                Instruction::Assign(
                    Local(4),
                    Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
                ),
            ],
            terminator: None,
        });
        let t2 = cf.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Bool(false))),
                ),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
                ),
            ],
            terminator: None,
        });
        let join = cf.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(Local(1), vec![(t1, Local(0)), (t2, Local(0))]),
                Instruction::Phi(Local(3), vec![(t1, Local(2)), (t2, Local(2))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                -1,
            ))))),
        });
        cf.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Bool(false)),
            vec![(1, t1)],
            t2,
        ));
        cf.blocks[t1].terminator = Some(Terminator::Goto(join));
        cf.blocks[t2].terminator = Some(Terminator::Goto(join));
        cf.blocks.add_edge(e, t1, ControlFlow::Conditional(true));
        cf.blocks.add_edge(e, t2, ControlFlow::Conditional(false));
        cf.blocks.add_edge(t1, join, ControlFlow::Unconditional);
        cf.blocks.add_edge(t2, join, ControlFlow::Unconditional);
        ConstFold::run(&mut cf);

        let mut cf2 = MirBody::new();
        let e2 = cf2.entry;
        let d2 = cf2.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        cf2.blocks[e2].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Str("x".into())),
            vec![],
            d2,
        ));
        cf2.blocks.add_edge(e2, d2, ControlFlow::Unconditional);
        ConstFold::run(&mut cf2);

        // 2) PipelineFusion: L629-636
        let mut pf = MirBody::new();
        for i in 0..5 {
            pf.locals.push(LocalData {
                name: format!("v{i}"),
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            });
        }
        let pe = pf.entry;
        pf.blocks[pe].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Phi(Local(1), vec![(pe, Local(0))]),
            Instruction::Assert(Operand::Copy(Local(1)), "ok".into()),
            Instruction::ZoneEnter("z".into()),
            Instruction::Call(
                Some(Local(2)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(3)),
                "other_fn".into(),
                vec![Operand::Copy(Local(2))],
            ),
            Instruction::Call(
                Some(Local(2)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(4)),
                "iter_fold".into(),
                vec![Operand::Copy(Local(2)), Operand::Copy(Local(2))],
            ),
            Instruction::Call(
                Some(Local(3)),
                "iter_filter".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(4)),
                "iter_sum".into(),
                vec![Operand::Copy(Local(0))],
            ),
        ];
        pf.blocks[pe].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        PipelineFusion::run(&mut pf);

        // 3) Licm + Gvn: Rvalue::Ref(target, true)
        let mut lg = MirBody::new();
        lg.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        lg.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        lg.locals.push(LocalData {
            name: "p".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let le = lg.entry;
        let hdr = lg.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(Local(2), vec![(le, Local(0))]),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)),
                Instruction::Assign(
                    Local(0),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Constant(Constant::Int(1)),
                        Operand::Constant(Constant::Int(2)),
                    ),
                ),
                Instruction::Call(Some(Local(1)), "ext".into(), vec![]),
            ],
            terminator: None,
        });
        let latch = lg.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Goto(hdr)),
        });
        let exit = lg.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        lg.blocks[le].terminator = Some(Terminator::Goto(hdr));
        lg.blocks[hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, latch)],
            exit,
        ));
        lg.blocks.add_edge(le, hdr, ControlFlow::Unconditional);
        lg.blocks
            .add_edge(hdr, latch, ControlFlow::Conditional(true));
        lg.blocks
            .add_edge(hdr, exit, ControlFlow::Conditional(false));
        lg.blocks.add_edge(latch, hdr, ControlFlow::Unconditional);
        Licm::run(&mut lg);
        Gvn::run(&mut lg);

        // 4) Sroa: Phi entry rewritten from copy_map (L1055-1059) + non-matching entry (L1056 false)
        let mut cp = MirBody::new();
        cp.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        cp.locals.push(LocalData {
            name: "b".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        cp.locals.push(LocalData {
            name: "c".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let ce = cp.entry;
        let cb = cp.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(
                Local(2),
                vec![(ce, Local(1)), (ce, Local(0))],
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        cp.blocks[ce].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        ];
        cp.blocks[ce].terminator = Some(Terminator::Goto(cb));
        cp.blocks.add_edge(ce, cb, ControlFlow::Unconditional);
        Sroa::run(&mut cp);

        // 5) Inline: callee with Assert, ZoneEnter, ZoneExit, StorageDead, Phi (L1303-1324)
        let mut callee = MirBody::new();
        callee.arg_count = 1;
        callee.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let cle = callee.entry;
        callee.blocks[cle].instructions = vec![
            Instruction::Assert(Operand::Copy(Local(0)), "ok".into()),
            Instruction::ZoneEnter("z".into()),
            Instruction::ZoneExit("z".into()),
            Instruction::StorageDead(Local(0)),
            Instruction::Phi(Local(0), vec![]),
        ];
        callee.blocks[cle].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let mut caller = MirBody::new();
        caller.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        caller.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let cr_e = caller.entry;
        caller.blocks[cr_e].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
            Instruction::Call(
                Some(Local(1)),
                "small_callee".into(),
                vec![Operand::Copy(Local(0))],
            ),
        ];
        caller.blocks[cr_e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        let mut mod_bodies = vec![
            ("small_callee".to_string(), callee),
            ("caller".to_string(), caller),
        ];
        Inline::run_module(&mut mod_bodies);

        // Merge with Phi pred rewrite (L1207-1211)
        let mut mb = MirBody::new();
        mb.locals.push(LocalData {
            name: "v".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let me = mb.entry;
        let mid = mb.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(2))),
            )],
            terminator: None,
        });
        let end = mb.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Phi(
                Local(0),
                vec![(mid, Local(0)), (me, Local(0))],
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        mb.blocks[me].terminator = Some(Terminator::Goto(mid));
        mb.blocks[mid].terminator = Some(Terminator::Goto(end));
        mb.blocks.add_edge(me, mid, ControlFlow::Unconditional);
        mb.blocks.add_edge(mid, end, ControlFlow::Unconditional);
        Inline::run(&mut mb);

        // 6) Tco: empty entry with Goto(hdr) (L1407-1409, L1447-1449)
        let mut tco = MirBody::new();
        tco.arg_count = 1;
        tco.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        tco.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let te = tco.entry;
        let thdr = tco.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Call(
                Some(Local(1)),
                "f_tco".into(),
                vec![Operand::Copy(Local(0))],
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        tco.blocks[te].terminator = Some(Terminator::Goto(thdr));
        tco.blocks.add_edge(te, thdr, ControlFlow::Unconditional);
        Tco::run_for_name(&mut tco, "f_tco");

        // 7) SelfRecInline: wrong arity call (L1498) & > 3 self calls (L1518)
        let mut sri = MirBody::new();
        sri.arg_count = 1;
        sri.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        sri.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let se = sri.entry;
        sri.blocks[se].instructions = vec![
            Instruction::Call(Some(Local(1)), "rec".into(), vec![]),
            Instruction::Call(Some(Local(1)), "rec".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(Some(Local(1)), "rec".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(Some(Local(1)), "rec".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(Some(Local(1)), "rec".into(), vec![Operand::Copy(Local(0))]),
        ];
        sri.blocks[se].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!SelfRecInline::run_for_name(&mut sri, "rec"));
    }

    #[test]
    fn wave6_mir_optim_remaining_branches() {
        use crate::{BasicBlock, Constant, ControlFlow, Rvalue};
        use izel_typeck::type_system::Type;

        let mk_local = || LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: String::new(),
        };

        // 1. PipelineFusion negative guards + Escape StorageLive active
        let mut b = MirBody::new();
        b.arg_count = 1;
        for _ in 0..4 {
            b.locals.push(mk_local());
        }
        let entry = b.entry;
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(1)),
            "stream_map".into(),
            vec![Operand::Copy(Local(0))],
        ));
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(2)),
            "not_a_sink".into(),
            vec![Operand::Copy(Local(1))],
        ));
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(2)),
            "stream_map".into(),
            vec![Operand::Copy(Local(0))],
        ));
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(3)),
            "stream_collect".into(),
            vec![Operand::Copy(Local(2)), Operand::Copy(Local(2))],
        ));
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(3)),
            "stream_filter".into(),
            vec![Operand::Copy(Local(0))],
        ));
        b.blocks[entry].instructions.push(Instruction::Call(
            Some(Local(0)),
            "stream_collect".into(),
            vec![Operand::Copy(Local(1)), Operand::Copy(Local(3))],
        ));
        b.blocks[entry]
            .instructions
            .push(Instruction::StorageLive(Local(0)));
        b.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let _ = PipelineFusion::run_changed(&mut b);
        let _ = Escape::run_changed(&mut b);

        // 2. Inline::run_changed with empty dst block (dst_term.is_none() && dst_instrs.is_empty())
        let mut mb = MirBody::new();
        let mb_entry = mb.entry;
        let empty_dst = mb.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        mb.blocks[mb_entry].terminator = Some(Terminator::Goto(empty_dst));
        mb.blocks
            .add_edge(mb_entry, empty_dst, ControlFlow::Unconditional);
        let _ = Inline::run_changed(&mut mb);

        // 3. Inline::run_module with >6 instructions callee
        let mut big = MirBody::new();
        big.locals.push(mk_local());
        let big_entry = big.entry;
        for _ in 0..7 {
            big.blocks[big_entry].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            ));
        }
        big.blocks[big_entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let mut caller = MirBody::new();
        caller.locals.push(mk_local());
        let c_entry = caller.entry;
        caller.blocks[c_entry].instructions.push(Instruction::Call(
            Some(Local(0)),
            "big_fn".into(),
            vec![],
        ));
        caller.blocks[c_entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let mut bodies = vec![("big_fn".to_string(), big), ("caller".to_string(), caller)];
        let _ = Inline::run_module(&mut bodies);

        // 4. Tco + SelfRecInline negative guards
        let mut rec = MirBody::new();
        rec.arg_count = 1;
        rec.locals.push(mk_local());
        rec.locals.push(mk_local());
        let r_entry = rec.entry;
        rec.blocks[r_entry].instructions.push(Instruction::Call(
            Some(Local(1)),
            "other_fn".into(),
            vec![Operand::Copy(Local(0))],
        ));
        rec.blocks[r_entry].instructions.push(Instruction::Call(
            Some(Local(1)),
            "rec_fn".into(),
            vec![Operand::Copy(Local(0)), Operand::Copy(Local(1))],
        ));
        rec.blocks[r_entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        let _ = Tco::run_for_name(&mut rec, "rec_fn");
        let _ = SelfRecInline::run_for_name(&mut rec, "rec_fn");
    }

    #[test]
    fn wave7_mir_optim_remaining_branches() {
        use izel_typeck::type_system::Type;

        let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
        let mk_local = |name: &str| LocalData {
            ty: i64_ty.clone(),
            name: name.into(),
        };

        // 1. IterFuse L629-636: non-sink, use_count > 1, used in skip(1), first arg != tmp
        let mut b_if = MirBody::new();
        for n in ["a", "t1", "t2", "t3", "t4", "out"] {
            b_if.locals.push(mk_local(n));
        }
        b_if.blocks[b_if.entry].instructions = vec![
            // L629 F: second_fn is not sink_or_combinator
            Instruction::Call(
                Some(Local(1)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(5)),
                "not_a_sink".into(),
                vec![Operand::Copy(Local(1))],
            ),
            // L630 F: use_count == 2
            Instruction::Call(
                Some(Local(2)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(5)),
                "iter_collect".into(),
                vec![Operand::Copy(Local(2))],
            ),
            Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(2)))),
            // L631-632: tmp used in second_args[1]
            Instruction::Call(
                Some(Local(3)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(5)),
                "iter_collect".into(),
                vec![Operand::Copy(Local(0)), Operand::Copy(Local(3))],
            ),
            // L636 F: second_args[0] is not tmp (and tmp used once elsewhere)
            Instruction::Call(
                Some(Local(4)),
                "iter_map".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(
                Some(Local(5)),
                "iter_collect".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(4)))),
        ];
        b_if.blocks[b_if.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(5)))));
        PipelineFusion::run(&mut b_if);

        // 2. Licm L731 F: preheader has Goto(other != header) with synthetic incoming edge to header
        let mut b_licm = MirBody::new();
        b_licm.locals.push(mk_local("x"));
        let pre = b_licm.entry;
        let hdr = b_licm.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let other = b_licm.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        b_licm.blocks[pre].terminator = Some(Terminator::Goto(other));
        b_licm.blocks[hdr].terminator = Some(Terminator::Goto(hdr));
        b_licm.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
        b_licm.blocks.add_edge(hdr, hdr, ControlFlow::Unconditional);
        Licm::run(&mut b_licm);

        // 3. Sroa L1016 (non-dominating src) & L1017 (ref_taken contains dst)
        let mut b_sroa = MirBody::new();
        for n in ["c", "src", "dst", "r", "src2", "dst2"] {
            b_sroa.locals.push(mk_local(n));
        }
        let e = b_sroa.entry;
        let left = b_sroa.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(1),
                Rvalue::Use(Operand::Constant(Constant::Int(1))),
            )],
            terminator: None,
        });
        let right = b_sroa.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let join = b_sroa.blocks.add_node(BasicBlock {
            instructions: vec![
                // src (Local(1)) does not dominate join (L1016 F)
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
                // dst2 (Local(5)) has ref taken (L1017 F)
                Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(4)))),
                Instruction::Assign(Local(3), Rvalue::Ref(Local(5), false)),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        b_sroa.blocks[e].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, left)],
            right,
        ));
        b_sroa.blocks[left].terminator = Some(Terminator::Goto(join));
        b_sroa.blocks[right].terminator = Some(Terminator::Goto(join));
        b_sroa
            .blocks
            .add_edge(e, left, ControlFlow::Conditional(true));
        b_sroa
            .blocks
            .add_edge(e, right, ControlFlow::Conditional(false));
        b_sroa
            .blocks
            .add_edge(left, join, ControlFlow::Unconditional);
        b_sroa
            .blocks
            .add_edge(right, join, ControlFlow::Unconditional);
        Sroa::run(&mut b_sroa);

        // 4. L1187 F: dst_term.is_none() && !dst_instrs.is_empty()
        let mut b_cfg = MirBody::new();
        b_cfg.locals.push(mk_local("a"));
        let dst = b_cfg.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(9))),
            )],
            terminator: None,
        });
        b_cfg.blocks[b_cfg.entry].terminator = Some(Terminator::Goto(dst));
        b_cfg
            .blocks
            .add_edge(b_cfg.entry, dst, ControlFlow::Unconditional);
        let _ = Inline::run_changed(&mut b_cfg);

        // 5. L1324 (Inline callee containing Phi) + L1533 (Inline::run_module wrong callee & wrong arity)
        let mut callee = MirBody::new();
        callee.arg_count = 1;
        callee.locals.push(mk_local("arg"));
        callee.locals.push(mk_local("res"));
        callee.blocks[callee.entry].instructions =
            vec![Instruction::Phi(Local(1), vec![(callee.entry, Local(0))])];
        callee.blocks[callee.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

        let mut caller = MirBody::new();
        caller.arg_count = 1;
        caller.locals.push(mk_local("a"));
        caller.locals.push(mk_local("r"));
        caller.blocks[caller.entry].instructions = vec![
            Instruction::Call(
                Some(Local(1)),
                "other_fn".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(Some(Local(1)), "tiny".into(), vec![]), // wrong arity (L1533 F2)
            Instruction::Call(Some(Local(1)), "tiny".into(), vec![Operand::Copy(Local(0))]),
        ];
        caller.blocks[caller.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let mut bodies = vec![
            ("tiny".to_string(), callee),
            ("caller".to_string(), caller.clone()),
        ];
        let _ = Inline::run_module(&mut bodies);
        // L1533: SelfRecInline with non-matching callee and wrong-arity self call
        let mut srec = MirBody::new();
        srec.arg_count = 1;
        srec.locals.push(mk_local("a"));
        srec.locals.push(mk_local("r"));
        srec.blocks[srec.entry].instructions = vec![
            Instruction::Call(
                Some(Local(1)),
                "other".into(),
                vec![Operand::Copy(Local(0))],
            ),
            Instruction::Call(Some(Local(1)), "self_fn".into(), vec![]),
            Instruction::Call(
                Some(Local(1)),
                "self_fn".into(),
                vec![Operand::Copy(Local(0))],
            ),
        ];
        srec.blocks[srec.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        let _ = SelfRecInline::run_for_name(&mut srec, "self_fn");

        // 6. L1404 (Tco wrong arg count on self-recursive tail call)
        let mut b_tco = MirBody::new();
        b_tco.arg_count = 2;
        b_tco.locals.push(mk_local("a"));
        b_tco.locals.push(mk_local("b"));
        b_tco.locals.push(mk_local("r"));
        b_tco.blocks[b_tco.entry].instructions = vec![Instruction::Call(
            Some(Local(2)),
            "rec".into(),
            vec![Operand::Copy(Local(0))], // 1 arg != arg_count (2)
        )];
        b_tco.blocks[b_tco.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
        assert!(!Tco::run_for_name(&mut b_tco, "rec"));
    }

    #[test]
    fn wave8_unit_mir_optim_closure() {
        let mk_local = |name: &str| LocalData {
            name: name.into(),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        };

        // 1. ConstFold: UnaryOp::Neg(Int), UnaryOp::Not(Bool), Phi self-ref & phi_defs_in_block (L216-223, L425-426)
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            for n in ["a", "neg", "notb", "p1", "p2", "p3", "mutv"] {
                b.locals.push(mk_local(n));
            }
            let e = b.entry;
            let b1 = b.blocks.add_node(BasicBlock {
                instructions: vec![
                    Instruction::Assign(
                        Local(1),
                        Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(5))),
                    ),
                    Instruction::Assign(
                        Local(2),
                        Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Bool(true))),
                    ),
                    Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                    Instruction::Assign(Local(6), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                    // p1 defined as phi in this block
                    Instruction::Phi(Local(3), vec![(e, Local(0)), (e, Local(0))]),
                    // p2 references p1 (in phi_defs_in_block -> L425 F)
                    Instruction::Phi(Local(4), vec![(e, Local(3)), (e, Local(3))]),
                    // p3 has self-ref + non-dominating/mutated Local(6) -> L426 F
                    Instruction::Phi(Local(5), vec![(e, Local(6)), (e, Local(5))]),
                ],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(5))))),
            });
            b.blocks[e].terminator = Some(Terminator::Goto(b1));
            b.blocks.add_edge(e, b1, ControlFlow::Unconditional);
            ConstFold::run(&mut b);

            // Also dead successor with non-Phi instruction (L547 F)
            let mut bd = MirBody::new();
            for n in ["c", "x", "y"] {
                bd.locals.push(mk_local(n));
            }
            let de = bd.entry;
            let dead = bd.blocks.add_node(BasicBlock {
                instructions: vec![
                    Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(9)))),
                    Instruction::Phi(Local(2), vec![(de, Local(1))]),
                ],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
            });
            let live = bd.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                    0,
                ))))),
            });
            bd.blocks[de].terminator = Some(Terminator::SwitchInt(
                Operand::Constant(Constant::Int(1)),
                vec![(1, live)],
                dead,
            ));
            bd.blocks.add_edge(de, live, ControlFlow::Conditional(true));
            bd.blocks
                .add_edge(de, dead, ControlFlow::Conditional(false));
            ConstFold::run(&mut bd);
            Dce::run(&mut bd);
        }

        // 2. PipelineFusion: Assign, Phi, Assert, StorageLive + all negative & positive guards (L587-654)
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            for n in ["xs", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8"] {
                b.locals.push(mk_local(n));
            }
            let e = b.entry;
            b.blocks[e].instructions = vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
                Instruction::Phi(Local(2), vec![(e, Local(1))]),
                Instruction::Assert(Operand::Copy(Local(2)), "ok".into()),
                Instruction::StorageLive(Local(2)),
                // (a) first_fn not combinator (L628 F)
                Instruction::Call(
                    Some(Local(3)),
                    "other".into(),
                    vec![Operand::Copy(Local(0))],
                ),
                Instruction::Call(
                    Some(Local(4)),
                    "collect".into(),
                    vec![Operand::Copy(Local(3))],
                ),
                // (b) first_fn combinator, second_fn not sink/combinator (L629 F)
                Instruction::Call(Some(Local(5)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(6)),
                    "not_sink".into(),
                    vec![Operand::Copy(Local(5))],
                ),
                // (c) tmp used twice (L630 F)
                Instruction::Call(Some(Local(7)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(8)),
                    "collect".into(),
                    vec![Operand::Copy(Local(7))],
                ),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(7)))),
                // (d) tmp used in second_args[1] too (L631 F + L632 T/F)
                Instruction::Call(
                    Some(Local(3)),
                    "filter".into(),
                    vec![Operand::Copy(Local(0))],
                ),
                Instruction::Call(
                    Some(Local(4)),
                    "map".into(),
                    vec![
                        Operand::Copy(Local(3)),
                        Operand::Constant(Constant::Int(1)),
                        Operand::Copy(Local(3)),
                    ],
                ),
                // (e) second_args[0] != tmp (L636 F)
                Instruction::Call(Some(Local(5)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(6)),
                    "collect".into(),
                    vec![Operand::Copy(Local(0))],
                ),
                // (f) happy path fusion (L650 T)
                Instruction::Call(Some(Local(8)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(4)),
                    "collect".into(),
                    vec![Operand::Copy(Local(8))],
                ),
            ];
            b.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
            PipelineFusion::run(&mut b);
        }

        // 3. LICM: preheader not Goto(header), mut_ref_taken, rvalue_may_trap (div by 0 & -1) (L459, L731, L742-743, L769, L774)
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            for n in ["x", "r", "m", "d0", "dm1", "inv"] {
                b.locals.push(mk_local(n));
            }
            let pre = b.entry;
            let hdr = b.blocks.add_node(BasicBlock {
                instructions: vec![
                    Instruction::Assign(Local(1), Rvalue::Ref(Local(2), true)),
                    Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                    Instruction::Assign(
                        Local(3),
                        Rvalue::Binary(
                            BinOp::Div,
                            Operand::Copy(Local(0)),
                            Operand::Constant(Constant::Int(0)),
                        ),
                    ),
                    Instruction::Assign(
                        Local(4),
                        Rvalue::Binary(
                            BinOp::Rem,
                            Operand::Copy(Local(0)),
                            Operand::Constant(Constant::Int(-1)),
                        ),
                    ),
                    Instruction::Assign(
                        Local(5),
                        Rvalue::Binary(
                            BinOp::Add,
                            Operand::Copy(Local(0)),
                            Operand::Constant(Constant::Int(1)),
                        ),
                    ),
                ],
                terminator: None,
            });
            let exit = b.blocks.add_node(BasicBlock {
                instructions: vec![],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(5))))),
            });
            b.blocks[pre].terminator = Some(Terminator::Goto(hdr));
            b.blocks[hdr].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(0, exit)],
                hdr,
            ));
            b.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
            b.blocks.add_edge(hdr, hdr, ControlFlow::Conditional(false));
            b.blocks.add_edge(hdr, exit, ControlFlow::Conditional(true));
            Licm::run(&mut b);

            // Preheader with SwitchInt instead of Goto(hdr) (L731 F)
            b.blocks[pre].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(1, hdr)],
                exit,
            ));
            Licm::run(&mut b);
        }

        // 4. GVN (prev == dst_local L885 F), SROA (sb != db L1009 F, terminator None L1065 F), Escape (active StorageLive L1139 F)
        {
            let mut b = MirBody::new();
            b.arg_count = 1;
            for n in ["x", "a", "b"] {
                b.locals.push(mk_local(n));
            }
            let e = b.entry;
            let b2 = b.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Copy(Local(1))),
                )],
                terminator: None,
            });
            b.blocks[e].instructions = vec![
                Instruction::StorageLive(Local(1)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Add,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(1)),
                    ),
                ),
                Instruction::StorageDead(Local(1)),
            ];
            b.blocks[e].terminator = Some(Terminator::Goto(b2));
            b.blocks.add_edge(e, b2, ControlFlow::Unconditional);
            Gvn::run(&mut b);
            Sroa::run(&mut b);
            Escape::run(&mut b);
        }

        // 5. Inline (L1226 F >6 instrs, L1249 F self-call, L1327 F void call), TCO (L1386-1387 ZoneEnter), SelfRecInline (L1484/1498/1518/1533)
        {
            let mut big = MirBody::new();
            big.locals.push(mk_local("r"));
            for _ in 0..8 {
                big.blocks[big.entry].instructions.push(Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Int(1))),
                ));
            }
            big.blocks[big.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

            let mut small_void = MirBody::new();
            small_void.blocks[small_void.entry].terminator = Some(Terminator::Return(None));

            let mut caller = MirBody::new();
            caller.locals.push(mk_local("r"));
            caller.blocks[caller.entry].instructions = vec![
                Instruction::Call(None, "caller".into(), vec![]),
                Instruction::Call(None, "small_void".into(), vec![]),
                Instruction::Call(Some(Local(0)), "big".into(), vec![]),
            ];
            caller.blocks[caller.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            let mut bodies = vec![
                ("big".to_string(), big),
                ("small_void".to_string(), small_void),
                ("caller".to_string(), caller),
            ];
            let _ = Inline::run_module(&mut bodies);

            // TCO with ZoneEnter (L1386-1387)
            let mut bz = MirBody::new();
            bz.arg_count = 1;
            bz.locals.push(mk_local("n"));
            bz.blocks[bz.entry].instructions = vec![Instruction::ZoneEnter("z".into())];
            bz.blocks[bz.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            assert!(!Tco::run_for_name(&mut bz, "zfn"));

            // SelfRecInline: arg_count == 0 (L1484 T), 0 self calls (L1518 T), 4 self calls (L1518 T)
            let mut s0 = MirBody::new();
            assert!(!SelfRecInline::run_for_name(&mut s0, "f"));

            let mut s_none = MirBody::new();
            s_none.arg_count = 1;
            s_none.locals.push(mk_local("a"));
            s_none.blocks[s_none.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            assert!(!SelfRecInline::run_for_name(&mut s_none, "f"));

            let mut s4 = MirBody::new();
            s4.arg_count = 1;
            s4.locals.push(mk_local("a"));
            s4.locals.push(mk_local("r"));
            for _ in 0..4 {
                s4.blocks[s4.entry].instructions.push(Instruction::Call(
                    Some(Local(1)),
                    "f".into(),
                    vec![Operand::Copy(Local(0))],
                ));
            }
            s4.blocks[s4.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            assert!(!SelfRecInline::run_for_name(&mut s4, "f"));
        }

        // Wave 9: Fusion L631/L632 (second_args with >1 arg where tmp is in skip(1) vs arg 0)
        //         and SelfRecInline L1533 (other callee + wrong arity call alongside recursive call)
        {
            let mut m = MirBody::new();
            for n in ["x", "other", "tmp", "res"] {
                m.locals.push(mk_local(n));
            }
            m.arg_count = 2;
            // Case A: tmp used in second_args[1] (skip(1) contains tmp -> L632 T, L631 F)
            m.blocks[m.entry].instructions = vec![
                Instruction::Call(Some(Local(2)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(3)),
                    "filter".into(),
                    vec![Operand::Copy(Local(1)), Operand::Copy(Local(2))],
                ),
            ];
            m.blocks[m.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
            PipelineFusion::run(&mut m);

            // Case B: tmp used in second_args[0] with extra arg in skip(1) (L632 F, L631 T)
            let mut m2 = MirBody::new();
            for n in ["x", "other", "tmp", "res"] {
                m2.locals.push(mk_local(n));
            }
            m2.arg_count = 2;
            m2.blocks[m2.entry].instructions = vec![
                Instruction::Call(Some(Local(2)), "map".into(), vec![Operand::Copy(Local(0))]),
                Instruction::Call(
                    Some(Local(3)),
                    "filter".into(),
                    vec![Operand::Copy(Local(2)), Operand::Copy(Local(1))],
                ),
            ];
            m2.blocks[m2.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(3)))));
            PipelineFusion::run(&mut m2);

            // Case C: SelfRecInline with other callee (callee != fn_name) and wrong arity (a.len() != arg_count)
            let mut sr = MirBody::new();
            sr.arg_count = 1;
            sr.locals.push(mk_local("a"));
            sr.locals.push(mk_local("r"));
            sr.blocks[sr.entry].instructions = vec![
                Instruction::Call(
                    Some(Local(1)),
                    "other_fn".into(),
                    vec![Operand::Copy(Local(0))],
                ),
                Instruction::Call(
                    Some(Local(1)),
                    "f".into(),
                    vec![Operand::Copy(Local(0)), Operand::Copy(Local(0))],
                ),
                Instruction::Call(Some(Local(1)), "f".into(), vec![Operand::Copy(Local(0))]),
            ];
            sr.blocks[sr.entry].terminator =
                Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            assert!(!SelfRecInline::run_for_name(&mut sr, "f"));
        }
    }

    #[test]
    fn wave10_optim_unit_branches() {
        {
            let mut body = MirBody::new();
            body.arg_count = 1;
            body.locals.push(LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: String::new(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: String::new(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Phi(
                    Local(1),
                    vec![(b0, Local(0)), (b0, Local(1))],
                )],
                terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
            });
            body.blocks[b0].terminator = Some(Terminator::Goto(b1));
            body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
            assert!(ConstFold::run_changed(&mut body));
        }

        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: String::new(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                name: String::new(),
            });
            let b0 = body.entry;
            body.blocks[b0].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            ];
            body.blocks[b0].terminator = None;
            let _ = Sroa::run_changed(&mut body);

            // L1009 F: same block, src defined AFTER dst (sb == db && !(si < di))
            let mut body2 = MirBody::new();
            for _ in 0..2 {
                body2.locals.push(LocalData {
                    ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
                    name: String::new(),
                });
            }
            let e = body2.entry;
            body2.blocks[e].instructions = vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            ];
            body2.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            let _ = Sroa::run_changed(&mut body2);
            let mut out = Vec::new();
            remap_inlined_instruction(
                &Instruction::Phi(Local(0), vec![]),
                &|l| l,
                &|o| o.clone(),
                &mut out,
            );
            assert!(out.is_empty());
        }
    }
}

#[test]
fn test_v0500_licm_trap_dominance_and_zone_guards() {
    // 1. rvalue_may_trap coverage for Shl, Shr, Neg
    assert!(rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Shl,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(64)),
        ),
        Local(0),
        &[]
    ));
    assert!(rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Shr,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(-1)),
        ),
        Local(0),
        &[]
    ));
    assert!(!rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Shl,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(2)),
        ),
        Local(0),
        &[]
    ));
    assert!(rvalue_may_trap(
        &Rvalue::Binary(BinOp::Shl, Operand::Copy(Local(0)), Operand::Copy(Local(1)),),
        Local(0),
        &[]
    ));
    assert!(rvalue_may_trap(
        &Rvalue::Unary(
            UnOp::Neg,
            Operand::Constant(Constant::Int(i64::MIN as i128)),
        ),
        Local(0),
        &[]
    ));
    assert!(!rvalue_may_trap(
        &Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(5)),),
        Local(0),
        &[]
    ));
    assert!(rvalue_may_trap(
        &Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(0)),),
        Local(0),
        &[]
    ));

    // 2. LICM must not hoist from a conditional block that does not dominate loop exit
    let mut body = MirBody::new();
    body.arg_count = 1;
    let pre = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(2), Rvalue::Ref(Local(3), true)),
            Instruction::Assign(
                Local(3),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(-1)),
                ),
            ),
        ],
        terminator: None,
    });
    let cond_blk = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(7)),
            ),
        )],
        terminator: None,
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Phi(Local(9), vec![(header, Local(1))]),
            Instruction::Assert(Operand::Copy(Local(9)), "check".to_string()),
            Instruction::StorageLive(Local(9)),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks[header].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, cond_blk)],
        exit,
    ));
    body.blocks[cond_blk].terminator = Some(Terminator::Goto(header));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);
    body.blocks
        .add_edge(header, cond_blk, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(header, exit, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(cond_blk, header, ControlFlow::Unconditional);

    assert!(!Licm::run_changed(&mut body));
    assert_eq!(body.blocks[cond_blk].instructions.len(), 1);

    // 3. LICM must not hoist out of a loop containing ZoneEnter/ZoneExit
    let mut zbody = MirBody::new();
    zbody.arg_count = 1;
    let zpre = zbody.entry;
    let zhdr = zbody.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::ZoneEnter("z".to_string()),
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::ZoneExit("z".to_string()),
        ],
        terminator: None,
    });
    let zexit = zbody.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    zbody.blocks[zpre].terminator = Some(Terminator::Goto(zhdr));
    zbody.blocks[zhdr].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, zhdr)],
        zexit,
    ));
    zbody
        .blocks
        .add_edge(zpre, zhdr, ControlFlow::Unconditional);
    zbody
        .blocks
        .add_edge(zhdr, zhdr, ControlFlow::Conditional(true));
    zbody
        .blocks
        .add_edge(zhdr, zexit, ControlFlow::Conditional(false));

    assert!(!Licm::run_changed(&mut zbody));
    assert_eq!(zbody.blocks[zhdr].instructions.len(), 3);
}

#[test]
fn test_v0510_rvalue_may_trap_all_int_widths() {
    use izel_typeck::type_system::Type;
    let types = [
        (Type::Prim(PrimType::I8), 8i128, Some(i8::MIN as i128)),
        (Type::Prim(PrimType::I16), 16, Some(i16::MIN as i128)),
        (Type::Prim(PrimType::I32), 32, Some(i32::MIN as i128)),
        (
            Type::Prim(izel_typeck::type_system::PrimType::I64),
            64,
            Some(i64::MIN as i128),
        ),
        (Type::Prim(PrimType::I128), 128, Some(i128::MIN)),
        (Type::Prim(PrimType::U8), 8, None),
        (Type::Prim(PrimType::U16), 16, None),
        (Type::Prim(PrimType::U32), 32, None),
        (Type::Prim(PrimType::U64), 64, None),
        (Type::Prim(PrimType::U128), 128, None),
        (Type::Prim(PrimType::Bool), 64, Some(i64::MIN as i128)),
    ];
    for (ty, width, min_val) in types {
        let locals = vec![LocalData {
            name: "x".into(),
            ty,
        }];
        let shl_ok = Rvalue::Binary(
            BinOp::Shl,
            Operand::Constant(Constant::Int(1)),
            Operand::Constant(Constant::Int(width - 1)),
        );
        let shl_bad = Rvalue::Binary(
            BinOp::Shl,
            Operand::Constant(Constant::Int(1)),
            Operand::Constant(Constant::Int(width)),
        );
        assert!(!rvalue_may_trap(&shl_ok, Local(0), &locals));
        assert!(rvalue_may_trap(&shl_bad, Local(0), &locals));
        if let Some(m) = min_val {
            assert!(rvalue_may_trap(
                &Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(m))),
                Local(0),
                &locals
            ));
            assert!(!rvalue_may_trap(
                &Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(1))),
                Local(0),
                &locals
            ));
        } else {
            assert!(rvalue_may_trap(
                &Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(1))),
                Local(0),
                &locals
            ));
            assert!(!rvalue_may_trap(
                &Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(0))),
                Local(0),
                &locals
            ));
        }
    }
    // Missing local falls back to 64-bit signed
    assert!(rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Shr,
            Operand::Constant(Constant::Int(1)),
            Operand::Constant(Constant::Int(64)),
        ),
        Local(99),
        &[]
    ));
}

#[test]
fn test_v0520_rvalue_may_trap_unsigned_div_rem_and_operand_type() {
    use izel_typeck::type_system::Type;
    let locals = vec![
        crate::LocalData {
            name: "u".into(),
            ty: Type::Prim(PrimType::U64),
        },
        crate::LocalData {
            name: "s".into(),
            ty: Type::Prim(PrimType::I8),
        },
    ];
    // Unsigned div/rem by -1 cannot overflow-trap
    assert!(!rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Div,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(-1))
        ),
        Local(1),
        &locals
    ));
    // Signed operand Local(1) (I8) overrides dest Local(0) (U64): shift by 8 traps
    assert!(rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Shl,
            Operand::Copy(Local(1)),
            Operand::Constant(Constant::Int(8))
        ),
        Local(0),
        &locals
    ));
    // Signed div by -1 traps
    assert!(rvalue_may_trap(
        &Rvalue::Binary(
            BinOp::Rem,
            Operand::Copy(Local(1)),
            Operand::Constant(Constant::Int(-1))
        ),
        Local(0),
        &locals
    ));
}

#[test]
fn test_v0530_rvalue_may_trap_uses_rhs_local_type_when_lhs_const() {
    let locals = vec![
        crate::LocalData {
            name: "dst".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        },
        crate::LocalData {
            name: "rhs_u8".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U8),
        },
    ];
    // Constant LHS with local RHS should resolve type_local from RHS (U8), not dest (I64).
    let rv = Rvalue::Binary(
        BinOp::Shl,
        Operand::Constant(Constant::Int(1)),
        Operand::Copy(Local(1)),
    );
    assert!(rvalue_may_trap(&rv, Local(0), &locals));
}

#[cfg(test)]
#[test]
fn test_v0540_rvalue_may_trap_neg_const_div_neg_one() {
    let locals = vec![crate::LocalData {
        ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
        name: "u".to_string(),
    }];
    let rv_neg = Rvalue::Binary(
        BinOp::Div,
        Operand::Constant(Constant::Int(-128)),
        Operand::Constant(Constant::Int(-1)),
    );
    assert!(rvalue_may_trap(&rv_neg, Local(0), &locals));
    let rv_pos = Rvalue::Binary(
        BinOp::Div,
        Operand::Constant(Constant::Int(128)),
        Operand::Constant(Constant::Int(-1)),
    );
    assert!(!rvalue_may_trap(&rv_pos, Local(0), &locals));
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
#[test]
fn test_v0580_pipeline_fusion_whitelist_and_gvn_move_adt() {
    use crate::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator, Type,
    };

    // Exercise all whitelisted PipelineFusion pairs + non-whitelisted pair
    for (first, second, expected) in [
        ("map", "filter", Some("map_filter")),
        ("map", "map", Some("map_map")),
        ("filter", "filter", Some("filter_filter")),
        ("filter", "map", Some("filter_map")),
        ("map", "collect", Some("map_collect")),
        ("filter", "collect", Some("filter_collect")),
        ("map_filter", "collect", Some("map_filter_collect")),
        ("map_filter", "map", None),
    ] {
        let mut body = MirBody::new();
        body.arg_count = 1;
        body.locals = vec![
            LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
                name: "xs".into(),
            },
            LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
                name: "t1".into(),
            },
            LocalData {
                ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
                name: "t2".into(),
            },
        ];
        body.blocks[body.entry].instructions = vec![
            Instruction::Call(Some(Local(1)), first.into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(Some(Local(2)), second.into(), vec![Operand::Copy(Local(1))]),
        ];
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
        let changed = PipelineFusion::run_changed(&mut body);
        assert_eq!(changed, expected.is_some());
        if let Some(exp) = expected {
            assert_eq!(
                format!("{:?}", body.blocks[body.entry].instructions[0]),
                format!(
                    "{:?}",
                    Instruction::Call(Some(Local(2)), exp.into(), vec![Operand::Copy(Local(0))])
                )
            );
        }
    }

    // Exercise Gvn: RHS local invalidation via Assert(Move), Binary with Move(lhs), and non-copyable Adt CSE skip
    let mut body = MirBody::new();
    body.arg_count = 2;
    body.locals = vec![
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "a".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "b".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "t1".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "t2".into(),
        },
        LocalData {
            ty: Type::Adt(izel_resolve::DefId(1)),
            name: "box1".into(),
        },
        LocalData {
            ty: Type::Adt(izel_resolve::DefId(1)),
            name: "box2".into(),
        },
    ];
    body.blocks[body.entry].instructions = vec![
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Copy(Local(1)),
            ),
        ),
        Instruction::Assert(Operand::Move(Local(1)), "moved".into()),
        Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Move(Local(0)),
                Operand::Constant(Constant::Int(2)),
            ),
        ),
        Instruction::Assign(
            Local(4),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        ),
        Instruction::Assign(
            Local(5),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        ),
    ];
    body.blocks[body.entry].terminator = Some(Terminator::Return(None));
    assert!(!Gvn::run_changed(&mut body));

    // Cover Gvn::run_changed Use(Move), Binary(_, _, Move), Call(Move), and key_uses_local(Unary, true)
    let mut gvn_extra = MirBody::new();
    gvn_extra.arg_count = 2;
    gvn_extra.locals = vec![
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "a".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "b".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "u".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "m1".into(),
        },
        LocalData {
            ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
            name: "m2".into(),
        },
    ];
    let g_entry = gvn_extra.entry;
    gvn_extra.blocks[g_entry].instructions = vec![
        Instruction::Assign(
            Local(2),
            Rvalue::Unary(crate::UnOp::Neg, Operand::Copy(Local(0))),
        ),
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
        Instruction::Assign(Local(3), Rvalue::Use(Operand::Move(Local(1)))),
        Instruction::Assign(
            Local(4),
            Rvalue::Binary(BinOp::Add, Operand::Copy(Local(0)), Operand::Move(Local(3))),
        ),
        Instruction::Call(None, "sink".into(), vec![Operand::Move(Local(4))]),
    ];
    gvn_extra.blocks[g_entry].terminator = Some(Terminator::Return(None));
    let _ = Gvn::run_changed(&mut gvn_extra);
}

#[cfg(test)]
#[test]
fn test_v0590_gvn_is_copy_type_allowlist_and_oob_local() {
    use izel_typeck::type_system::{Lifetime, PrimType};
    assert!(is_copy_type(&crate::Type::Prim(PrimType::I32)));
    assert!(!is_copy_type(&crate::Type::Prim(PrimType::ZoneAllocator)));
    assert!(is_copy_type(&crate::Type::Pointer(
        Box::new(crate::Type::Prim(PrimType::I32)),
        false,
        Lifetime::Static,
    )));
    assert!(!is_copy_type(&crate::Type::Pointer(
        Box::new(crate::Type::Prim(PrimType::I32)),
        true,
        Lifetime::Static,
    )));
    assert!(is_copy_type(&crate::Type::Function {
        params: vec![],
        ret: Box::new(crate::Type::Prim(PrimType::Void)),
        effects: izel_typeck::type_system::EffectSet::Concrete(vec![]),
    }));
    assert!(is_copy_type(&crate::Type::Optional(Box::new(
        crate::Type::Prim(izel_typeck::type_system::PrimType::I64),
    ))));
    assert!(!is_copy_type(&crate::Type::Cascade(Box::new(
        crate::Type::Adt(izel_resolve::DefId(1)),
    ))));
    assert!(is_copy_type(&crate::Type::Static(vec![(
        "a".into(),
        crate::Type::Prim(PrimType::I32),
    )])));
    assert!(!is_copy_type(&crate::Type::Static(vec![(
        "a".into(),
        crate::Type::Adt(izel_resolve::DefId(1)),
    )])));
    assert!(!is_copy_type(&crate::Type::Adt(izel_resolve::DefId(1))));
    assert!(!is_copy_type(&crate::Type::Param("T".into())));
}

#[test]
fn test_v0600_gvn_str_not_copy_and_oob_dst_skipped() {
    assert!(!is_copy_type(&crate::Type::Prim(
        izel_typeck::type_system::PrimType::Str
    )));
    let mut body = crate::MirBody::new();
    body.locals.push(crate::LocalData {
        ty: crate::Type::Prim(izel_typeck::type_system::PrimType::I64),
        name: "a".to_string(),
    });
    let entry = body.entry;
    // OOB destination local (index 99) must be skipped cleanly without entering GVN table.
    body.blocks[entry]
        .instructions
        .push(crate::Instruction::Assign(
            crate::Local(99),
            crate::Rvalue::Binary(
                crate::BinOp::Add,
                crate::Operand::Copy(crate::Local(0)),
                crate::Operand::Constant(crate::Constant::Int(1)),
            ),
        ));
    body.blocks[entry].terminator = Some(crate::Terminator::Return(None));
    Gvn::run(&mut body);
    assert_eq!(body.blocks[entry].instructions.len(), 1);
}

#[test]
fn test_v0670_sroa_skips_moved_src_local() {
    use izel_typeck::type_system::Type;
    let mut body = MirBody::new();
    for i in 0..5 {
        body.locals.push(crate::LocalData {
            name: format!("l{}", i),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
    }
    let entry = body.entry;
    let b1 = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(7))),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Copy(Local(0))),
    ));
    body.blocks[entry].instructions.push(Instruction::Call(
        Some(Local(2)),
        "consume".into(),
        vec![Operand::Move(Local(0))],
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(3),
        Rvalue::Binary(BinOp::Add, Operand::Copy(Local(1)), Operand::Move(Local(2))),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(4),
        Rvalue::Unary(UnOp::Neg, Operand::Move(Local(3))),
    ));
    body.blocks[entry]
        .instructions
        .push(Instruction::Assert(Operand::Move(Local(4)), "ok".into()));
    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Move(Local(1)),
        vec![(0, b1)],
        b1,
    ));
    body.blocks
        .add_edge(entry, b1, crate::ControlFlow::Unconditional);

    assert!(!Sroa::run_changed(&mut body));

    // Also ensure src with taken ref skips SROA substitution.
    let mut body2 = MirBody::new();
    for i in 0..3 {
        body2.locals.push(crate::LocalData {
            name: format!("r{}", i),
            ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
    }
    let e2 = body2.entry;
    body2.blocks[e2].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    body2.blocks[e2].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Copy(Local(0))),
    ));
    body2.blocks[e2]
        .instructions
        .push(Instruction::Assign(Local(2), Rvalue::Ref(Local(0), false)));
    body2.blocks[e2].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
    assert!(!Sroa::run_changed(&mut body2));
}

#[cfg(test)]
#[test]
fn test_v0680_sroa_skips_moved_dst_and_storage_dead_src() {
    // Case 1: non-Copy dst = Copy(src); consume(Move(dst)); return Copy(src) -> must NOT rewrite Move(dst) to Move(src)
    let mut body = MirBody::new();
    body.locals.push(crate::LocalData {
        name: "src".into(),
        ty: Type::Prim(PrimType::Str),
    });
    body.locals.push(crate::LocalData {
        name: "dst".into(),
        ty: Type::Prim(PrimType::Str),
    });
    let l_src = Local(0);
    let l_dst = Local(1);
    let bb = body.entry;
    body.blocks[bb].instructions.push(Instruction::Assign(
        l_src,
        Rvalue::Use(Operand::Constant(Constant::Int(7))),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        l_dst,
        Rvalue::Use(Operand::Copy(l_src)),
    ));
    body.blocks[bb].instructions.push(Instruction::Call(
        None,
        "consume".to_string(),
        vec![Operand::Move(l_dst)],
    ));
    body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(l_src))));
    assert!(!Sroa::run_changed(&mut body));

    // Case 2: dst = Copy(src); StorageDead(src); return Move(dst) -> must NOT rewrite to dead src
    let mut body2 = MirBody::new();
    body2.locals.push(crate::LocalData {
        name: "src".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    body2.locals.push(crate::LocalData {
        name: "dst".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    let s2 = Local(0);
    let d2 = Local(1);
    let bb2 = body2.entry;
    body2.blocks[bb2].instructions.push(Instruction::Assign(
        s2,
        Rvalue::Use(Operand::Constant(Constant::Int(9))),
    ));
    body2.blocks[bb2]
        .instructions
        .push(Instruction::Assign(d2, Rvalue::Use(Operand::Copy(s2))));
    body2.blocks[bb2]
        .instructions
        .push(Instruction::StorageDead(s2));
    body2.blocks[bb2].terminator = Some(Terminator::Return(Some(Operand::Move(d2))));
    assert!(!Sroa::run_changed(&mut body2));
}

#[test]
fn test_v0780_const_fold_negative_switch_int() {
    let mut body = MirBody::new();
    let b0 = body.entry;
    let b_neg = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    let b_def = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    body.blocks
        .add_edge(b0, b_neg, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(b0, b_def, ControlFlow::Conditional(false));
    body.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Constant(Constant::Int(-1)),
        vec![((-1i128) as u128, b_neg)],
        b_def,
    ));

    let changed = ConstFold::run_changed(&mut body);
    assert!(changed);
    assert_eq!(
        format!("{:?}", body.blocks[b0].terminator),
        format!("{:?}", Some(Terminator::Goto(b_neg)))
    );
}

#[test]
fn test_v0800_const_fold_switch_int_width_bounds() {
    // Exercise i32, i64, and i128 constant scrutinees with positive, negative, and OOB keys.
    for (scrutinee, targets_spec, expect_hit) in [
        (
            -1i128,
            vec![
                (u32::MAX as u128, false),
                (5u128, false),
                ((-1i128) as u128, true),
            ],
            true,
        ),
        (
            (i32::MAX as i128) + 10,
            vec![
                (u64::MAX as u128, false),
                (((i32::MAX as i128) + 10) as u128, true),
            ],
            true,
        ),
        (
            (i64::MAX as i128) + 10,
            vec![
                ((-1i128) as u128, false),
                (((i64::MAX as i128) + 10) as u128, true),
            ],
            true,
        ),
        (-1i128, vec![((i32::MIN as i128 - 1) as u128, true)], false),
        (
            (i32::MIN as i128) - 10,
            vec![(((i32::MIN as i128) - 10) as u128, true)],
            true,
        ),
        (
            (i64::MIN as i128) - 10,
            vec![(((i64::MIN as i128) - 10) as u128, true)],
            true,
        ),
    ] {
        let mut body = MirBody::new();
        let b0 = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.entry = b0;
        let b_hit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let b_def = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks
            .add_edge(b0, b_hit, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b_def, ControlFlow::Conditional(false));
        let targets: Vec<(u128, BlockId)> = targets_spec
            .into_iter()
            .map(|(k, is_hit)| (k, if is_hit { b_hit } else { b_def }))
            .collect();
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(scrutinee)),
            targets,
            b_def,
        ));
        assert!(ConstFold::run_changed(&mut body));
        let expected = if expect_hit { b_hit } else { b_def };
        assert_eq!(
            format!("{:?}", body.blocks[b0].terminator),
            format!("{:?}", Some(Terminator::Goto(expected)))
        );
    }
}

#[test]
fn test_v0820_constfold_skips_untyped_negative_div_rem_shr() {
    for (op, lhs, rhs, expect_folded) in [
        (BinOp::Div, -10, 2, false),
        (BinOp::Div, 10, -2, false),
        (BinOp::Div, 10, 2, true),
        (BinOp::Rem, -10, 3, false),
        (BinOp::Rem, 10, -3, false),
        (BinOp::Rem, 10, 3, true),
        (BinOp::Shr, -8, 1, false),
        (BinOp::Shr, 8, 1, true),
    ] {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "r".to_string(),
            ty: Type::Error,
        });
        let _b0 = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    op,
                    Operand::Constant(Constant::Int(lhs)),
                    Operand::Constant(Constant::Int(rhs)),
                ),
            )],
            terminator: Some(Terminator::Return(None)),
        });
        let changed = ConstFold::run_changed(&mut body);
        assert_eq!(
            changed, expect_folded,
            "op={:?} lhs={} rhs={}",
            op, lhs, rhs
        );
    }
}

#[test]
fn test_v0810_constfold_skips_ambiguous_negative_relational_cmp() {
    for (op, lhs, rhs) in [
        (BinOp::Lt, -1i128, 0i128),
        (BinOp::Lt, 0i128, -1i128),
        (BinOp::Le, -1i128, 0i128),
        (BinOp::Le, 0i128, -1i128),
        (BinOp::Gt, -1i128, 0i128),
        (BinOp::Gt, 0i128, -1i128),
        (BinOp::Ge, -1i128, 0i128),
        (BinOp::Ge, 0i128, -1i128),
    ] {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "r".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        body.blocks[body.entry]
            .instructions
            .push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    op,
                    Operand::Constant(Constant::Int(lhs)),
                    Operand::Constant(Constant::Int(rhs)),
                ),
            ));
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(
            !ConstFold::run_changed(&mut body),
            "ConstFold must not fold sign-ambiguous {op:?}({lhs}, {rhs})"
        );
    }
}

#[test]
fn test_v0830_constfold_folds_typed_i128_negative_div_rem_shr() {
    for (op, lhs, rhs, expected) in [
        (BinOp::Div, -10i128, 3i128, -3i128),
        (BinOp::Rem, -10i128, 3i128, -1i128),
        (BinOp::Shr, -16i128, 1i128, -8i128),
    ] {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "r".to_string(),
            ty: Type::Prim(PrimType::I128),
        });
        body.blocks[body.entry]
            .instructions
            .push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    op,
                    Operand::Constant(Constant::Int(lhs)),
                    Operand::Constant(Constant::Int(rhs)),
                ),
            ));
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        assert!(ConstFold::run_changed(&mut body));
        assert_eq!(
            format!("{:?}", body.blocks[body.entry].instructions[0]),
            format!(
                "{:?}",
                Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Int(expected)))
                )
            )
        );
    }
}

#[test]
fn test_v0840_const_fold_eq_ne_width_guard_and_bytes_const() {
    let mut body = MirBody::new();
    for (name, ty) in [
        ("l0", Type::Prim(PrimType::Bool)),
        ("l1", Type::Prim(PrimType::Bool)),
        ("l2", Type::Prim(PrimType::Bool)),
        ("l3", Type::Prim(PrimType::Bool)),
        ("l4", Type::Prim(PrimType::Str)),
        ("l5", Type::Prim(PrimType::Str)),
    ] {
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let bb = body.entry;
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Binary(
            BinOp::Eq,
            Operand::Constant(Constant::Int(256)),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::Ne,
            Operand::Constant(Constant::Int(-1)),
            Operand::Constant(Constant::Int(255)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Binary(
            BinOp::Eq,
            Operand::Constant(Constant::Int(42)),
            Operand::Constant(Constant::Int(42)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(3),
        Rvalue::Binary(
            BinOp::Ne,
            Operand::Constant(Constant::Int(1)),
            Operand::Constant(Constant::Int(2)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(4),
        Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        Local(5),
        Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
    ));
    body.blocks[bb].terminator = Some(Terminator::Return(None));

    ConstFold::run(&mut body);
    assert!(matches!(
        body.blocks[bb].instructions[0],
        Instruction::Assign(_, Rvalue::Binary(BinOp::Eq, _, _))
    ));
    assert!(matches!(
        body.blocks[bb].instructions[1],
        Instruction::Assign(_, Rvalue::Binary(BinOp::Ne, _, _))
    ));
    assert!(matches!(
        body.blocks[bb].instructions[2],
        Instruction::Assign(_, Rvalue::Use(Operand::Constant(Constant::Bool(true))))
    ));
    assert!(matches!(
        body.blocks[bb].instructions[3],
        Instruction::Assign(_, Rvalue::Use(Operand::Constant(Constant::Bool(true))))
    ));
    Gvn::run(&mut body);
    assert!(operand_to_key(&Operand::Constant(Constant::Bytes(vec![1]))).is_some());
}

#[cfg(test)]
#[test]
fn test_v0840_unit_phi_same_exact_const_bytes() {
    use izel_typeck::type_system::Type;
    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals.push(LocalData {
        name: "cond".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    for name in ["c1", "c2", "out"] {
        body.locals.push(LocalData {
            name: name.into(),
            ty: Type::Prim(PrimType::Str),
        });
    }
    let b0 = body.entry;
    let b1 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
        )],
        terminator: None,
    });
    let b2 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Bytes(vec![0x80, 0xff]))),
        )],
        terminator: None,
    });
    let b3 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Phi(
            Local(3),
            vec![(b1, Local(1)), (b2, Local(2))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });
    body.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, b1)],
        b2,
    ));
    body.blocks[b1].terminator = Some(Terminator::Goto(b3));
    body.blocks[b2].terminator = Some(Terminator::Goto(b3));
    body.blocks.add_edge(b0, b1, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(b0, b2, ControlFlow::Conditional(false));
    body.blocks.add_edge(b1, b3, ControlFlow::Unconditional);
    body.blocks.add_edge(b2, b3, ControlFlow::Unconditional);

    ConstFold::run(&mut body);
    assert_eq!(
        format!("{:?}", body.blocks[b3].instructions.first()),
        "Some(Assign(Local(3), Use(Constant(Bytes([128, 255])))))"
    );
}

#[cfg(test)]
#[test]
fn test_v0850_const_fold_ordering_width_safe_bounds() {
    use crate::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
    };
    use izel_typeck::type_system::Type;

    for (op, lhs, rhs, should_fold, expected) in [
        (BinOp::Lt, 1, 2, true, true),
        (BinOp::Le, 2, 2, true, true),
        (BinOp::Gt, 3, 2, true, true),
        (BinOp::Ge, 3, 3, true, true),
        (BinOp::Lt, 128, 0, false, false),
        (BinOp::Le, 256, 1, false, false),
        (BinOp::Gt, 128, 0, false, false),
        (BinOp::Ge, 256, 1, false, false),
        (BinOp::Lt, 0, 128, false, false),
        (BinOp::Le, 0, 128, false, false),
        (BinOp::Gt, 0, 128, false, false),
        (BinOp::Ge, 0, 128, false, false),
    ] {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "l0".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        let bb = body.entry;
        body.blocks[bb].instructions.push(Instruction::Assign(
            Local(0),
            Rvalue::Binary(
                op,
                Operand::Constant(Constant::Int(lhs)),
                Operand::Constant(Constant::Int(rhs)),
            ),
        ));
        body.blocks[bb].terminator = Some(Terminator::Return(None));

        ConstFold::run(&mut body);
        let rendered = format!("{:?}", body.blocks[bb].instructions[0]);
        if should_fold {
            assert_eq!(
                rendered,
                format!("Assign(Local(0), Use(Constant(Bool({}))))", expected)
            );
        } else {
            assert!(rendered.starts_with("Assign(Local(0), Binary("));
        }
    }
}

#[test]
fn test_v0870_const_fold_typed_switch_int_locals() {
    // 1) Signed i64 local holding -1 must NOT fold as 32-bit; matches (-1i128 as u128), rejects u64::MAX and i64::MIN-1
    for (ty, val, cases, expect_hit) in [
        (
            Type::Prim(izel_typeck::type_system::PrimType::I64),
            -1i128,
            vec![
                (u64::MAX as u128, false),
                ((i64::MIN as i128 - 1) as u128, false),
                ((-1i128) as u128, true),
            ],
            true,
        ),
        (
            Type::Prim(izel_typeck::type_system::PrimType::I64),
            42i128,
            vec![(42u128, true)],
            true,
        ),
        (
            Type::Prim(PrimType::I128),
            -1i128,
            vec![((-1i128) as u128, true)],
            true,
        ),
        (
            Type::Prim(PrimType::U32),
            u32::MAX as i128,
            vec![((u32::MAX as u128) + 1, false), (u32::MAX as u128, true)],
            true,
        ),
        (
            Type::Prim(PrimType::U128),
            5i128,
            vec![(99u128, true)],
            false,
        ),
    ] {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "scrut".into(),
            ty,
        });
        let b0 = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(val))),
            )],
            terminator: None,
        });
        body.entry = b0;
        let b_hit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        let b_def = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        });
        body.blocks
            .add_edge(b0, b_hit, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b0, b_def, ControlFlow::Conditional(false));
        let targets: Vec<(u128, BlockId)> = cases
            .into_iter()
            .map(|(k, is_hit)| (k, if is_hit { b_hit } else { b_def }))
            .collect();
        body.blocks[b0].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            targets,
            b_def,
        ));
        assert!(ConstFold::run_changed(&mut body));
        let expected = if expect_hit { b_hit } else { b_def };
        assert_eq!(
            format!("{:?}", body.blocks[b0].terminator),
            format!("{:?}", Some(Terminator::Goto(expected)))
        );
    }

    // 2) Bool constant local + Ref exclusion + Str constant (no fold) + Phi/Call def count
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "b".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "s".into(),
        ty: Type::Prim(PrimType::Str),
    });
    body.locals.push(LocalData {
        name: "r".into(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "p".into(),
        ty: Type::Prim(PrimType::I32),
    });
    let b0 = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(
                Local(1),
                Rvalue::Use(Operand::Constant(Constant::Str("x".into()))),
            ),
            Instruction::Assign(Local(2), Rvalue::Ref(Local(3), false)),
            Instruction::Phi(Local(3), vec![]),
            Instruction::Call(Some(Local(3)), "f".into(), vec![]),
        ],
        terminator: None,
    });
    body.entry = b0;
    let b_t = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    let b_f = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    body.blocks
        .add_edge(b0, b_t, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(b0, b_f, ControlFlow::Conditional(false));
    body.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Move(Local(0)),
        vec![(1, b_t)],
        b_f,
    ));
    assert!(ConstFold::run_changed(&mut body));
    assert_eq!(
        format!("{:?}", body.blocks[b0].terminator),
        format!("{:?}", Some(Terminator::Goto(b_t)))
    );

    // Str constant local does not fold
    body.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
        vec![(0, b_t)],
        b_f,
    ));
    assert!(!ConstFold::run_changed(&mut body));
}

#[test]
fn test_v0900_operand_to_key_nil() {
    assert_eq!(
        operand_to_key(&Operand::Constant(Constant::Nil)),
        Some(OperandKey::Nil)
    );
}

#[test]
fn test_v0890_const_prop_phi_nil_constants() {
    let mut body = MirBody::new();
    for name in ["a", "b", "c"] {
        body.locals.push(LocalData {
            name: name.into(),
            ty: Type::Prim(PrimType::Void),
        });
    }
    let b0 = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Nil))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Nil))),
        ],
        terminator: None,
    });
    body.entry = b0;
    let b1 = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Phi(
            Local(2),
            vec![(b0, Local(0)), (b0, Local(1))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
    });
    body.blocks[b0].terminator = Some(Terminator::Goto(b1));
    body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
    assert!(ConstFold::run_changed(&mut body));
}

#[test]
fn test_v0910_licm_skips_storage_live_local() {
    use crate::{
        BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
        Rvalue, Terminator,
    };
    use izel_typeck::type_system::Type;

    let mut body = MirBody::new();
    body.locals = vec![
        LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I32),
        },
        LocalData {
            name: "cond".into(),
            ty: Type::Prim(PrimType::Bool),
        },
    ];
    let pre = body.entry;
    let hdr = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let loop_body = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::StorageLive(Local(0)),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::StorageDead(Local(0)),
        ],
        terminator: Some(Terminator::Goto(hdr)),
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            0,
        ))))),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(hdr));
    body.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
    body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
        vec![(1, loop_body)],
        exit,
    ));
    body.blocks
        .add_edge(hdr, loop_body, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(hdr, exit, ControlFlow::Conditional(false));
    body.blocks
        .add_edge(loop_body, hdr, ControlFlow::Unconditional);
    assert!(!Licm::run_changed(&mut body));
}

#[test]
fn test_v0990_licm_skips_array_and_inline_remaps_spans() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "a".into(),
        ty: Type::Slice(Box::new(Type::Prim(
            izel_typeck::type_system::PrimType::I64,
        ))),
    });
    let arr_l = Local(0);
    let pre = body.entry;
    let hdr = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    body.blocks.add_edge(pre, hdr, ControlFlow::Unconditional);
    body.blocks
        .add_edge(hdr, hdr, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(hdr, exit, ControlFlow::Conditional(false));
    body.blocks[pre].terminator = Some(Terminator::Goto(hdr));
    body.blocks[hdr].instructions.push(Instruction::Assign(
        arr_l,
        Rvalue::Array(vec![Operand::Constant(Constant::Int(1))]),
    ));
    body.blocks[hdr].terminator = Some(Terminator::SwitchInt(
        Operand::Constant(Constant::Bool(true)),
        vec![(1, hdr)],
        exit,
    ));
    body.blocks[exit].terminator = Some(Terminator::Return(Some(Operand::Constant(
        Constant::Int(0),
    ))));
    assert!(
        !Licm::run_changed(&mut body),
        "LICM must not hoist Rvalue::Array"
    );

    let mut callee = MirBody::new();
    callee.locals.push(LocalData {
        name: "x".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    callee.locals.push(LocalData {
        name: "tmp".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    callee.arg_count = 1;
    callee.blocks[callee.entry]
        .instructions
        .push(Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(1)),
            ),
        ));
    callee.blocks[callee.entry].terminator =
        Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut caller = MirBody::new();
    caller.locals.push(LocalData {
        name: "r".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    caller.locals.push(LocalData {
        name: "r1".into(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I64),
    });
    caller.blocks[caller.entry]
        .instructions
        .push(Instruction::Call(
            Some(Local(0)),
            "inc".into(),
            vec![Operand::Constant(Constant::Int(41))],
        ));
    caller.blocks[caller.entry]
        .instructions
        .push(Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Copy(Local(0))),
        ));
    caller.instr_spans.insert((caller.entry, 0), 100);
    caller.instr_spans.insert((caller.entry, 1), 200);
    caller.blocks[caller.entry].terminator =
        Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut mods = vec![("inc".into(), callee), ("main".into(), caller)];
    assert!(Inline::run_module(&mut mods));
    let main_body = &mods[1].1;
    let last_idx = main_body.blocks[main_body.entry].instructions.len() - 1;
    assert_eq!(main_body.instr_spans.get(&(main_body.entry, 0)), Some(&100));
    assert_eq!(
        main_body.instr_spans.get(&(main_body.entry, last_idx)),
        Some(&200)
    );
}

#[test]
fn test_v0960_optim_copy_prop_and_inline_cast_array() {
    // Sroa on Rvalue::Array: record_move + rewrite_op
    let mut body = MirBody::new();
    body.arg_count = 1;
    for (name, ty) in [
        ("a", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        ("b", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        (
            "arr",
            Type::Slice(Box::new(Type::Prim(
                izel_typeck::type_system::PrimType::I64,
            ))),
        ),
    ] {
        body.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let bb = body.entry;
    body.blocks[bb].instructions = vec![
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        Instruction::Assign(
            Local(2),
            Rvalue::Array(vec![
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(7)),
            ]),
        ),
    ];
    body.blocks[bb].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
    assert!(Sroa::run_changed(&mut body));

    let mut body_move = MirBody::new();
    body_move.arg_count = 1;
    for (name, ty) in [
        ("a", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        ("b", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        (
            "arr",
            Type::Slice(Box::new(Type::Prim(
                izel_typeck::type_system::PrimType::I64,
            ))),
        ),
    ] {
        body_move.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let bbm = body_move.entry;
    body_move.blocks[bbm].instructions = vec![
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        Instruction::Assign(
            Local(2),
            Rvalue::Array(vec![Operand::Copy(Local(1)), Operand::Move(Local(0))]),
        ),
    ];
    body_move.blocks[bbm].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
    let _ = Sroa::run_changed(&mut body_move);

    // SelfRecInline with Rvalue::Cast and Rvalue::Array in self-recursive body
    let mut rec = MirBody::new();
    rec.arg_count = 1;
    for (name, ty) in [
        ("n", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        ("c", Type::Prim(PrimType::I32)),
        ("arr", Type::Slice(Box::new(Type::Prim(PrimType::I32)))),
        ("res", Type::Prim(izel_typeck::type_system::PrimType::I64)),
    ] {
        rec.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let b0 = rec.entry;
    let b_base = rec.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(1),
                Rvalue::Cast(
                    Operand::Copy(Local(0)),
                    Type::Prim(izel_typeck::type_system::PrimType::I64),
                ),
            ),
            Instruction::Assign(Local(2), Rvalue::Array(vec![Operand::Copy(Local(1))])),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            0,
        ))))),
    });
    let b_rec = rec.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Call(
            Some(Local(3)),
            "self_fn".to_string(),
            vec![Operand::Constant(Constant::Int(0))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });
    rec.blocks[b0].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(0, b_base)],
        b_rec,
    ));
    rec.blocks
        .add_edge(b0, b_base, ControlFlow::Conditional(true));
    rec.blocks
        .add_edge(b0, b_rec, ControlFlow::Conditional(false));
    let _ = SelfRecInline::run_for_name(&mut rec, "self_fn");

    // Inline::run_module with callee containing Rvalue::Cast and Rvalue::Array
    let mut callee = MirBody::new();
    callee.arg_count = 1;
    for (name, ty) in [
        ("x", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        ("c", Type::Prim(PrimType::I32)),
        ("arr", Type::Slice(Box::new(Type::Prim(PrimType::I32)))),
    ] {
        callee.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let ce = callee.entry;
    callee.blocks[ce].instructions = vec![
        Instruction::Assign(
            Local(1),
            Rvalue::Cast(
                Operand::Copy(Local(0)),
                Type::Prim(izel_typeck::type_system::PrimType::I64),
            ),
        ),
        Instruction::Assign(Local(2), Rvalue::Array(vec![Operand::Copy(Local(1))])),
    ];
    callee.blocks[ce].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut caller = MirBody::new();
    caller.arg_count = 1;
    for (name, ty) in [
        ("p", Type::Prim(izel_typeck::type_system::PrimType::I64)),
        ("out", Type::Prim(PrimType::I32)),
    ] {
        caller.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
    }
    let cae = caller.entry;
    caller.blocks[cae].instructions = vec![Instruction::Call(
        Some(Local(1)),
        "small_cast_arr".to_string(),
        vec![Operand::Copy(Local(0))],
    )];
    caller.blocks[cae].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut bodies = vec![
        ("small_cast_arr".to_string(), callee),
        ("caller_fn".to_string(), caller),
    ];
    let _ = Inline::run_module(&mut bodies);
}

#[test]
fn test_v01090_licm_move_and_tco_addr_taken_param() {
    let i32_ty = izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32);
    let ptr_ty = izel_typeck::type_system::Type::Pointer(
        Box::new(i32_ty.clone()),
        false,
        izel_typeck::type_system::Lifetime::Static,
    );
    assert!(rvalue_blocks_licm(&Rvalue::Ref(Local(0), false)));
    assert!(rvalue_blocks_licm(&Rvalue::Array(vec![])));
    assert!(rvalue_blocks_licm(&Rvalue::Use(Operand::Move(Local(0)))));
    assert!(!rvalue_blocks_licm(&Rvalue::Use(Operand::Copy(Local(0)))));
    assert!(rvalue_blocks_licm(&Rvalue::Unary(
        UnOp::Neg,
        Operand::Move(Local(0))
    )));
    assert!(rvalue_blocks_licm(&Rvalue::Cast(
        Operand::Move(Local(0)),
        izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64)
    )));
    assert!(rvalue_blocks_licm(&Rvalue::Binary(
        BinOp::Add,
        Operand::Move(Local(0)),
        Operand::Copy(Local(1))
    )));
    assert!(rvalue_blocks_licm(&Rvalue::Binary(
        BinOp::Add,
        Operand::Copy(Local(0)),
        Operand::Move(Local(1))
    )));
    assert!(!rvalue_blocks_licm(&Rvalue::Binary(
        BinOp::Add,
        Operand::Copy(Local(0)),
        Operand::Copy(Local(1))
    )));

    let mut body = MirBody::new();
    body.arg_count = 1;
    let p0 = Local(0);
    body.locals.push(LocalData {
        name: "n".into(),
        ty: i32_ty.clone(),
    });
    let r0 = Local(1);
    body.locals.push(LocalData {
        name: "r".into(),
        ty: ptr_ty,
    });
    let res = Local(2);
    body.locals.push(LocalData {
        name: "res".into(),
        ty: i32_ty.clone(),
    });
    let entry = body.entry;
    body.blocks[entry]
        .instructions
        .push(Instruction::Assign(r0, Rvalue::Ref(p0, false)));
    body.blocks[entry].instructions.push(Instruction::Call(
        Some(res),
        "rec".into(),
        vec![Operand::Copy(p0)],
    ));
    body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(res))));
    assert!(!Tco::run_for_name(&mut body, "rec"));

    // Taking the address of a non-param local (l.0 >= arg_count) does not block TCO.
    let mut body2 = MirBody::new();
    body2.arg_count = 1;
    let p0_2 = Local(0);
    body2.locals.push(LocalData {
        name: "n".into(),
        ty: i32_ty.clone(),
    });
    let loc = Local(1);
    body2.locals.push(LocalData {
        name: "loc".into(),
        ty: i32_ty.clone(),
    });
    let r_loc = Local(2);
    body2.locals.push(LocalData {
        name: "r_loc".into(),
        ty: izel_typeck::type_system::Type::Pointer(
            Box::new(i32_ty.clone()),
            false,
            izel_typeck::type_system::Lifetime::Static,
        ),
    });
    let res2 = Local(3);
    body2.locals.push(LocalData {
        name: "res".into(),
        ty: i32_ty,
    });
    let entry2 = body2.entry;
    body2.blocks[entry2]
        .instructions
        .push(Instruction::Assign(r_loc, Rvalue::Ref(loc, false)));
    body2.blocks[entry2].instructions.push(Instruction::Call(
        Some(res2),
        "rec2".into(),
        vec![Operand::Copy(p0_2)],
    ));
    body2.blocks[entry2].terminator = Some(Terminator::Return(Some(Operand::Copy(res2))));
    assert!(Tco::run_for_name(&mut body2, "rec2"));
}

#[test]
fn inline_trampoline_and_type_compatibility_guards() {
    use izel_typeck::type_system::Type;
    let i32_ty = Type::Prim(PrimType::I32);
    let f64_ty = Type::Prim(PrimType::F64);

    // 1. Callee with empty entry -> Goto(hdr) trampoline (inlined into caller)
    let mut callee_tramp = MirBody::new();
    callee_tramp.arg_count = 1;
    callee_tramp.locals.push(LocalData {
        name: "x".into(),
        ty: i32_ty.clone(),
    });
    let hdr = callee_tramp.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
    });
    let tramp_entry = callee_tramp.entry;
    callee_tramp.blocks[tramp_entry].terminator = Some(Terminator::Goto(hdr));
    callee_tramp
        .blocks
        .add_edge(tramp_entry, hdr, ControlFlow::Unconditional);

    // 2. Callee with missing param local (arg_count=1, locals=[]) -> param_ld None branch
    let mut callee_bad_locals = MirBody::new();
    callee_bad_locals.arg_count = 1;
    let bad_entry = callee_bad_locals.entry;
    callee_bad_locals.blocks[bad_entry].terminator = Some(Terminator::Return(Some(
        Operand::Constant(Constant::Int(1)),
    )));

    // 3. Callee returning i32 called into f64 dest -> ret_compatible == false branch
    let mut callee_ret_i32 = MirBody::new();
    callee_ret_i32.arg_count = 0;
    callee_ret_i32.locals.push(LocalData {
        name: "r".into(),
        ty: i32_ty.clone(),
    });
    let ri_entry = callee_ret_i32.entry;
    callee_ret_i32.blocks[ri_entry]
        .instructions
        .push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
    callee_ret_i32.blocks[ri_entry].terminator =
        Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    // 4. Callee returning an out-of-bounds local -> ret_compatible `_ => false` branch
    let mut callee_bad_ret = MirBody::new();
    callee_bad_ret.arg_count = 0;
    let br_entry = callee_bad_ret.entry;
    callee_bad_ret.blocks[br_entry].terminator =
        Some(Terminator::Return(Some(Operand::Copy(Local(99)))));

    let mut caller = MirBody::new();
    caller.arg_count = 0;
    caller.locals.push(LocalData {
        name: "a".into(),
        ty: i32_ty.clone(),
    });
    caller.locals.push(LocalData {
        name: "b".into(),
        ty: i32_ty.clone(),
    });
    caller.locals.push(LocalData {
        name: "c".into(),
        ty: f64_ty,
    });
    let c_entry = caller.entry;
    caller.blocks[c_entry].instructions.extend([
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(9)))),
        Instruction::Call(
            Some(Local(1)),
            "tramp".into(),
            vec![Operand::Copy(Local(0))],
        ),
        Instruction::Call(
            Some(Local(1)),
            "bad_locals".into(),
            vec![Operand::Copy(Local(0))],
        ),
        Instruction::Call(Some(Local(2)), "ret_i32".into(), vec![]),
        Instruction::Call(Some(Local(1)), "bad_ret".into(), vec![]),
    ]);
    caller.blocks[c_entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut bodies = vec![
        ("tramp".to_string(), callee_tramp),
        ("bad_locals".to_string(), callee_bad_locals),
        ("ret_i32".to_string(), callee_ret_i32),
        ("bad_ret".to_string(), callee_bad_ret),
        ("caller".to_string(), caller),
    ];

    assert!(Inline::run_module(&mut bodies));
    let caller_out = &bodies[4].1;
    // `tramp` was inlined; `bad_locals` and `ret_i32` were kept as Call instructions.
    let call_names: Vec<&str> = caller_out.blocks[caller_out.entry]
        .instructions
        .iter()
        .filter_map(|i| match i {
            Instruction::Call(_, n, _) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    assert!(!call_names.contains(&"tramp"));
    assert!(call_names.contains(&"bad_locals"));
    assert!(call_names.contains(&"ret_i32"));
}

#[test]
fn tco_goto_join_trampoline_match_and_reject_cases() {
    use izel_typeck::type_system::Type;
    let i32_ty = Type::Prim(PrimType::I32);

    let make_body = |instrs: Vec<Instruction>| {
        let mut b = MirBody::new();
        b.arg_count = 1;
        b.locals.push(LocalData {
            name: "n".into(),
            ty: i32_ty.clone(),
        });
        b.locals.push(LocalData {
            name: "tmp".into(),
            ty: i32_ty.clone(),
        });
        b.locals.push(LocalData {
            name: "ret".into(),
            ty: i32_ty.clone(),
        });
        b.locals.push(LocalData {
            name: "other".into(),
            ty: i32_ty.clone(),
        });
        let entry = b.entry;
        let join = b.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        });
        b.blocks[entry].instructions = instrs;
        b.blocks[entry].terminator = Some(Terminator::Goto(join));
        b.blocks.add_edge(entry, join, ControlFlow::Unconditional);
        b
    };

    // 1. Matching 2-instruction given-style tail-call trampoline -> optimized!
    let mut ok = make_body(vec![
        Instruction::Call(Some(Local(1)), "f".into(), vec![Operand::Copy(Local(0))]),
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
    ]);
    assert!(Tco::run_for_name(&mut ok, "f"));

    // 2. len < 2 -> rejected
    let mut short = make_body(vec![Instruction::Assign(
        Local(2),
        Rvalue::Use(Operand::Copy(Local(0))),
    )]);
    assert!(!Tco::run_for_name(&mut short, "f"));

    // 3. Last instruction is not Assign(_, Use(Copy|Move)) -> rejected
    let mut non_assign = make_body(vec![
        Instruction::Call(Some(Local(1)), "f".into(), vec![Operand::Copy(Local(0))]),
        Instruction::StorageLive(Local(1)),
    ]);
    assert!(!Tco::run_for_name(&mut non_assign, "f"));

    // 4. Penultimate instruction is not Call(Some(..), ..) -> rejected
    let mut non_call = make_body(vec![
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
    ]);
    assert!(!Tco::run_for_name(&mut non_call, "f"));

    // 5. *dst_l != ret_l -> rejected
    let mut bad_dst = make_body(vec![
        Instruction::Call(Some(Local(1)), "f".into(), vec![Operand::Copy(Local(0))]),
        Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(1)))),
    ]);
    assert!(!Tco::run_for_name(&mut bad_dst, "f"));

    // 6. *src_l != *call_dest -> rejected
    let mut bad_src = make_body(vec![
        Instruction::Call(Some(Local(1)), "f".into(), vec![Operand::Copy(Local(0))]),
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(3)))),
    ]);
    assert!(!Tco::run_for_name(&mut bad_src, "f"));

    // 7. callee != fn_name -> rejected
    let mut bad_callee = make_body(vec![
        Instruction::Call(
            Some(Local(1)),
            "other_fn".into(),
            vec![Operand::Copy(Local(0))],
        ),
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
    ]);
    assert!(!Tco::run_for_name(&mut bad_callee, "f"));

    // 8. args.len() != body.arg_count -> rejected
    let mut bad_arity = make_body(vec![
        Instruction::Call(Some(Local(1)), "f".into(), vec![]),
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
    ]);
    assert!(!Tco::run_for_name(&mut bad_arity, "f"));

    // 9. join block without Return(Some(Copy|Move)) -> rejected (line 1808)
    let mut non_ret_join = MirBody::new();
    non_ret_join.arg_count = 1;
    non_ret_join.locals.push(LocalData {
        name: "n".into(),
        ty: i32_ty,
    });
    let nr_entry = non_ret_join.entry;
    let nr_join = non_ret_join.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    non_ret_join.blocks[nr_entry].terminator = Some(Terminator::Goto(nr_join));
    non_ret_join
        .blocks
        .add_edge(nr_entry, nr_join, ControlFlow::Unconditional);
    assert!(!Tco::run_for_name(&mut non_ret_join, "f"));
}

#[test]
fn test_v01120_sroa_loop_local_same_block_and_gvn_float_cast() {
    let mut body = MirBody::new();
    let i32_ty = crate::Type::Prim(izel_typeck::type_system::PrimType::I32);
    let f64_ty = crate::Type::Prim(izel_typeck::type_system::PrimType::F64);
    for (name, ty) in [
        ("x", i32_ty.clone()),
        ("y", i32_ty.clone()),
        ("z", i32_ty.clone()),
        ("f", f64_ty.clone()),
        ("f2", f64_ty.clone()),
    ] {
        body.locals.push(LocalData {
            name: name.into(),
            ty,
        });
    }
    let bb0 = body.entry;
    let bb_loop = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                Local(3),
                Rvalue::Cast(Operand::Constant(Constant::Float(1.5)), f64_ty.clone()),
            ),
            Instruction::Assign(
                Local(4),
                Rvalue::Cast(Operand::Constant(Constant::Float(1.5)), f64_ty),
            ),
        ],
        terminator: None,
    });
    let bb_exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
    });
    body.blocks[bb0].terminator = Some(Terminator::Goto(bb_loop));
    body.blocks[bb_loop].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(2)),
        vec![(0, bb_loop)],
        bb_exit,
    ));
    body.blocks
        .add_edge(bb0, bb_loop, ControlFlow::Unconditional);
    body.blocks
        .add_edge(bb_loop, bb_loop, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(bb_loop, bb_exit, ControlFlow::Conditional(false));
    Sroa::run(&mut body);
    Gvn::run(&mut body);
}

#[test]
fn test_v01130_licm_transitive_hoist_chain() {
    let i64_ty = Type::Prim(izel_typeck::type_system::PrimType::I64);
    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals = vec![
        LocalData {
            name: "x".into(),
            ty: i64_ty.clone(),
        },
        LocalData {
            name: "a".into(),
            ty: i64_ty.clone(),
        },
        LocalData {
            name: "b".into(),
            ty: i64_ty.clone(),
        },
    ];
    let bb0 = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let bb_loop = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(
                Local(1),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
        ],
        terminator: None,
    });
    let bb_exit = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
    });
    body.entry = bb0;
    body.blocks[bb0].terminator = Some(Terminator::Goto(bb_loop));
    body.blocks[bb_loop].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, bb_loop)],
        bb_exit,
    ));
    body.blocks
        .add_edge(bb0, bb_loop, ControlFlow::Unconditional);
    body.blocks
        .add_edge(bb_loop, bb_loop, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(bb_loop, bb_exit, ControlFlow::Conditional(false));
    Licm::run(&mut body);
    assert!(body.blocks[bb_loop].instructions.is_empty());
    let hoisted_total: usize = body
        .blocks
        .node_indices()
        .filter(|&b| b != bb_loop)
        .map(|b| body.blocks[b].instructions.len())
        .sum();
    assert_eq!(hoisted_total, 2);
}

#[test]
fn test_v01130_licm_exit_block_def_outside_pre_reach() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I32),
        name: String::new(),
    });
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I32),
        name: String::new(),
    });
    let l0 = Local(0);
    let l1 = Local(1);
    let b0 = body.entry;
    let b1 = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    let b2 = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    body.blocks[b0].instructions.push(Instruction::Assign(
        l0,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    body.blocks[b0].terminator = Some(Terminator::Goto(b1));
    body.blocks.add_edge(b0, b1, ControlFlow::Unconditional);
    body.blocks[b1].instructions.push(Instruction::Assign(
        l1,
        Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(l0),
            Operand::Constant(Constant::Int(2)),
        ),
    ));
    body.blocks[b1].terminator = Some(Terminator::SwitchInt(Operand::Copy(l0), vec![(0, b2)], b1));
    body.blocks
        .add_edge(b1, b1, ControlFlow::Conditional(false));
    body.blocks.add_edge(b1, b2, ControlFlow::Conditional(true));
    // Define l1 in exit block b2 (outside loop AND outside pre_reach)
    body.blocks[b2].instructions.push(Instruction::Assign(
        l1,
        Rvalue::Use(Operand::Constant(Constant::Int(99))),
    ));
    body.blocks[b2].terminator = Some(Terminator::Return(Some(Operand::Copy(l1))));
    let _ = Licm::run_changed(&mut body);
}
