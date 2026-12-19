#[test]
fn wave9_rlib_runtime_abi_version() {
    assert_eq!(izel_codegen::izel_runtime_abi_version(), 1);
}
