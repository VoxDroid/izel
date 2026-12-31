use izel_mir::optim::{ConstFold, Dce, Escape, Gvn, Inline, Licm, PipelineFusion, Sroa, Tco};
use izel_mir::{
    BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
    Rvalue, Terminator, UnOp,
};
use izel_opt::{
    default_mir_pass_manager, optimize_mir, optimize_mir_module, IdentityPass, Pass, PassManager,
};
use izel_typeck::type_system::{PrimType, Type};
use std::sync::atomic::{AtomicBool, Ordering};

struct IncrementOnce(AtomicBool);

impl Pass<Vec<i32>> for IncrementOnce {
    fn name(&self) -> &str {
        "increment_once"
    }

    fn run(&self, ir: &mut Vec<i32>) -> bool {
        if self.0.swap(true, Ordering::SeqCst) {
            return false;
        }
        ir.push(1);
        true
    }
}

fn int_local(name: &str) -> LocalData {
    LocalData {
        name: name.to_string(),
        ty: Type::Prim(PrimType::I32),
    }
}

#[test]
fn full_mir_optimizer_registers_expected_passes() {
    let pm = default_mir_pass_manager();
    let names: Vec<&str> = pm.passes.iter().map(|p| p.name()).collect();
    assert_eq!(
        names,
        vec![
            "copy_prop",
            "const_fold",
            "sccp",
            "jump_thread",
            "algebraic_simplify",
            "dce",
            "dse",
            "cfg_simplify",
            "inline",
            "licm",
            "tco",
            "iter_fuse",
            "escape",
            "sroa",
            "gvn",
        ]
    );
}

#[test]
fn full_mir_optimizer_runs_all_passes_on_mir() {
    let mut body = MirBody::new();
    body.locals.push(int_local("ret"));
    body.locals.push(int_local("a"));
    body.locals.push(int_local("b"));
    body.locals.push(int_local("c"));
    body.locals.push(int_local("dead"));

    let entry = body.entry;
    body.blocks[entry]
        .instructions
        .push(Instruction::ZoneEnter("tmp".into()));
    body.blocks[entry]
        .instructions
        .push(Instruction::ZoneExit("tmp".into()));
    body.blocks[entry]
        .instructions
        .push(Instruction::StorageLive(Local(4)));
    body.blocks[entry]
        .instructions
        .push(Instruction::StorageDead(Local(4)));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Int(2)),
            Operand::Constant(Constant::Int(3)),
        ),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Use(Operand::Copy(Local(1))),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(3),
        Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(Local(2)),
            Operand::Constant(Constant::Int(4)),
        ),
    ));

    let exit = body.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            20,
        ))))),
    });
    body.blocks[entry].terminator = Some(Terminator::Goto(exit));
    body.blocks
        .add_edge(entry, exit, ControlFlow::Unconditional);

    optimize_mir(&mut body);

    assert!(matches!(
        body.blocks[entry].terminator,
        Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            20
        )))))
    ));
}

#[test]
fn gvn_deduplicates_pure_expressions_and_invalidates_on_redef() {
    let mut body = MirBody::new();
    for i in 0..8 {
        body.locals.push(int_local(&format!("v{}", i)));
    }
    let entry = body.entry;
    body.blocks[entry].instructions = vec![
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
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(1)),
            ),
        ),
        Instruction::Assign(Local(3), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(1)))),
        Instruction::Assign(Local(4), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(1)))),
        Instruction::Assign(Local(5), Rvalue::Ref(Local(0), false)),
        Instruction::Assign(Local(6), Rvalue::Ref(Local(0), false)),
        Instruction::Phi(Local(0), vec![]),
        Instruction::Call(
            Some(Local(7)),
            "ext".into(),
            vec![Operand::Constant(Constant::Str("hi".into()))],
        ),
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(1)),
            ),
        ),
        Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
    ];
    body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));

    assert!(Gvn::run_changed(&mut body));
    Gvn::run(&mut body);
    assert!(matches!(
        body.blocks[entry].instructions[1],
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1))))
    ));
    assert!(matches!(
        body.blocks[entry].instructions[3],
        Instruction::Assign(Local(4), Rvalue::Use(Operand::Copy(Local(3))))
    ));
    assert!(matches!(
        body.blocks[entry].instructions[5],
        Instruction::Assign(Local(6), Rvalue::Use(Operand::Copy(Local(5))))
    ));
    // Float constants are not value-numbered
    let mut float_body = MirBody::new();
    float_body.locals.push(int_local("r"));
    let fe = float_body.entry;
    float_body.blocks[fe].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Float(1.5))),
    ));
    assert!(!Gvn::run_changed(&mut float_body));
}

#[test]
fn sroa_propagates_copies_across_instructions_and_terminators() {
    let mut body = MirBody::new();
    body.arg_count = 1;
    for i in 0..6 {
        body.locals.push(int_local(&format!("s{}", i)));
    }
    let entry = body.entry;
    body.blocks[entry].instructions = vec![
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
        Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(2)),
                Operand::Constant(Constant::Int(10)),
            ),
        ),
        Instruction::Assign(Local(4), Rvalue::Unary(UnOp::Neg, Operand::Move(Local(2)))),
        Instruction::Call(Some(Local(5)), "sink".into(), vec![Operand::Copy(Local(2))]),
        Instruction::Assert(Operand::Copy(Local(2)), "ok".into()),
        Instruction::StorageLive(Local(2)),
    ];
    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(2)),
        vec![(0, entry)],
        entry,
    ));

    assert!(Sroa::run_changed(&mut body));
    Sroa::run(&mut body);
    assert!(!Sroa::run_changed(&mut MirBody::new()));
    assert!(matches!(
        body.blocks[entry].terminator,
        Some(Terminator::SwitchInt(Operand::Copy(Local(1)), _, _))
    ));
}

