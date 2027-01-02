#[test]
fn wave9_rlib_runtime_abi_version() {
    assert_eq!(izel_codegen::izel_runtime_abi_version(), 1);
}

#[test]
fn wave9_rlib_https_non_test_tool_path() {
    let url = std::ffi::CString::new("https://127.0.0.1:1/").unwrap();
    let ptr = izel_codegen::izel_http_get(url.as_ptr());
    assert!(!ptr.is_null());
    unsafe { izel_codegen::izel_mem_free(ptr.cast()) };
}
