use izel_borrow::BorrowChecker;
use izel_mir::{Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn borrow_checker_accepts_copyable_value_flow() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let y = Local(1);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "y".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let block = mir.blocks.node_weight_mut(mir.entry).unwrap();
    block.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(10))),
    ));
    block
        .instructions
        .push(Instruction::Assign(y, Rvalue::Use(Operand::Copy(x))));

    let mut checker = BorrowChecker::new();
    assert!(checker.check(&mir).is_ok());
}

#[test]
fn borrow_checker_reports_use_after_move_for_non_copy_type() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let y = Local(1);
    let z = Local(2);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(1)),
    });
    mir.locals.push(LocalData {
        name: "y".to_string(),
        ty: Type::Adt(izel_resolve::DefId(1)),
    });
    mir.locals.push(LocalData {
        name: "z".to_string(),
        ty: Type::Adt(izel_resolve::DefId(1)),
    });

    let block = mir.blocks.node_weight_mut(mir.entry).unwrap();
    block.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    block
        .instructions
        .push(Instruction::Assign(y, Rvalue::Use(Operand::Move(x))));
    block
        .instructions
        .push(Instruction::Assign(z, Rvalue::Use(Operand::Move(x))));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("expected move-after-move error");
    assert!(errors
        .iter()
        .any(|e| e.contains("Use of uninitialized or moved variable: x")));
}

#[test]
fn reborrow_after_last_use_in_later_block_is_allowed() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let mut_ref = Local(1);
    let shared_ref = Local(2);
    let sink1 = Local(3);
    let sink2 = Local(4);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(7)),
    });
    mir.locals.push(LocalData {
        name: "mx".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(7))),
            true,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "sx".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(7))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "sink1".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(7))),
            true,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "sink2".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(7))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    let block1 = mir.entry;
    let block2 = mir.blocks.add_node(izel_mir::BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    mir.blocks
        .add_edge(block1, block2, izel_mir::ControlFlow::Unconditional);

    let b1 = mir.blocks.node_weight_mut(block1).unwrap();
    b1.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    b1.instructions
        .push(Instruction::Assign(mut_ref, Rvalue::Ref(x, true)));
    b1.instructions.push(Instruction::Assign(
        sink1,
        Rvalue::Use(Operand::Move(mut_ref)),
    ));
    b1.terminator = Some(izel_mir::Terminator::Goto(block2));

    let b2 = mir.blocks.node_weight_mut(block2).unwrap();
    b2.instructions
        .push(Instruction::Assign(shared_ref, Rvalue::Ref(x, false)));
    b2.instructions.push(Instruction::Assign(
        sink2,
        Rvalue::Use(Operand::Copy(shared_ref)),
    ));

    let mut checker = BorrowChecker::new();
    let result = checker.check(&mir);
    assert!(
        result.is_ok(),
        "reborrow after last use should be accepted, got: {:?}",
        result.err()
    );
}

#[test]
fn borrow_checker_reports_double_mutable_borrow_in_same_region() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let m1 = Local(1);
    let m2 = Local(2);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(10)),
    });
    mir.locals.push(LocalData {
        name: "m1".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(10))),
            true,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "m2".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(10))),
            true,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    bb.instructions
        .push(Instruction::Assign(m1, Rvalue::Ref(x, true)));
    bb.instructions
        .push(Instruction::Assign(m2, Rvalue::Ref(x, true)));

    let mut checker = BorrowChecker::default();
    let errors = checker
        .check(&mir)
        .expect_err("double mutable borrow should be rejected");
    assert!(errors.iter().any(|e| e.contains("mutable more than once")));
}

#[test]
fn borrow_checker_covers_zone_call_tracking_and_uninitialized_ref_paths() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let out = Local(1);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(11)),
    });
    mir.locals.push(LocalData {
        name: "out".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(11))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions
        .push(Instruction::ZoneEnter("arena".to_string()));
    bb.instructions.push(Instruction::Call(
        Some(out),
        "alloc_like".to_string(),
        vec![Operand::Constant(Constant::Int(1))],
    ));
    bb.instructions.push(Instruction::Phi(Local(0), vec![]));
    bb.instructions
        .push(Instruction::Assign(Local(1), Rvalue::Ref(x, false)));
    bb.instructions
        .push(Instruction::ZoneExit("arena".to_string()));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("uninitialized ref should be reported");
    assert!(errors
        .iter()
        .any(|e| e.contains("Cannot borrow uninitialized or moved variable: x")));
}