#[test]
fn escape_and_inline_module_and_tco_work() {
    // Escape
    let mut esc_body = MirBody::new();
    esc_body.locals.push(int_local("r"));
    esc_body.locals.push(int_local("dead"));
    let ee = esc_body.entry;
    esc_body.blocks[ee].instructions = vec![
        Instruction::ZoneEnter("z".into()),
        Instruction::ZoneExit("z".into()),
        Instruction::StorageLive(Local(1)),
        Instruction::StorageDead(Local(1)),
    ];
    esc_body.blocks[ee].terminator = Some(Terminator::Return(None));
    assert!(Escape::run_changed(&mut esc_body));
    Escape::run(&mut esc_body);
    assert!(esc_body.blocks[ee].instructions.is_empty());

    // Inline::run_module + Tco::run_for_name + optimize_mir_module
    let mut leaf = MirBody::new();
    leaf.arg_count = 1;
    leaf.locals.push(int_local("ret"));
    leaf.locals.push(int_local("x"));
    leaf.locals.push(int_local("tmp"));
    let le = leaf.entry;
    leaf.blocks[le].instructions = vec![
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(1)),
            ),
        ),
        Instruction::Assign(Local(0), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(2)))),
        Instruction::Assign(Local(0), Rvalue::Ref(Local(1), false)),
        Instruction::Call(None, "noop".into(), vec![Operand::Copy(Local(1))]),
    ];
    leaf.blocks[le].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    let mut caller = MirBody::new();
    caller.arg_count = 1;
    caller.locals.push(int_local("ret"));
    caller.locals.push(int_local("n"));
    caller.locals.push(int_local("res"));
    let ce = caller.entry;
    caller.blocks[ce].instructions = vec![
        Instruction::Call(Some(Local(2)), "leaf".into(), vec![Operand::Copy(Local(1))]),
        Instruction::Call(
            Some(Local(0)),
            "caller".into(),
            vec![Operand::Copy(Local(2))],
        ),
    ];
    caller.blocks[ce].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    let mut bodies = vec![("leaf".to_string(), leaf), ("caller".to_string(), caller)];
    optimize_mir_module(&mut bodies);

    // Verify self-TCO converted caller's tail call into Goto(entry)
    assert!(matches!(
        bodies[1].1.blocks[bodies[1].1.entry].terminator,
        Some(Terminator::Goto(_))
    ));
    assert!(!Inline::run_module(&mut []));

    // Direct wrappers for remaining helpers
    let mut empty = MirBody::new();
    ConstFold::run(&mut empty);
    Dce::run(&mut empty);
    PipelineFusion::run(&mut empty);
    Licm::run(&mut empty);
    Inline::run(&mut empty);
    Tco::run(&mut empty);
    assert!(!Tco::run_for_name(&mut empty, "empty"));
}

#[test]
fn pass_manager_default_and_identity_pass_are_callable() {
    let pm = PassManager::<i32>::default();
    assert!(pm.passes.is_empty());

    let pass = IdentityPass;
    assert_eq!(<IdentityPass as Pass<i32>>::name(&pass), "identity");
    let mut ir = 7;
    assert!(!<IdentityPass as Pass<i32>>::run(&pass, &mut ir));
    assert_eq!(ir, 7);
}

#[test]
fn pass_manager_repeats_until_no_changes() {
    let mut pm = PassManager::<Vec<i32>>::new();
    pm.add(IncrementOnce(AtomicBool::new(false)));
    pm.add(IdentityPass);

    let mut ir = Vec::new();
    pm.run(&mut ir);
    assert_eq!(ir, vec![1]);
}

#[test]
fn cover_remaining_opt_branches() {
    // Sroa with Rvalue::Ref and Terminator::Return(None) / Abort
    let mut sroa_body = MirBody::new();
    sroa_body.locals.push(int_local("r"));
    sroa_body.locals.push(int_local("a"));
    sroa_body.locals.push(int_local("b"));
    sroa_body.locals.push(int_local("c"));
    let se = sroa_body.entry;
    sroa_body.blocks[se].instructions = vec![
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
        Instruction::Assign(Local(3), Rvalue::Ref(Local(0), false)),
    ];
    sroa_body.blocks[se].terminator = Some(Terminator::Return(None));
    let _ = Sroa::run_changed(&mut sroa_body);
    sroa_body.blocks[se].terminator = Some(Terminator::Abort);
    let _ = Sroa::run_changed(&mut sroa_body);

    // Escape with Phi, Call(Some), Assert
    let mut esc = MirBody::new();
    esc.locals.push(int_local("r"));
    esc.locals.push(int_local("p"));
    let ee = esc.entry;
    esc.blocks[ee].instructions = vec![
        Instruction::Phi(Local(1), vec![(ee, Local(0))]),
        Instruction::Call(Some(Local(0)), "f".into(), vec![]),
        Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
    ];
    let _ = Escape::run_changed(&mut esc);

    // Inline::run_changed with outgoing edge from dst and in_degree > 1 / self-loop
    let mut inl = MirBody::new();
    let e0 = inl.entry;
    let b1 = inl.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::StorageLive(Local(0))],
        terminator: Some(Terminator::Goto(e0)),
    });
    let b2 = inl.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    inl.blocks[e0].terminator = Some(Terminator::Goto(b1));
    inl.blocks.add_edge(e0, b1, ControlFlow::Unconditional);
    inl.blocks.add_edge(b1, b2, ControlFlow::Unconditional);
    assert!(Inline::run_changed(&mut inl));

    // Inline::run_changed skips self-loop and multi-pred
    let mut inl2 = MirBody::new();
    let e2 = inl2.entry;
    inl2.blocks[e2].terminator = Some(Terminator::Goto(e2));
    assert!(!Inline::run_changed(&mut inl2));

    // Tco::run_changed forwards Goto -> empty Return block
    let mut tco_b = MirBody::new();
    let te = tco_b.entry;
    let ret_blk = tco_b.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    tco_b.blocks[te].terminator = Some(Terminator::Goto(ret_blk));
    assert!(Tco::run_changed(&mut tco_b));

    // Inline::run_module with Operand::Move, Rvalue::Use, StorageLive
    let mut callee = MirBody::new();
    callee.arg_count = 1;
    callee.locals.push(int_local("ret"));
    callee.locals.push(int_local("x"));
    let ce = callee.entry;
    callee.blocks[ce].instructions = vec![
        Instruction::StorageLive(Local(0)),
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Move(Local(1)))),
    ];
    callee.blocks[ce].terminator = Some(Terminator::Return(Some(Operand::Move(Local(0)))));

    let mut caller = MirBody::new();
    caller.arg_count = 1;
    caller.locals.push(int_local("ret"));
    caller.locals.push(int_local("a"));
    let cle = caller.entry;
    caller.blocks[cle].instructions = vec![Instruction::Call(
        Some(Local(0)),
        "callee".into(),
        vec![Operand::Copy(Local(1))],
    )];
    caller.blocks[cle].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
    let mut mods = vec![("callee".into(), callee), ("caller".into(), caller)];
    assert!(Inline::run_module(&mut mods));
    assert!(!Tco::run_for_name(&mut mods[1].1, "other"));
}

