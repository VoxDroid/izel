use izel_mir::optim::{Dce, Licm, PipelineFusion, SelfRecInline};
use izel_mir::BinOp;
use izel_mir::{
    BasicBlock, ControlFlow, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn wave10_mir_rlib_optim_branches() {
    {
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        let b0 = body.entry;
        let b_dead = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_live = body.blocks.add_node(BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        body.blocks[b0].terminator = Some(Terminator::Goto(b_live));
        body.blocks[b_dead].terminator = Some(Terminator::Goto(b_live));
        body.blocks.add_edge(b0, b_live, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_dead, b_live, ControlFlow::Unconditional);
        assert!(Dce::run_changed(&mut body));
    }

    {
        let mut body = MirBody::new();
        for _ in 0..3 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        body.blocks[body.entry].instructions = vec![
            Instruction::Call(Some(Local(1)), "map".into(), vec![Operand::Copy(Local(0))]),
            Instruction::Call(
                Some(Local(2)),
                "filter".into(),
                vec![Operand::Copy(Local(0)), Operand::Copy(Local(1))],
            ),
        ];
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(2)))));
        assert!(!PipelineFusion::run_changed(&mut body));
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
        let b_hdr = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(9))),
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Div,
                        Operand::Constant(izel_mir::Constant::Int(10)),
                        Operand::Constant(izel_mir::Constant::Int(2)),
                    ),
                ),
            ],
            terminator: None,
        });
        let b_exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        body.blocks[b0].terminator = Some(Terminator::Goto(b_hdr));
        body.blocks[b_hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b_hdr)],
            b_exit,
        ));
        body.blocks.add_edge(b0, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_hdr, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_hdr, b_exit, ControlFlow::Conditional(false));
        let _ = Licm::run_changed(&mut body);
    }

    {
        let mut big = MirBody::new();
        big.arg_count = 1;
        big.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        for _ in 0..38 {
            big.blocks[big.entry].instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(1))),
            ));
        }
        big.blocks[big.entry].terminator = Some(Terminator::Return(None));
        assert!(!SelfRecInline::run_for_name(&mut big, "f"));

        let mut sr = MirBody::new();
        sr.arg_count = 1;
        sr.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        sr.locals.push(LocalData {
            ty: Type::Prim(PrimType::I64),
            name: String::new(),
        });
        sr.blocks[sr.entry].instructions = vec![Instruction::Call(
            Some(Local(1)),
            "f".into(),
            vec![Operand::Copy(Local(0)), Operand::Copy(Local(0))],
        )];
        sr.blocks[sr.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(1)))));
        assert!(!SelfRecInline::run_for_name(&mut sr, "f"));
    }

    // Licm::run_changed rlib split closure (L742, L769, L774): loop with mut ref + assign to mut_ref_taken local
    {
        let mut body = MirBody::new();
        for _ in 0..4 {
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
        }
        let b_entry = body.entry;
        let b_hdr = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_body = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), true)),
                Instruction::Assign(
                    Local(1),
                    Rvalue::Use(Operand::Constant(izel_mir::Constant::Int(7))),
                ),
            ],
            terminator: Some(Terminator::Goto(b_hdr)),
        });
        let b_exit = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });
        body.blocks[b_entry].terminator = Some(Terminator::Goto(b_hdr));
        body.blocks[b_hdr].terminator = Some(Terminator::SwitchInt(
            Operand::Copy(Local(0)),
            vec![(1, b_body)],
            b_exit,
        ));
        body.blocks
            .add_edge(b_entry, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_body, ControlFlow::Conditional(true));
        body.blocks
            .add_edge(b_body, b_hdr, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_hdr, b_exit, ControlFlow::Conditional(false));
        let _ = Licm::run_changed(&mut body);
    }
}
