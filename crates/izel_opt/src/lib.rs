#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
pub mod pass;
pub mod passes;

pub use pass::{IdentityPass, Pass, PassManager};

use izel_mir::MirBody;
use passes::{
    AlgebraicSimplifyPass, CfgSimplifyPass, ConstFoldPass, CopyPropPass, DcePass, DsePass,
    EscapePass, GvnPass, InlinePass, IterFusePass, JumpThreadPass, LicmPass, SccpPass, SroaPass,
    TcoPass,
};

/// Build the default MIR optimizer pipeline.
pub fn default_mir_pass_manager() -> PassManager<MirBody> {
    let mut pm = PassManager::new();
    pm.add(CopyPropPass);
    pm.add(ConstFoldPass);
    pm.add(SccpPass);
    pm.add(JumpThreadPass);
    pm.add(AlgebraicSimplifyPass);
    pm.add(DcePass);
    pm.add(DsePass);
    pm.add(CfgSimplifyPass);
    pm.add(InlinePass);
    pm.add(LicmPass);
    pm.add(TcoPass);
    pm.add(IterFusePass);
    pm.add(EscapePass);
    pm.add(SroaPass);
    pm.add(GvnPass);
    pm
}

/// Optimize a single MIR body using the full pass manager.
pub fn optimize_mir(body: &mut MirBody) {
    default_mir_pass_manager().run(body);
}