#[test]
fn cover_final_opt_edge_cases() {
    // Gvn with Constant::Str and same-dst re-assignment
    let mut gvn_b = MirBody::new();
    gvn_b.locals.push(int_local("r"));
    gvn_b.locals.push(int_local("s"));
    let ge = gvn_b.entry;
    gvn_b.blocks[ge].instructions = vec![
        Instruction::Assign(
            Local(1),
            Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Str("k".into()))),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Str("k".into()))),
        ),
    ];
    let _ = Gvn::run_changed(&mut gvn_b);

    // Escape with mismatched ZoneEnter / ZoneExit
    let mut esc_b = MirBody::new();
    let ee = esc_b.entry;
    esc_b.blocks[ee].instructions = vec![
        Instruction::ZoneEnter("a".into()),
        Instruction::ZoneExit("b".into()),
    ];
    assert!(!Escape::run_changed(&mut esc_b));

    // Inline::run_changed with in_degree == 2
    let mut inl_b = MirBody::new();
    let e = inl_b.entry;
    let b1 = inl_b.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Goto(e)),
    });
    let shared = inl_b.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(None)),
    });
    inl_b.blocks[e].terminator = Some(Terminator::Goto(shared));
    inl_b.blocks[b1].terminator = Some(Terminator::Goto(shared));
    inl_b.blocks.add_edge(e, shared, ControlFlow::Unconditional);
    inl_b
        .blocks
        .add_edge(b1, shared, ControlFlow::Unconditional);
    assert!(!Inline::run_changed(&mut inl_b));

    // Inline::run_module with mismatched arg count & Tco::run_for_name with non-call last instr
    let mut leaf = MirBody::new();
    leaf.arg_count = 1;
    leaf.locals.push(int_local("r"));
    leaf.locals.push(int_local("x"));
    let le = leaf.entry;
    leaf.blocks[le].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let mut caller = MirBody::new();
    caller.locals.push(int_local("r"));
    let cle = caller.entry;
    caller.blocks[cle].instructions = vec![
        Instruction::Call(Some(Local(0)), "leaf".into(), vec![]),
        Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
    ];
    caller.blocks[cle].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
    let mut mods = vec![("leaf".into(), leaf), ("caller".into(), caller)];
    assert!(!Inline::run_module(&mut mods));
    assert!(!Tco::run_for_name(&mut mods[1].1, "caller"));
}

#[test]
fn cover_inline_empty_dst_and_void_call_and_tco_non_self() {
    // Inline::run_changed with empty dst (no instrs, no terminator)
    let mut empty_dst = MirBody::new();
    let e = empty_dst.entry;
    let dst = empty_dst.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    empty_dst.blocks[e].terminator = Some(Terminator::Goto(dst));
    empty_dst
        .blocks
        .add_edge(e, dst, ControlFlow::Unconditional);
    assert!(!Inline::run_changed(&mut empty_dst));

    // Inline::run_module with Call(None, ...)
    let mut leaf = MirBody::new();
    leaf.locals.push(int_local("r"));
    let le = leaf.entry;
    leaf.blocks[le].terminator = Some(Terminator::Return(None));

    let mut caller = MirBody::new();
    caller.locals.push(int_local("r"));
    let cle = caller.entry;
    caller.blocks[cle].instructions = vec![
        Instruction::Call(None, "leaf".into(), vec![]),
        Instruction::Call(Some(Local(0)), "other".into(), vec![]),
    ];
    caller.blocks[cle].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

    let mut mods = vec![("leaf".into(), leaf), ("caller".into(), caller)];
    assert!(Inline::run_module(&mut mods));
    assert!(!Tco::run_for_name(&mut mods[1].1, "caller"));
}

#[test]
fn licm_covers_multi_block_loop_and_non_assign_instrs() {
    let mut body = MirBody::new();
    body.locals.push(int_local("r"));
    body.locals.push(int_local("inv"));
    let pre = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        )],
        terminator: None,
    });
    let latch = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Call(None, "tick".into(), vec![])],
        terminator: Some(Terminator::Goto(header)),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks[header].terminator = Some(Terminator::Goto(latch));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);
    body.blocks
        .add_edge(header, latch, ControlFlow::Unconditional);
    body.blocks
        .add_edge(latch, header, ControlFlow::Unconditional);

    assert!(Licm::run_changed(&mut body));
}

#[test]
fn licm_4_block_loop_and_gvn_bool_constant() {
    let mut body = MirBody::new();
    body.locals.push(int_local("r"));
    body.locals.push(int_local("inv"));
    let pre = body.entry;
    let header = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let mid = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Constant(Constant::Int(1)),
                Operand::Constant(Constant::Int(2)),
            ),
        )],
        terminator: None,
    });
    let latch = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Goto(header)),
    });
    body.blocks[pre].terminator = Some(Terminator::Goto(header));
    body.blocks[header].terminator = Some(Terminator::Goto(mid));
    body.blocks[mid].terminator = Some(Terminator::Goto(latch));
    body.blocks
        .add_edge(pre, header, ControlFlow::Unconditional);
    body.blocks
        .add_edge(header, mid, ControlFlow::Unconditional);
    body.blocks.add_edge(mid, latch, ControlFlow::Unconditional);
    body.blocks
        .add_edge(latch, header, ControlFlow::Unconditional);
    assert!(Licm::run_changed(&mut body));

    let mut gvn_b = MirBody::new();
    gvn_b.locals.push(int_local("a"));
    gvn_b.locals.push(int_local("b"));
    let ge = gvn_b.entry;
    gvn_b.blocks[ge].instructions = vec![
        Instruction::Assign(
            Local(0),
            Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Bool(true))),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Bool(true))),
        ),
    ];
    assert!(Gvn::run_changed(&mut gvn_b));
}