#[test]
fn borrow_checker_zone_enter_exit_without_payload_is_valid() {
    let mut mir = MirBody::new();
    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions
        .push(Instruction::ZoneEnter("arena".to_string()));
    bb.instructions
        .push(Instruction::ZoneExit("arena".to_string()));

    let mut checker = BorrowChecker::new();
    assert!(checker.check(&mir).is_ok());
}

#[test]
fn borrow_checker_ignores_mismatched_zone_exit_name() {
    let mut mir = MirBody::new();
    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions
        .push(Instruction::ZoneEnter("arena".to_string()));
    bb.instructions
        .push(Instruction::ZoneExit("other".to_string()));

    let mut checker = BorrowChecker::new();
    assert!(checker.check(&mir).is_ok());
}

#[test]
fn borrow_checker_zone_assign_pointer_path_is_valid() {
    let mut mir = MirBody::new();
    let p = Local(0);
    mir.locals.push(LocalData {
        name: "p".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(12))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions
        .push(Instruction::ZoneEnter("arena".to_string()));
    bb.instructions.push(Instruction::Assign(
        p,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    bb.instructions
        .push(Instruction::ZoneExit("arena".to_string()));

    let mut checker = BorrowChecker::new();
    assert!(checker.check(&mir).is_ok());
}

#[test]
fn borrow_checker_reports_move_while_borrow_is_live() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let r = Local(1);
    let sink = Local(2);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(13)),
    });
    mir.locals.push(LocalData {
        name: "r".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(13))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "sink".to_string(),
        ty: Type::Adt(izel_resolve::DefId(13)),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    bb.instructions
        .push(Instruction::Assign(r, Rvalue::Ref(x, false)));
    bb.instructions
        .push(Instruction::Assign(sink, Rvalue::Use(Operand::Move(x))));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("move while borrowed should be rejected");
    assert!(errors
        .iter()
        .any(|e| e.contains("Cannot move x because it is currently borrowed")));
}

