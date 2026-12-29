use inkwell::context::Context;
use izel_codegen::{llvm_type_static, Codegen};
use izel_typeck::type_system::{PrimType, Type};

#[test]
fn llvm_type_static_maps_i32_to_32_bit_int() {
    let context = Context::create();
    let ty = llvm_type_static(&context, &Type::Prim(PrimType::I32)).expect("i32 should map");

    assert!(ty.is_int_type());
    assert_eq!(ty.into_int_type().get_bit_width(), 32);
}

#[test]
fn llvm_type_static_rejects_void_basic_type() {
    let context = Context::create();
    let err =
        llvm_type_static(&context, &Type::Prim(PrimType::Void)).expect_err("void should error");
    assert!(err.to_string().contains("void"));
}

#[test]
fn codegen_emits_named_module_ir() {
    let context = Context::create();
    let codegen = Codegen::new(&context, "integration_codegen", "");
    let ir = codegen.emit_llvm_ir();

    assert!(ir.contains("ModuleID = 'integration_codegen'"));
}

#[test]
fn v0960_codegen_slice_array_cast_and_f32_optional_widening() {
    use izel_hir::{HirBlock, HirForge, HirItem, HirModule};
    use izel_mir::{Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator};
    use izel_resolve::DefId;
    use izel_span::{BytePos, SourceId, Span};
    use std::collections::HashMap;

    let context = Context::create();
    let slice_ty = llvm_type_static(&context, &Type::Slice(Box::new(Type::Prim(PrimType::I32))))
        .expect("Type::Slice should lower to LLVM struct");
    assert!(slice_ty.is_struct_type());

    let sp = Span::new(BytePos(0), BytePos(0), SourceId(0));
    let mk_mod = |name: &str, def_id: DefId| HirModule {
        items: vec![HirItem::Forge(Box::new(HirForge {
            name: name.to_string(),
            name_span: sp,
            def_id,
            params: vec![],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        }))],
    };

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
    let big = add_l(Type::Prim(PrimType::I64), "big");
    let narrowed = add_l(Type::Prim(PrimType::I32), "narrowed");
    let arr = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "arr");
    let empty_arr = add_l(Type::Slice(Box::new(Type::Prim(PrimType::I32))), "empty");
    let f32_val = add_l(Type::Prim(PrimType::F32), "f32v");
    let opt_f64 = add_l(
        Type::Optional(Box::new(Type::Prim(PrimType::F64))),
        "optf64",
    );
    mir.blocks[b0].instructions.push(Instruction::Assign(
        big,
        Rvalue::Use(Operand::Constant(Constant::Int(100))),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        narrowed,
        Rvalue::Cast(Operand::Copy(big), Type::Prim(PrimType::I32)),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        arr,
        Rvalue::Array(vec![
            Operand::Copy(narrowed),
            Operand::Constant(Constant::Int(2)),
        ]),
    ));
    mir.blocks[b0]
        .instructions
        .push(Instruction::Assign(empty_arr, Rvalue::Array(vec![])));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        f32_val,
        Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
    ));
    mir.blocks[b0].instructions.push(Instruction::Assign(
        opt_f64,
        Rvalue::Use(Operand::Copy(f32_val)),
    ));
    mir.blocks[b0].terminator = Some(Terminator::Return(Some(Operand::Copy(narrowed))));

    let mut bodies = HashMap::new();
    bodies.insert(DefId(0), mir);
    let mut cg = Codegen::new(&context, "v0960_ok_mod", "");
    cg.gen_module(&mk_mod("v0960_ok", DefId(0)), &bodies)
        .expect("v0960 valid array/cast/f32->Optional<f64> should compile");
    let ir = cg.emit_llvm_ir();
    assert!(ir.contains("fpext float"));
    assert!(ir.contains("trunc i64"));

    let mut bad = MirBody::new();
    let b1 = bad.entry;
    let src64 = Local(0);
    let dst32 = Local(1);
    bad.locals.push(LocalData {
        name: "src64".to_string(),
        ty: Type::Prim(PrimType::I64),
    });
    bad.locals.push(LocalData {
        name: "dst32".to_string(),
        ty: Type::Prim(PrimType::I32),
    });
    bad.blocks[b1].instructions.push(Instruction::Assign(
        src64,
        Rvalue::Use(Operand::Constant(Constant::Int(100))),
    ));
    bad.blocks[b1].instructions.push(Instruction::Assign(
        dst32,
        Rvalue::Use(Operand::Copy(src64)),
    ));
    bad.blocks[b1].terminator = Some(Terminator::Return(Some(Operand::Copy(dst32))));

    let mut bad_bodies = HashMap::new();
    bad_bodies.insert(DefId(0), bad);
    let mut cg2 = Codegen::new(&context, "v0960_bad_mod", "");
    let err = cg2
        .gen_module(&mk_mod("v0960_bad", DefId(0)), &bad_bodies)
        .expect_err("implicit non-constant integer narrowing must error");
    assert!(err.to_string().contains("narrowing"), "got: {err}");
}
