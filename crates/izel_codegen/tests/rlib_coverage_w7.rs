use inkwell::context::Context;
use inkwell::OptimizationLevel;
use izel_codegen::Codegen;

#[test]
fn wave7_rlib_codegen_coverage() {
    let ctx = Context::create();
    let cg = Codegen::new(&ctx, "rlib_w7", "");
    let f = cg
        .module
        .add_function("_iz_main", ctx.i32_type().fn_type(&[], false), None);
    let bb = ctx.append_basic_block(f, "entry");
    cg.builder.position_at_end(bb);
    cg.builder
        .build_return(Some(&ctx.i32_type().const_int(0, false)))
        .unwrap();
    let out = std::env::temp_dir().join(format!(
        "izel_cg_rlib_w7_{}.o",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = cg.emit_to_file(
        &out,
        inkwell::targets::FileType::Object,
        None,
        Some("x86-64"),
        OptimizationLevel::Default,
        false,
    );
    let _ = std::fs::remove_file(&out);
}