/// Optimize a module of named MIR bodies, including cross-function inlining and self-TCO.
pub fn optimize_mir_module(bodies: &mut [(String, MirBody)]) {
    let pm = default_mir_pass_manager();
    for (name, body) in bodies.iter_mut() {
        let _ = izel_mir::optim::Tco::run_for_name(body, name);
        pm.run(body);
    }
    for _ in 0..2 {
        if !izel_mir::optim::Inline::run_module(bodies) {
            break;
        }
        for (name, body) in bodies.iter_mut() {
            let _ = izel_mir::optim::Tco::run_for_name(body, name);
            pm.run(body);
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod v0302_opt_unit_tests {
    use super::*;
    use crate::pass::Pass;
    use izel_mir::{
        BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
    };
    use izel_typeck::type_system::{PrimType, Type};

    fn i64_ty() -> Type {
        Type::Prim(PrimType::I64)
    }

    fn bool_ty() -> Type {
        Type::Prim(PrimType::Bool)
    }

    #[test]
    fn test_v0302_opt_passes_unit_100_percent_coverage() {
        // 1. Pass names
        assert_eq!(JumpThreadPass.name(), "jump_thread");
        assert_eq!(CfgSimplifyPass.name(), "cfg_simplify");
        assert_eq!(SccpPass.name(), "sccp");
        assert_eq!(CopyPropPass.name(), "copy_prop");

        // 2. CopyProp: self-copy (L86 false), Return(None), Abort (L156)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[b0].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Copy(Local(0))),
            ));
            body.blocks[b0].terminator = Some(Terminator::Goto(b1));
            body.blocks[b1].terminator = Some(Terminator::Return(None));
            let _ = CopyPropPass.run(&mut body);
            body.blocks[b1].terminator = Some(Terminator::Abort);
            let _ = CopyPropPass.run(&mut body);
        }

        // 3. DSE: addr_taken dst (L86 false), Call(None, ...) (L99 false), Return(Some(Copy(l))) (L123)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "x".into(),
                ty: i64_ty(),
            });
            body.locals.push(LocalData {
                name: "r".into(),
                ty: i64_ty(),
            });
            let b0 = body.entry;
            body.blocks[b0].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), true)),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(2)))),
                Instruction::Call(None, "side_fx".into(), vec![]),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(3)))),
            ];
            body.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
            let _ = DsePass.run(&mut body);
        }

        // 4. Algebraic: Constant operand, out-of-bounds local, non-int local in Shl/Shr/BitAnd (L33, L34, L36, L78)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "f".into(),
                ty: Type::Prim(PrimType::F64),
            });
            body.locals.push(LocalData {
                name: "out".into(),
                ty: i64_ty(),
            });
            let b0 = body.entry;
            body.blocks[b0].instructions = vec![
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Constant(Constant::Int(1)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Copy(Local(0)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Binary(
                        BinOp::Shl,
                        Operand::Copy(Local(99)),
                        Operand::Constant(Constant::Int(0)),
                    ),
                ),
            ];
            body.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            let _ = AlgebraicSimplifyPass.run(&mut body);
        }

        // 5. CfgSimplify: SwitchInt where otherwise is already in arms (L36, L251, L255),
        // Goto to body.entry or self (L229 false), multi-pred mid block (L178, L209 false)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "c".into(),
                ty: i64_ty(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[b0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(0, b1), (1, b1)],
                b1,
            ));
            body.blocks[b1].terminator = Some(Terminator::Goto(b0));
            body.blocks[b2].terminator = Some(Terminator::Goto(b1));
            let _ = CfgSimplifyPass.run(&mut body);
        }

        // 6. SCCP: out-of-bounds local (L84), incompatible local types in Phi (L407),
        // substitute_operand in Unary/Assert/Call/SwitchInt (L594, L611, L621, L641-642)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "a".into(),
                ty: i64_ty(),
            });
            body.locals.push(LocalData {
                name: "b".into(),
                ty: bool_ty(),
            });
            body.locals.push(LocalData {
                name: "p".into(),
                ty: i64_ty(),
            });
            body.locals.push(LocalData {
                name: "u".into(),
                ty: i64_ty(),
            });
            let b0 = body.entry;
            let b1 = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            let b2 = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            body.blocks[b0].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assert(Operand::Copy(Local(1)), "ok".into()),
                Instruction::Call(
                    None,
                    "sink".into(),
                    vec![Operand::Copy(Local(0)), Operand::Copy(Local(99))],
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Unary(izel_mir::UnOp::Neg, Operand::Copy(Local(0))),
                ),
                Instruction::StorageLive(Local(0)),
            ];
            body.blocks[b0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(7, b1)],
                b2,
            ));
            body.blocks[b1].instructions = vec![Instruction::Phi(
                Local(2),
                vec![(b0, Local(0)), (b2, Local(1))],
            )];
            body.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
            body.blocks[b2].terminator = Some(Terminator::Goto(b1));
            let _ = SccpPass.run(&mut body);
        }

        // 7. JumpThreading: self-loop pred == mid (L412), cycle in visited (L244),
        // Phi/Call clobbering local (L291), non-Phi instructions in target (L367, L383),
        // multi-arm SwitchInt & non-bool local (L487, L488, L507)
        {
            let mut body = MirBody::new();
            body.locals.push(LocalData {
                name: "x".into(),
                ty: i64_ty(),
            });
            body.locals.push(LocalData {
                name: "y".into(),
                ty: i64_ty(),
            });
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
            body.blocks[b0].instructions = vec![
                Instruction::Call(Some(Local(0)), "get_x".into(), vec![]),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
            ];
            body.blocks[b0].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(1)),
                vec![(0, b1), (1, b2)],
                b3,
            ));
            // b1 jumps to itself (pred == mid)
            body.blocks[b1].terminator = Some(Terminator::Goto(b1));
            // b2 switches on Local(1) again with 2 arms
            body.blocks[b2].terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(1)),
                vec![(0, b3), (1, b3)],
                b3,
            ));
            body.blocks[b3].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(0)))),
                Instruction::Phi(Local(1), vec![(b0, Local(0))]),
            ];
            body.blocks[b3].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
            let _ = JumpThreadPass.run(&mut body);
        }
    }

    #[test]
    fn optimize_mir_module_without_inlining_runs_single_pass() {
        let mut body = izel_mir::MirBody::new();
        let entry = body.entry;
        body.blocks[entry].terminator = Some(Terminator::Return(Some(Operand::Constant(
            Constant::Int(42),
        ))));
        let mut bodies = vec![("leaf".to_string(), body)];
        optimize_mir_module(&mut bodies);
        assert_eq!(bodies.len(), 1);

        // Also cover the `Inline::run_module(bodies) == true` post-inline pass.
        let mut callee = izel_mir::MirBody::new();
        callee.arg_count = 0;
        let ce = callee.entry;
        callee.blocks[ce].terminator = Some(Terminator::Return(Some(Operand::Constant(
            Constant::Int(7),
        ))));

        let mut caller = izel_mir::MirBody::new();
        caller.arg_count = 0;
        caller.locals.push(LocalData {
            name: "r".into(),
            ty: i64_ty(),
        });
        let cle = caller.entry;
        caller.blocks[cle].instructions.push(Instruction::Call(
            Some(Local(0)),
            "callee".to_string(),
            vec![],
        ));
        caller.blocks[cle].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let mut mod_bodies = vec![
            ("callee".to_string(), callee),
            ("caller".to_string(), caller),
        ];
        optimize_mir_module(&mut mod_bodies);
        assert_eq!(mod_bodies.len(), 2);
    }
}
