#[test]
fn wave9_rlib_runtime_abi_version() {
    assert_eq!(izel_codegen::izel_runtime_abi_version(), 1);
}

#[test]
fn wave9_rlib_https_non_test_tool_path() {
    let method = std::ffi::CString::new("GET").unwrap();
    let url = std::ffi::CString::new("https://127.0.0.1:1/").unwrap();
    let empty = std::ffi::CString::new("").unwrap();
    let ptr = izel_codegen::izel_net_https_request(
        method.as_ptr(),
        url.as_ptr(),
        empty.as_ptr(),
        empty.as_ptr(),
        50,
    );
    assert!(!ptr.is_null());
    let body = unsafe { std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned() };
    assert!(
        body.is_empty(),
        "expected empty body on transport failure, got {body:?}"
    );
    assert_eq!(izel_codegen::izel_io_last_status(), -1);
    unsafe { libc::free(ptr.cast()) };
}