#[test]
fn algebraic_simplify_handles_identities_and_annihilators() {
    use izel_opt::passes::AlgebraicSimplifyPass;

    let mut body = MirBody::new();
    for i in 0..12 {
        body.locals.push(int_local(&format!("v{i}")));
    }
    let entry = body.entry;
    let x = Operand::Copy(Local(0));
    let zero = Operand::Constant(Constant::Int(0));
    let one = Operand::Constant(Constant::Int(1));
    let two = Operand::Constant(Constant::Int(2));

    let cases = [
        (
            Local(1),
            Rvalue::Binary(BinOp::Add, x.clone(), zero.clone()),
        ),
        (
            Local(2),
            Rvalue::Binary(BinOp::Add, zero.clone(), x.clone()),
        ),
        (
            Local(3),
            Rvalue::Binary(BinOp::Sub, x.clone(), zero.clone()),
        ),
        (Local(4), Rvalue::Binary(BinOp::Mul, x.clone(), one.clone())),
        (Local(5), Rvalue::Binary(BinOp::Mul, one.clone(), x.clone())),
        (
            Local(6),
            Rvalue::Binary(BinOp::BitOr, x.clone(), zero.clone()),
        ),
        (
            Local(7),
            Rvalue::Binary(BinOp::BitXor, zero.clone(), x.clone()),
        ),
        (
            Local(8),
            Rvalue::Binary(BinOp::Mul, x.clone(), zero.clone()),
        ),
        (
            Local(9),
            Rvalue::Binary(BinOp::BitAnd, zero.clone(), x.clone()),
        ),
        (
            Local(10),
            Rvalue::Binary(BinOp::Add, x.clone(), two.clone()),
        ),
        (Local(11), Rvalue::Use(x.clone())),
    ];
    for (dst, rv) in cases {
        body.blocks[entry]
            .instructions
            .push(Instruction::Assign(dst, rv));
    }
    body.blocks[entry]
        .instructions
        .push(Instruction::StorageLive(Local(0)));

    let pass = AlgebraicSimplifyPass;
    assert_eq!(pass.name(), "algebraic_simplify");
    assert!(pass.run(&mut body));
    // Second run is a no-op (fixed point).
    assert!(!pass.run(&mut body));

    let instrs = &body.blocks[entry].instructions;
    for instr in &instrs[..7] {
        assert!(matches!(
            instr,
            Instruction::Assign(_, Rvalue::Use(Operand::Copy(Local(0))))
        ));
    }
    for instr in &instrs[7..9] {
        assert!(matches!(
            instr,
            Instruction::Assign(_, Rvalue::Use(Operand::Constant(Constant::Int(0))))
        ));
    }
    assert!(matches!(
        &instrs[9],
        Instruction::Assign(_, Rvalue::Binary(BinOp::Add, _, _))
    ));
}

#[test]
fn algebraic_simplify_handles_bitwise_self_shifts_and_div_rem_identities() {
    use izel_opt::passes::AlgebraicSimplifyPass;

    let mut body = MirBody::new();
    for i in 0..11 {
        body.locals.push(int_local(&format!("v{i}")));
    }
    body.locals.push(LocalData {
        name: "flt".into(),
        ty: Type::Prim(PrimType::F64),
    });
    let entry = body.entry;
    let x = Operand::Copy(Local(0));
    let xm = Operand::Move(Local(0));
    let f = Operand::Copy(Local(11));
    let zero = Operand::Constant(Constant::Int(0));
    let one = Operand::Constant(Constant::Int(1));

    body.blocks[entry].instructions = vec![
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(BinOp::BitXor, x.clone(), x.clone()),
        ),
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(BinOp::BitAnd, x.clone(), x.clone()),
        ),
        Instruction::Assign(Local(3), Rvalue::Binary(BinOp::BitOr, x.clone(), x.clone())),
        Instruction::Assign(Local(4), Rvalue::Binary(BinOp::Sub, x.clone(), x.clone())),
        Instruction::Assign(
            Local(5),
            Rvalue::Binary(BinOp::Shl, x.clone(), zero.clone()),
        ),
        Instruction::Assign(
            Local(6),
            Rvalue::Binary(BinOp::Shr, x.clone(), zero.clone()),
        ),
        Instruction::Assign(Local(7), Rvalue::Binary(BinOp::Div, x.clone(), one.clone())),
        Instruction::Assign(Local(8), Rvalue::Binary(BinOp::Rem, x.clone(), one.clone())),
        // Float self-sub must NOT fold to integer 0 (NaN - NaN != 0)
        Instruction::Assign(Local(11), Rvalue::Binary(BinOp::Sub, f.clone(), f.clone())),
        // Move operands must NOT be erased by self-op or annihilator rewrites
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(BinOp::BitXor, x.clone(), xm.clone()),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(BinOp::Mul, xm.clone(), zero.clone()),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(BinOp::Mul, zero.clone(), xm.clone()),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(BinOp::Rem, xm.clone(), one.clone()),
        ),
    ];

    assert!(AlgebraicSimplifyPass.run(&mut body));
    let instrs = &body.blocks[entry].instructions;
    assert!(matches!(
        &instrs[0],
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(0))))
    ));
    assert!(matches!(
        &instrs[1],
        Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        &instrs[2],
        Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        &instrs[3],
        Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(0))))
    ));
    assert!(matches!(
        &instrs[4],
        Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        &instrs[5],
        Instruction::Assign(Local(6), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        &instrs[6],
        Instruction::Assign(Local(7), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        &instrs[7],
        Instruction::Assign(Local(8), Rvalue::Use(Operand::Constant(Constant::Int(0))))
    ));
    assert!(matches!(
        &instrs[8],
        Instruction::Assign(Local(11), Rvalue::Binary(BinOp::Sub, _, _))
    ));
}

#[test]
fn const_fold_handles_int_bitwise_not_and_bool_eq_ne() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "u8_val".into(),
        ty: Type::Prim(PrimType::U8),
    });
    body.locals.push(LocalData {
        name: "eq_b".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "ne_b".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    let entry = body.entry;
    body.blocks[entry].instructions = vec![
        Instruction::Assign(
            Local(0),
            Rvalue::Unary(UnOp::Not, Operand::Constant(Constant::Int(0x0F))),
        ),
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Eq,
                Operand::Constant(Constant::Bool(true)),
                Operand::Constant(Constant::Bool(false)),
            ),
        ),
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Ne,
                Operand::Constant(Constant::Bool(true)),
                Operand::Constant(Constant::Bool(false)),
            ),
        ),
    ];

    assert!(ConstFold::run_changed(&mut body));
    let instrs = &body.blocks[entry].instructions;
    assert!(matches!(
        &instrs[0],
        Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(0xF0)))
        )
    ));
    assert!(matches!(
        &instrs[1],
        Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Bool(false)))
        )
    ));
    assert!(matches!(
        &instrs[2],
        Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Bool(true)))
        )
    ));
}