#[test]
fn borrow_checker_reports_copy_of_non_copyable_type() {
    let mut mir = MirBody::new();
    let x = Local(0);
    let y = Local(1);

    mir.locals.push(LocalData {
        name: "x".to_string(),
        ty: Type::Adt(izel_resolve::DefId(14)),
    });
    mir.locals.push(LocalData {
        name: "y".to_string(),
        ty: Type::Adt(izel_resolve::DefId(14)),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    bb.instructions
        .push(Instruction::Assign(y, Rvalue::Use(Operand::Copy(x))));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("copying non-copyable type should be rejected");
    assert!(errors
        .iter()
        .any(|e| e.contains("Cannot copy non-copyable type")));
}

#[test]
fn borrow_checker_rejects_returning_reference_to_local() {
    let mut mir = MirBody::new();
    mir.arg_count = 1;
    let param = Local(0);
    let local_val = Local(1);
    let ref_local = Local(2);
    let copied_ref = Local(3);

    mir.locals.push(LocalData {
        name: "param".to_string(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "local_val".to_string(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "ref_local".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    mir.locals.push(LocalData {
        name: "copied_ref".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions.push(Instruction::Assign(
        local_val,
        Rvalue::Use(Operand::Constant(Constant::Int(42))),
    ));
    bb.instructions.push(Instruction::Assign(
        ref_local,
        Rvalue::Ref(local_val, false),
    ));
    bb.instructions.push(Instruction::Assign(
        copied_ref,
        Rvalue::Use(Operand::Copy(ref_local)),
    ));
    bb.terminator = Some(Terminator::Return(Some(Operand::Copy(copied_ref))));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("returning reference to local variable should be rejected");
    assert!(errors
        .iter()
        .any(|e| e.contains("Cannot return reference to local variable: local_val")));

    // Returning a reference to a parameter (index < arg_count) is permitted.
    let mut ok_mir = MirBody::new();
    ok_mir.arg_count = 1;
    ok_mir.locals.push(LocalData {
        name: "param".to_string(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
    });
    ok_mir.locals.push(LocalData {
        name: "ref_param".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Prim(izel_typeck::type_system::PrimType::I32)),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });
    let ok_bb = ok_mir.blocks.node_weight_mut(ok_mir.entry).unwrap();
    ok_bb
        .instructions
        .push(Instruction::Assign(Local(1), Rvalue::Ref(param, false)));
    ok_bb.terminator = Some(Terminator::Return(Some(Operand::Move(Local(1)))));

    let mut ok_checker = BorrowChecker::new();
    assert!(ok_checker.check(&ok_mir).is_ok());
}

#[test]
fn borrow_checker_rejects_reuse_after_move_out_of_shape_field() {
    let mut mir = MirBody::new();
    let shape_field = Local(0);
    let moved_to = Local(1);
    let second_use = Local(2);

    mir.locals.push(LocalData {
        name: "user.name".to_string(),
        ty: Type::Adt(izel_resolve::DefId(42)),
    });
    mir.locals.push(LocalData {
        name: "moved_to".to_string(),
        ty: Type::Adt(izel_resolve::DefId(42)),
    });
    mir.locals.push(LocalData {
        name: "second_use".to_string(),
        ty: Type::Adt(izel_resolve::DefId(42)),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions.push(Instruction::Assign(
        shape_field,
        Rvalue::Use(Operand::Constant(Constant::Str("izel".to_string()))),
    ));
    bb.instructions.push(Instruction::Assign(
        moved_to,
        Rvalue::Use(Operand::Move(shape_field)),
    ));
    bb.instructions.push(Instruction::Assign(
        second_use,
        Rvalue::Use(Operand::Move(shape_field)),
    ));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("reusing moved shape field should be rejected");
    assert!(errors
        .iter()
        .any(|e| e.contains("Use of uninitialized or moved variable: user.name")));
}

#[test]
fn borrow_checker_rejects_passing_zone_slice_to_tide_flow() {
    let mut mir = MirBody::new();
    let slice_buf = Local(0);
    let slice_ref = Local(1);
    let non_zone = Local(2);

    mir.locals.push(LocalData {
        name: "zone_buf".to_string(),
        ty: Type::Adt(izel_resolve::DefId(55)),
    });
    mir.locals.push(LocalData {
        name: "zone_slice".to_string(),
        ty: Type::Pointer(
            Box::new(Type::Adt(izel_resolve::DefId(55))),
            false,
            izel_typeck::type_system::Lifetime::Anonymous(0),
        ),
    });

    mir.locals.push(LocalData {
        name: "non_zone".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let bb = mir.blocks.node_weight_mut(mir.entry).unwrap();
    bb.instructions
        .push(Instruction::ZoneEnter("scratch".to_string()));
    bb.instructions.push(Instruction::Assign(
        slice_buf,
        Rvalue::Use(Operand::Constant(Constant::Int(10))),
    ));
    bb.instructions.push(Instruction::Assign(
        slice_ref,
        Rvalue::Ref(slice_buf, false),
    ));
    bb.instructions.push(Instruction::Assign(
        non_zone,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    bb.instructions
        .push(Instruction::ZoneEnter("empty_zone".to_string()));
    bb.instructions.push(Instruction::Call(
        None,
        "tide_spawn".to_string(),
        vec![Operand::Copy(non_zone)],
    ));
    bb.instructions
        .push(Instruction::ZoneExit("empty_zone".to_string()));
    bb.instructions.push(Instruction::Call(
        None,
        "tide_spawn".to_string(),
        vec![Operand::Copy(slice_ref)],
    ));
    bb.instructions
        .push(Instruction::ZoneExit("scratch".to_string()));

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("passing zone slice to tide flow should be rejected");
    assert!(errors
        .iter()
        .any(|e| e.contains("Cannot pass zone-allocated data to background flow 'tide_spawn'")));
}

#[test]
fn borrow_checker_allows_move_in_one_branch_and_use_in_sibling_branch() {
    use izel_mir::{BasicBlock, ControlFlow, Terminator};

    let mut mir = MirBody::new();
    let cond = Local(0);
    let owned = Local(1);
    let sink_then = Local(2);
    let sink_else = Local(3);

    mir.arg_count = 1;
    mir.locals.push(LocalData {
        name: "cond".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    mir.locals.push(LocalData {
        name: "owned".to_string(),
        ty: Type::Adt(izel_resolve::DefId(70)),
    });
    mir.locals.push(LocalData {
        name: "sink_then".to_string(),
        ty: Type::Adt(izel_resolve::DefId(70)),
    });
    mir.locals.push(LocalData {
        name: "sink_else".to_string(),
        ty: Type::Adt(izel_resolve::DefId(70)),
    });

    let entry = mir.entry;
    let then_bb = mir.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            sink_then,
            Rvalue::Use(Operand::Move(owned)),
        )],
        terminator: Some(Terminator::Return(None)),
    });
    let else_bb = mir.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            sink_else,
            Rvalue::Use(Operand::Move(owned)),
        )],
        terminator: Some(Terminator::Return(None)),
    });

    {
        let bb = mir.blocks.node_weight_mut(entry).unwrap();
        bb.instructions.push(Instruction::Assign(
            owned,
            Rvalue::Use(Operand::Constant(Constant::Int(1))),
        ));
        bb.terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, then_bb)],
            else_bb,
        ));
    }
    mir.blocks
        .add_edge(entry, then_bb, ControlFlow::Unconditional);
    mir.blocks
        .add_edge(entry, else_bb, ControlFlow::Unconditional);

    let mut checker = BorrowChecker::new();
    assert!(
        checker.check(&mir).is_ok(),
        "sibling branches should each be able to move owned independently"
    );
}

#[test]
fn borrow_checker_rejects_partial_branch_initialization_at_join() {
    use izel_mir::{BasicBlock, ControlFlow, Terminator};

    let mut mir = MirBody::new();
    let cond = Local(0);
    let maybe_init = Local(1);
    let out = Local(2);

    mir.arg_count = 1;
    mir.locals.push(LocalData {
        name: "cond".to_string(),
        ty: Type::Prim(PrimType::Bool),
    });
    mir.locals.push(LocalData {
        name: "maybe_init".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "out".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    let entry = mir.entry;
    let then_bb = mir.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            maybe_init,
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        )],
        terminator: None,
    });
    let else_bb = mir.blocks.add_node(BasicBlock {
        instructions: Vec::new(),
        terminator: None,
    });
    let join_bb = mir.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            out,
            Rvalue::Use(Operand::Copy(maybe_init)),
        )],
        terminator: Some(Terminator::Return(Some(Operand::Copy(out)))),
    });

    {
        let bb = mir.blocks.node_weight_mut(entry).unwrap();
        bb.terminator = Some(Terminator::SwitchInt(
            Operand::Copy(cond),
            vec![(1, then_bb)],
            else_bb,
        ));
    }
    mir.blocks.node_weight_mut(then_bb).unwrap().terminator = Some(Terminator::Goto(join_bb));
    mir.blocks.node_weight_mut(else_bb).unwrap().terminator = Some(Terminator::Goto(join_bb));
    mir.blocks
        .add_edge(entry, then_bb, ControlFlow::Unconditional);
    mir.blocks
        .add_edge(entry, else_bb, ControlFlow::Unconditional);
    mir.blocks
        .add_edge(then_bb, join_bb, ControlFlow::Unconditional);
    mir.blocks
        .add_edge(else_bb, join_bb, ControlFlow::Unconditional);

    let mut checker = BorrowChecker::new();
    let errors = checker
        .check(&mir)
        .expect_err("use at join when only one branch initializes should fail");
    assert!(errors
        .iter()
        .any(|e| e.contains("Use of uninitialized or moved variable: maybe_init")));
}