#[test]
fn algebraic_simplify_skips_non_integer_destinations() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "b".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "f".into(),
        ty: Type::Prim(PrimType::F64),
    });
    body.locals.push(LocalData {
        name: "b_out".into(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "f_out".into(),
        ty: Type::Prim(PrimType::F64),
    });
    let entry = body.entry;
    body.blocks[entry].instructions = vec![
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::BitXor,
                Operand::Copy(Local(0)),
                Operand::Copy(Local(0)),
            ),
        ),
        Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(0)),
            ),
        ),
    ];

    let changed = izel_opt::passes::AlgebraicSimplifyPass.run(&mut body);
    assert!(
        !changed,
        "AlgebraicSimplifyPass must not rewrite non-integer locals"
    );
}

#[test]
fn algebraic_strength_reduces_mul_and_unsigned_div_rem_by_power_of_two() {
    let mut body = MirBody::new();
    body.locals.push(LocalData {
        name: "signed_x".into(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "unsigned_x".into(),
        ty: Type::Prim(PrimType::U32),
    });
    body.locals.push(LocalData {
        name: "s_mul".into(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "s_div".into(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "s_rem".into(),
        ty: Type::Prim(PrimType::I32),
    });
    body.locals.push(LocalData {
        name: "u_mul".into(),
        ty: Type::Prim(PrimType::U32),
    });
    body.locals.push(LocalData {
        name: "u_div".into(),
        ty: Type::Prim(PrimType::U32),
    });
    body.locals.push(LocalData {
        name: "u_rem".into(),
        ty: Type::Prim(PrimType::U32),
    });
    let entry = body.entry;
    body.blocks[entry].instructions = vec![
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(8)),
            ),
        ),
        Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(8)),
            ),
        ),
        Instruction::Assign(
            Local(4),
            Rvalue::Binary(
                BinOp::Rem,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(8)),
            ),
        ),
        Instruction::Assign(
            Local(5),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Constant(Constant::Int(16)),
                Operand::Copy(Local(1)),
            ),
        ),
        Instruction::Assign(
            Local(6),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(16)),
            ),
        ),
        Instruction::Assign(
            Local(7),
            Rvalue::Binary(
                BinOp::Rem,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(16)),
            ),
        ),
    ];

    let changed = izel_opt::passes::AlgebraicSimplifyPass.run(&mut body);
    assert!(changed);
    let instrs = &body.blocks[entry].instructions;
    assert!(matches!(
        &instrs[0],
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Shl,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(3)),
            ),
        )
    ));
    assert!(matches!(
        &instrs[1],
        Instruction::Assign(
            Local(3),
            Rvalue::Binary(
                BinOp::Div,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(8)),
            ),
        )
    ));
    assert!(matches!(
        &instrs[2],
        Instruction::Assign(
            Local(4),
            Rvalue::Binary(
                BinOp::Rem,
                Operand::Copy(Local(0)),
                Operand::Constant(Constant::Int(8)),
            ),
        )
    ));
    assert!(matches!(
        &instrs[3],
        Instruction::Assign(
            Local(5),
            Rvalue::Binary(
                BinOp::Shl,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(4)),
            ),
        )
    ));
    assert!(matches!(
        &instrs[4],
        Instruction::Assign(
            Local(6),
            Rvalue::Binary(
                BinOp::Shr,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(4)),
            ),
        )
    ));
    assert!(matches!(
        &instrs[5],
        Instruction::Assign(
            Local(7),
            Rvalue::Binary(
                BinOp::BitAnd,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(15)),
            ),
        )
    ));
}

#[test]
fn const_fold_simplifies_constant_switch_int_to_goto() {
    let mut body = MirBody::new();
    let entry = body.entry;
    let then_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            1,
        ))))),
    });
    let else_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            0,
        ))))),
    });
    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Constant(Constant::Bool(true)),
        vec![(1, then_bb)],
        else_bb,
    ));
    body.blocks
        .add_edge(entry, then_bb, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, else_bb, ControlFlow::Conditional(false));

    let changed = izel_mir::optim::ConstFold::run_changed(&mut body);
    assert!(changed);
    assert!(matches!(
        body.blocks[entry].terminator,
        Some(Terminator::Goto(target)) if target == then_bb
    ));
    assert!(body.blocks.find_edge(entry, then_bb).is_some());
    assert!(body.blocks.find_edge(entry, else_bb).is_none());
}

#[test]
fn algebraic_strength_reduction_guards_mixed_types_and_boundaries() {
    use izel_mir::{BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue};
    use izel_opt::Pass;
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    let add_loc = |b: &mut MirBody, name: &str, ty: Type| -> Local {
        let id = Local(b.locals.len());
        b.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    };
    let x_i32 = add_loc(&mut body, "x_i32", Type::Prim(PrimType::I32));
    let x_u8 = add_loc(&mut body, "x_u8", Type::Prim(PrimType::U8));
    let dst_i64 = add_loc(&mut body, "dst_i64", Type::Prim(PrimType::I64));
    let dst_u32 = add_loc(&mut body, "dst_u32", Type::Prim(PrimType::U32));
    let dst_u8 = add_loc(&mut body, "dst_u8", Type::Prim(PrimType::U8));
    let bb = body.entry;

    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_i64,
        Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(x_i32),
            Operand::Constant(Constant::Int(1i128 << 32)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_u32,
        Rvalue::Binary(
            BinOp::Div,
            Operand::Copy(x_i32),
            Operand::Constant(Constant::Int(8)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_u32,
        Rvalue::Binary(
            BinOp::Rem,
            Operand::Copy(x_i32),
            Operand::Constant(Constant::Int(8)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_u8,
        Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(x_u8),
            Operand::Constant(Constant::Int(256)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_u8,
        Rvalue::Binary(
            BinOp::Div,
            Operand::Copy(x_u8),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    body.blocks[bb].instructions.push(Instruction::Assign(
        dst_u8,
        Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(x_u8),
            Operand::Constant(Constant::Int(-4)),
        ),
    ));

    assert!(!izel_opt::passes::AlgebraicSimplifyPass.run(&mut body));
}

#[test]
fn const_fold_switch_int_prunes_phi_and_collapses_parallel_edges() {
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
        Terminator,
    };
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    let add_loc = |b: &mut MirBody, name: &str| -> Local {
        let id = Local(b.locals.len());
        b.locals.push(LocalData {
            name: name.to_string(),
            ty: Type::Prim(PrimType::I32),
        });
        id
    };
    let v1 = add_loc(&mut body, "v1");
    let v2 = add_loc(&mut body, "v2");
    let phi_dst = add_loc(&mut body, "phi_dst");

    let entry = body.entry;
    let then_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let merge_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });

    // Two arms point to then_bb (parallel edges), otherwise points to merge_bb
    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Constant(Constant::Int(7)),
        vec![(7, then_bb), (8, then_bb)],
        merge_bb,
    ));
    body.blocks
        .add_edge(entry, then_bb, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, then_bb, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, merge_bb, ControlFlow::Conditional(false));

    body.blocks[then_bb].terminator = Some(Terminator::Goto(merge_bb));
    body.blocks
        .add_edge(then_bb, merge_bb, ControlFlow::Unconditional);

    body.blocks[merge_bb]
        .instructions
        .push(Instruction::Phi(phi_dst, vec![(then_bb, v1), (entry, v2)]));
    body.blocks[merge_bb].terminator = Some(Terminator::Return(Some(Operand::Copy(phi_dst))));

    assert!(izel_mir::optim::ConstFold::run_changed(&mut body));
    assert!(matches!(
        body.blocks[entry].terminator,
        Some(Terminator::Goto(t)) if t == then_bb
    ));
    let out_edges: Vec<_> = body.blocks.edges(entry).collect();
    assert_eq!(out_edges.len(), 1);
    assert!(matches!(out_edges[0].weight(), ControlFlow::Unconditional));

    // After pruning `(entry, v2)` from the Phi, the remaining single incoming
    // `(then_bb, v1)` is folded directly into a copy assignment.
    assert!(matches!(
        &body.blocks[merge_bb].instructions[0],
        Instruction::Assign(dst, Rvalue::Use(Operand::Copy(src))) if *dst == phi_dst && *src == v1
    ));
}

#[test]
fn const_fold_simplifies_trivial_and_uniform_constant_phis() {
    let mut body = MirBody::new();
    body.arg_count = 1;
    for name in [
        "arg0",
        "c1",
        "c2",
        "c3",
        "phi_const",
        "phi_copy",
        "phi_kept",
    ] {
        body.locals.push(int_local(name));
    }

    let entry = body.entry;
    let left = body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
        ],
        terminator: None,
    });
    let right = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        )],
        terminator: None,
    });
    let join = body.blocks.add_node(BasicBlock {
        instructions: vec![
            // Uniform constant across distinct locals -> folds to Constant::Int(42)
            Instruction::Phi(Local(4), vec![(left, Local(1)), (right, Local(2))]),
            // Trivial self-referencing single-value phi -> folds to Copy(Local(0))
            Instruction::Phi(Local(5), vec![(left, Local(0)), (right, Local(5))]),
            // Non-uniform values -> preserved as Phi
            Instruction::Phi(Local(6), vec![(left, Local(3)), (right, Local(2))]),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(6))))),
    });

    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, left)],
        right,
    ));
    body.blocks
        .add_edge(entry, left, ControlFlow::Conditional(true));
    body.blocks
        .add_edge(entry, right, ControlFlow::Conditional(false));
    body.blocks[left].terminator = Some(Terminator::Goto(join));
    body.blocks[right].terminator = Some(Terminator::Goto(join));
    body.blocks.add_edge(left, join, ControlFlow::Unconditional);
    body.blocks
        .add_edge(right, join, ControlFlow::Unconditional);

    assert!(ConstFold::run_changed(&mut body));
    assert!(matches!(
        body.blocks[join].instructions[0],
        Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(42))))
    ));
    assert!(matches!(
        body.blocks[join].instructions[1],
        Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(0))))
    ));
    assert!(matches!(
        body.blocks[join].instructions[2],
        Instruction::Phi(Local(6), ref incoming) if incoming.len() == 2
    ));
}

#[test]
fn dce_prunes_unreachable_predecessor_from_phi_and_enables_const_fold() {
    let mut body = MirBody::new();
    for name in ["ret", "live_val", "dead_val", "merged"] {
        body.locals.push(int_local(name));
    }

    let entry = body.entry;
    let dead_bb = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(2),
            Rvalue::Use(Operand::Constant(Constant::Int(999))),
        )],
        terminator: None,
    });
    let join = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Phi(
            Local(3),
            vec![(entry, Local(1)), (dead_bb, Local(2))],
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(3))))),
    });

    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Use(Operand::Constant(Constant::Int(123))),
    ));
    body.blocks[entry].terminator = Some(Terminator::Goto(join));
    body.blocks
        .add_edge(entry, join, ControlFlow::Unconditional);
    body.blocks[dead_bb].terminator = Some(Terminator::Goto(join));
    body.blocks
        .add_edge(dead_bb, join, ControlFlow::Unconditional);

    // Dce alone must clear dead_bb and prune (dead_bb, Local(2)) from join's Phi
    assert!(Dce::run_changed(&mut body));
    assert!(body.blocks[dead_bb].instructions.is_empty());
    assert!(body.blocks[dead_bb].terminator.is_none());
    assert!(matches!(
        &body.blocks[join].instructions[0],
        Instruction::Phi(Local(3), incoming) if incoming == &vec![(entry, Local(1))]
    ));

    // ConstFold then folds the single-incoming Phi directly to Constant::Int(123)
    assert!(ConstFold::run_changed(&mut body));
    assert!(matches!(
        body.blocks[join].instructions[0],
        Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(123))))
    ));
}