#[test]
fn borrow_checker_resets_errors_between_functions() {
    let mut bad_mir = MirBody::new();
    let x = Local(0);
    let y = Local(1);
    let z = Local(2);
    for name in ["x", "y", "z"] {
        bad_mir.locals.push(LocalData {
            name: name.to_string(),
            ty: Type::Adt(izel_resolve::DefId(1)),
        });
    }
    let block = bad_mir.blocks.node_weight_mut(bad_mir.entry).unwrap();
    block.instructions.push(Instruction::Assign(
        x,
        Rvalue::Use(Operand::Constant(Constant::Int(1))),
    ));
    block
        .instructions
        .push(Instruction::Assign(y, Rvalue::Use(Operand::Move(x))));
    block
        .instructions
        .push(Instruction::Assign(z, Rvalue::Use(Operand::Move(x))));

    let mut good_mir = MirBody::new();
    let a = Local(0);
    good_mir.locals.push(LocalData {
        name: "a".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    good_mir
        .blocks
        .node_weight_mut(good_mir.entry)
        .unwrap()
        .instructions
        .push(Instruction::Assign(
            a,
            Rvalue::Use(Operand::Constant(Constant::Int(42))),
        ));

    let mut checker = BorrowChecker::new();
    assert!(checker.check(&bad_mir).is_err());
    assert!(checker.check(&good_mir).is_ok());
}

#[test]
fn borrow_checker_covers_unary_rvalue_and_entry_loop_paths() {
    use izel_mir::{BasicBlock, UnOp};
    let mut mir = MirBody::new();
    mir.arg_count = 1;
    let p = Local(0);
    let neg_p = Local(1);
    mir.locals.push(LocalData {
        name: "p".to_string(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
    });
    mir.locals.push(LocalData {
        name: "neg_p".to_string(),
        ty: Type::Prim(izel_typeck::type_system::PrimType::I32),
    });

    let exit = mir.blocks.add_node(BasicBlock {
        instructions: vec![],
        terminator: Some(Terminator::Return(Some(Operand::Copy(p)))),
    });
    let loop_blk = mir.blocks.add_node(BasicBlock {
        instructions: vec![Instruction::Assign(
            neg_p,
            Rvalue::Unary(UnOp::Neg, Operand::Copy(p)),
        )],
        terminator: Some(Terminator::Goto(mir.entry)),
    });
    // Loop back to mir.entry so mir.entry has a predecessor in definite-init join.
    mir.blocks[mir.entry].terminator = Some(Terminator::SwitchInt(
        Operand::Copy(p),
        vec![(1, loop_blk)],
        exit,
    ));

    let mut checker = BorrowChecker::new();
    assert!(
        checker.check(&mir).is_ok(),
        "expected unary and entry-loop MIR to pass borrow check"
    );
}

#[test]
fn borrow_checker_treats_witness_of_non_copy_adt_as_copyable() {
    use izel_typeck::type_system::BuiltinWitness;

    let mut mir = MirBody::new();
    let w_custom = Local(0);
    let w_builtin = Local(1);
    let out = Local(2);

    mir.locals.push(LocalData {
        name: "w_custom".to_string(),
        ty: Type::Witness(Box::new(Type::Adt(izel_resolve::DefId(99)))),
    });
    mir.locals.push(LocalData {
        name: "w_builtin".to_string(),
        ty: Type::BuiltinWitness(
            BuiltinWitness::NonZero,
            Box::new(Type::Adt(izel_resolve::DefId(99))),
        ),
    });
    mir.locals.push(LocalData {
        name: "out".to_string(),
        ty: Type::Prim(PrimType::I32),
    });

    mir.blocks[mir.entry].instructions.push(Instruction::Call(
        Some(w_custom),
        "make_witness".to_string(),
        vec![],
    ));
    mir.blocks[mir.entry].instructions.push(Instruction::Call(
        Some(w_builtin),
        "make_nonzero".to_string(),
        vec![],
    ));
    // Reusing both witness tokens multiple times must succeed even when inner type is a non-Copy ADT
    mir.blocks[mir.entry].instructions.push(Instruction::Call(
        Some(out),
        "use_witness".to_string(),
        vec![Operand::Copy(w_custom), Operand::Copy(w_builtin)],
    ));
    mir.blocks[mir.entry].instructions.push(Instruction::Call(
        Some(out),
        "use_witness".to_string(),
        vec![Operand::Copy(w_custom), Operand::Copy(w_builtin)],
    ));
    mir.blocks[mir.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(out))));

    let mut checker = BorrowChecker::new();
    assert!(
        checker.check(&mir).is_ok(),
        "erased Witness<T> tokens must always be copyable"
    );
}

#[test]
fn v0960_borrow_checks_cast_and_array_rvalues() {
    let mut mir = MirBody::new();
    let s1 = Local(0);
    let s2 = Local(1);
    let cast_dst = Local(2);
    let arr_dst = Local(3);
    mir.locals.push(LocalData {
        name: "s1".to_string(),
        ty: Type::Prim(PrimType::Str),
    });
    mir.locals.push(LocalData {
        name: "s2".to_string(),
        ty: Type::Prim(PrimType::Str),
    });
    mir.locals.push(LocalData {
        name: "c".to_string(),
        ty: Type::Prim(PrimType::Str),
    });
    mir.locals.push(LocalData {
        name: "a".to_string(),
        ty: Type::Slice(Box::new(Type::Prim(PrimType::Str))),
    });
    mir.blocks[mir.entry].instructions.push(Instruction::Assign(
        s1,
        Rvalue::Use(Operand::Constant(Constant::Str("hi".to_string()))),
    ));
    mir.blocks[mir.entry].instructions.push(Instruction::Assign(
        s2,
        Rvalue::Use(Operand::Constant(Constant::Str("yo".to_string()))),
    ));
    mir.blocks[mir.entry].instructions.push(Instruction::Assign(
        cast_dst,
        Rvalue::Cast(Operand::Move(s1), Type::Prim(PrimType::I32)),
    ));
    mir.blocks[mir.entry].instructions.push(Instruction::Assign(
        arr_dst,
        Rvalue::Array(vec![Operand::Move(s2), Operand::Copy(cast_dst)]),
    ));
    mir.blocks[mir.entry].terminator = Some(Terminator::Return(Some(Operand::Move(arr_dst))));
    let mut checker = BorrowChecker::new();
    assert!(checker.check(&mir).is_ok());

    let mut bad = MirBody::new();
    let u = Local(0);
    let d1 = Local(1);
    let d2 = Local(2);
    let non_copy = Type::Slice(Box::new(Type::Prim(PrimType::I32)));
    bad.locals.push(LocalData {
        name: "u".to_string(),
        ty: non_copy.clone(),
    });
    bad.locals.push(LocalData {
        name: "d1".to_string(),
        ty: non_copy.clone(),
    });
    bad.locals.push(LocalData {
        name: "d2".to_string(),
        ty: Type::Slice(Box::new(non_copy)),
    });
    bad.blocks[bad.entry].instructions.push(Instruction::Assign(
        u,
        Rvalue::Use(Operand::Constant(Constant::Str("x".to_string()))),
    ));
    bad.blocks[bad.entry].instructions.push(Instruction::Assign(
        d1,
        Rvalue::Cast(Operand::Move(u), Type::Prim(PrimType::I32)),
    ));
    bad.blocks[bad.entry].instructions.push(Instruction::Assign(
        d2,
        Rvalue::Array(vec![Operand::Move(u)]),
    ));
    bad.blocks[bad.entry].terminator = Some(Terminator::Return(None));
    let mut checker2 = BorrowChecker::new();
    assert!(checker2.check(&bad).is_err());
}

#[test]
fn test_v0970_borrow_rejects_multi_move_in_array_rvalue() {
    use izel_mir::*;
    use izel_typeck::type_system::{PrimType, Type};
    let mut mir = MirBody::new();
    let s = Local(0);
    let dst = Local(1);
    mir.locals.push(LocalData {
        name: "s".to_string(),
        ty: Type::Slice(Box::new(Type::Prim(PrimType::I32))),
    });
    mir.locals.push(LocalData {
        name: "arr".to_string(),
        ty: Type::Slice(Box::new(Type::Slice(Box::new(Type::Prim(PrimType::I32))))),
    });
    mir.blocks[mir.entry]
        .instructions
        .push(Instruction::Assign(s, Rvalue::Array(vec![])));
    mir.blocks[mir.entry].instructions.push(Instruction::Assign(
        dst,
        Rvalue::Array(vec![Operand::Move(s), Operand::Move(s)]),
    ));
    let mut checker = izel_borrow::BorrowChecker::new();
    let errs = checker.check(&mir).unwrap_err();
    assert!(
        errs.iter().any(|e| e.contains("uninitialized or moved")),
        "expected multi-move error in Rvalue::Array, got {:?}",
        errs
    );
}

#[test]
fn test_v0111_rlib_zone_escape_via_phi_and_derived_alias() {
    use izel_mir::{
        BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
        Terminator,
    };
    use izel_typeck::type_system::{Lifetime, PrimType, Type};

    let mut mir = MirBody::new();
    let ptr_ty = Type::Pointer(Box::new(Type::Prim(PrimType::I32)), false, Lifetime::Static);
    let z_loc = Local(0);
    let p_loc = Local(1);
    let other_loc = Local(2);
    mir.locals.push(LocalData {
        name: "z".into(),
        ty: ptr_ty.clone(),
    });
    mir.locals.push(LocalData {
        name: "p".into(),
        ty: ptr_ty.clone(),
    });
    mir.locals.push(LocalData {
        name: "other".into(),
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
    let b_unreach = mir.blocks.add_node(BasicBlock {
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
    assert!(bc
        .check(&mir)
        .unwrap_err()
        .iter()
        .any(|e| e.contains("escapes zone 'z_phi'")));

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
    assert!(bc2
        .check(&mir2)
        .unwrap_err()
        .iter()
        .any(|e| e.contains("escapes zone 'z_alias'")));
}