#[test]
fn const_fold_guards_non_ssa_parallel_and_mixed_type_phis() {
    // 1. Non-SSA loop accumulator Phi (def_count(dst) > 1): must NOT fold away self-ref.
    let mut loop_body = MirBody::new();
    loop_body.locals.push(int_local("c0"));
    loop_body.locals.push(int_local("acc"));
    let entry = loop_body.entry;
    let header = loop_body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let back = loop_body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Add,
                Operand::Copy(Local(1)),
                Operand::Constant(Constant::Int(1)),
            ),
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    loop_body.blocks[entry]
        .instructions
        .push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(0))),
        ));
    loop_body.blocks[entry].terminator = Some(Terminator::Goto(header));
    loop_body.blocks[header].instructions.push(Instruction::Phi(
        Local(1),
        vec![(entry, Local(0)), (back, Local(1))],
    ));
    loop_body.blocks[header].terminator = Some(Terminator::Goto(back));
    assert!(!ConstFold::run_changed(&mut loop_body));
    assert!(matches!(
        loop_body.blocks[header].instructions[0],
        Instruction::Phi(Local(1), _)
    ));

    // 2. Parallel Phi in same block where Phi(a, [(entry, b)]) reads another Phi's destination b: must NOT copy-fold.
    let mut par_body = MirBody::new();
    par_body.arg_count = 1;
    par_body.locals.push(int_local("arg"));
    par_body.locals.push(int_local("a"));
    par_body.locals.push(int_local("b"));
    let p_entry = par_body.entry;
    let p_join = par_body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Phi(Local(1), vec![(p_entry, Local(2))]),
            Instruction::Phi(Local(2), vec![(p_entry, Local(0))]),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    par_body.blocks[p_entry].terminator = Some(Terminator::Goto(p_join));
    let _ = ConstFold::run_changed(&mut par_body);
    assert!(matches!(
        par_body.blocks[p_join].instructions[0],
        Instruction::Phi(Local(1), _)
    ));

    // 3. Mixed-type Phi (dst: i64, incoming: i32): must NOT fold.
    let mut mix_body = MirBody::new();
    mix_body.locals.push(int_local("narrow"));
    mix_body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I64),
        name: "wide".to_string(),
    });
    let m_entry = mix_body.entry;
    let m_join = mix_body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Phi(Local(1), vec![(m_entry, Local(0))])],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    mix_body.blocks[m_entry]
        .instructions
        .push(Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(7))),
        ));
    mix_body.blocks[m_entry].terminator = Some(Terminator::Goto(m_join));
    assert!(!ConstFold::run_changed(&mut mix_body));
    assert!(matches!(
        mix_body.blocks[m_join].instructions[0],
        Instruction::Phi(Local(1), _)
    ));
}

#[test]
fn const_fold_guards_reversed_parallel_phi_and_mutated_arg_self_ref() {
    // 1. Reversed-order parallel Phi across multiple ConstFold passes:
    //    Phi(b, [(entry, arg)]); Phi(a, [(entry, b)]) — neither may fold and clobber b!
    let mut rev_body = MirBody::new();
    rev_body.arg_count = 1;
    rev_body.locals.push(int_local("arg"));
    rev_body.locals.push(int_local("a"));
    rev_body.locals.push(int_local("b"));
    let r_entry = rev_body.entry;
    let r_join = rev_body.blocks.add_node(BasicBlock {
        instructions: vec![
            Instruction::Phi(Local(2), vec![(r_entry, Local(0))]),
            Instruction::Phi(Local(1), vec![(r_entry, Local(2))]),
        ],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    rev_body.blocks[r_entry].terminator = Some(Terminator::Goto(r_join));
    assert!(!ConstFold::run_changed(&mut rev_body));
    assert!(!ConstFold::run_changed(&mut rev_body));
    assert!(matches!(
        rev_body.blocks[r_join].instructions[0],
        Instruction::Phi(Local(2), _)
    ));
    assert!(matches!(
        rev_body.blocks[r_join].instructions[1],
        Instruction::Phi(Local(1), _)
    ));

    // 2. Self-ref Phi whose non-self incoming local is a mutated function arg (def_count == 1):
    //    must NOT fold away the self-ref because arg is mutated in the body.
    let mut arg_body = MirBody::new();
    arg_body.arg_count = 1;
    arg_body.locals.push(int_local("arg"));
    arg_body.locals.push(int_local("loop_v"));
    let a_entry = arg_body.entry;
    let a_header = arg_body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: None,
    });
    let a_back = arg_body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(0),
            Rvalue::Use(Operand::Constant(Constant::Int(99))),
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
    });
    arg_body.blocks[a_entry].terminator = Some(Terminator::Goto(a_header));
    arg_body.blocks[a_header]
        .instructions
        .push(Instruction::Phi(
            Local(1),
            vec![(a_entry, Local(0)), (a_back, Local(1))],
        ));
    arg_body.blocks[a_header].terminator = Some(Terminator::Goto(a_back));
    assert!(!ConstFold::run_changed(&mut arg_body));
    assert!(matches!(
        arg_body.blocks[a_header].instructions[0],
        Instruction::Phi(Local(1), _)
    ));
}

#[test]
fn default_pipeline_includes_jump_thread_and_threads_diamond_branches() {
    let pm = default_mir_pass_manager();
    assert!(
        pm.passes.iter().any(|p| p.name() == "jump_thread"),
        "default_mir_pass_manager must include jump_thread"
    );

    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals.push(LocalData {
        name: "arg".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    body.locals.push(LocalData {
        name: "flag".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });

    let entry = body.entry;
    let bb_left = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        )],
        terminator: None,
    });
    let bb_right = body.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            Local(1),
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
            42,
        ))))),
    });
    let bb_else = body.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
            7,
        ))))),
    });

    body.blocks[entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(0)),
        vec![(1, bb_left)],
        bb_right,
    ));
    body.blocks[bb_left].terminator = Some(Terminator::Goto(bb_mid));
    body.blocks[bb_right].terminator = Some(Terminator::Goto(bb_mid));
    body.blocks[bb_mid].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(Local(1)),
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

    optimize_mir(&mut body);

    // After jump threading + CFG simplify + DCE, entry branches directly to return blocks.
    match &body.blocks[entry].terminator {
        Some(Terminator::SwitchInt(_, arms, otherwise)) => {
            let t_left = arms[0].1;
            let t_right = *otherwise;
            assert!(
                matches!(
                    body.blocks[t_left].terminator,
                    Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                        42
                    )))))
                ),
                "unexpected left target block: {:?}",
                body.blocks[t_left]
            );
            assert!(
                matches!(
                    body.blocks[t_right].terminator,
                    Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                        7
                    )))))
                ),
                "unexpected right target block: {:?}",
                body.blocks[t_right]
            );
        }
        other => panic!("expected SwitchInt at entry, got {other:?}"),
    }
}

#[test]
fn test_v0580_algebraic_zero_lhs_copy_and_move() {
    use izel_mir::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
    };
    use izel_opt::passes::AlgebraicSimplifyPass;
    use izel_opt::Pass;
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    body.arg_count = 1;
    body.locals = vec![
        LocalData {
            ty: Type::Prim(PrimType::I32),
            name: "x".into(),
        },
        LocalData {
            ty: Type::Prim(PrimType::I32),
            name: "a".into(),
        },
        LocalData {
            ty: Type::Prim(PrimType::I32),
            name: "b".into(),
        },
    ];
    body.blocks[body.entry].instructions = vec![
        Instruction::Assign(
            Local(1),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Constant(Constant::Int(0)),
                Operand::Copy(Local(0)),
            ),
        ),
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Constant(Constant::Int(0)),
                Operand::Move(Local(0)),
            ),
        ),
    ];
    body.blocks[body.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));

    let pass = AlgebraicSimplifyPass;
    let changed = pass.run(&mut body);
    assert!(changed);
    assert!(matches!(
        &body.blocks[body.entry].instructions[0],
        Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(0))))
    ));
    assert!(matches!(
        &body.blocks[body.entry].instructions[1],
        Instruction::Assign(
            Local(2),
            Rvalue::Binary(
                BinOp::Mul,
                Operand::Constant(Constant::Int(0)),
                Operand::Move(Local(0))
            )
        )
    ));
}

#[test]
fn test_v0590_algebraic_width_mismatch_rlib() {
    use izel_mir::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
    };
    use izel_opt::passes::AlgebraicSimplifyPass;
    use izel_typeck::type_system::{PrimType, Type};

    let mut body = MirBody::new();
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I32),
        name: "x32".to_string(),
    });
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I64),
        name: "dst64_and".to_string(),
    });
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I64),
        name: "dst64_add".to_string(),
    });
    let entry = body.entry;
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(1),
        Rvalue::Binary(
            BinOp::BitAnd,
            Operand::Copy(Local(0)),
            Operand::Copy(Local(0)),
        ),
    ));
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(2),
        Rvalue::Binary(
            BinOp::Add,
            Operand::Copy(Local(0)),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    body.blocks[entry].terminator = Some(Terminator::Return(None));

    let pass = AlgebraicSimplifyPass;
    assert!(!pass.run(&mut body));
}

#[test]
fn test_v0600_algebraic_non_int_constant_not_folded() {
    use izel_opt::passes::AlgebraicSimplifyPass;

    let mut body = MirBody::new();
    body.locals.push(LocalData {
        ty: Type::Prim(PrimType::I64),
        name: "dst".to_string(),
    });
    let entry = body.entry;
    body.blocks[entry].instructions.push(Instruction::Assign(
        Local(0),
        Rvalue::Binary(
            BinOp::Add,
            Operand::Constant(Constant::Bool(true)),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    body.blocks[entry].terminator = Some(Terminator::Return(None));

    let pass = AlgebraicSimplifyPass;
    assert!(!pass.run(&mut body));
}

#[test]
fn test_v0610_algebraic_width_mismatch_skips_cancel_and_annihilator() {
    use izel_opt::passes::AlgebraicSimplifyPass;

    let mut mir = MirBody::new();
    let l0 = Local(0);
    let l1 = Local(1);
    mir.locals.push(LocalData {
        name: "a".into(),
        ty: Type::Prim(PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "b".into(),
        ty: Type::Prim(PrimType::I64),
    });
    let b0 = mir.entry;
    mir.blocks[b0].instructions.push(Instruction::Assign(
        l1,
        Rvalue::Binary(BinOp::Sub, Operand::Copy(l0), Operand::Copy(l0)),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        l1,
        Rvalue::Binary(
            BinOp::Mul,
            Operand::Copy(l0),
            Operand::Constant(Constant::Int(0)),
        ),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        l1,
        Rvalue::Binary(
            BinOp::Rem,
            Operand::Copy(l0),
            Operand::Constant(Constant::Int(1)),
        ),
    ));
    let pass = AlgebraicSimplifyPass;
    assert!(!pass.run(&mut mir));
}

#[test]
fn v0960_opt_passes_handle_cast_and_array_rvalues() {
    use izel_mir::LocalData;
    use izel_opt::passes::{CopyPropPass, DsePass, JumpThreadPass, SccpPass};

    let mut mir = MirBody::new();
    let b0 = mir.entry;
    let mut add_l = |ty: Type, name: &str| {
        let id = Local(mir.locals.len());
        mir.locals.push(LocalData {
            name: name.to_string(),
            ty,
        });
        id
    };
    let l0 = add_l(Type::Prim(PrimType::I64), "l0");
    let l1 = add_l(Type::Prim(PrimType::I64), "l1");
    let l2 = add_l(Type::Prim(PrimType::I32), "l2");
    let l3 = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "l3");
    let dead_c = add_l(Type::Prim(PrimType::I32), "dc");
    let dead_a = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "da");

    mir.blocks[b0].instructions.push(Instruction::Assign(
        l0,
        Rvalue::Use(Operand::Constant(Constant::Int(5))),
    ));
    mir.blocks[b0]
        .instructions
        .push(Instruction::Assign(l1, Rvalue::Use(Operand::Copy(l0))));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        l2,
        Rvalue::Cast(Operand::Copy(l1), Type::Prim(PrimType::I32)),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        l3,
        Rvalue::Array(vec![Operand::Copy(l2), Operand::Constant(Constant::Int(9))]),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        dead_c,
        Rvalue::Cast(Operand::Copy(l1), Type::Prim(PrimType::I32)),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        dead_a,
        Rvalue::Array(vec![Operand::Copy(l2)]),
    ));
    mir.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(l3))));

    let _ = CopyPropPass.run(&mut mir);
    let _ = SccpPass.run(&mut mir);
    let _ = DsePass.run(&mut mir);
    let _ = JumpThreadPass.run(&mut mir);
}

#[test]
fn v0110_rlib_optimize_mir_module_without_inlining() {
    let mut leaf = MirBody::new();
    let e = leaf.entry;
    leaf.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
        1,
    )))));
    let mut bodies = vec![("leaf_only".to_string(), leaf)];
    izel_opt::optimize_mir_module(&mut bodies);
    assert_eq!(bodies.len(), 1);
}
