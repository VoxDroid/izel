use std::process::Command;

#[test]
fn cli_abi_version_reports_frozen_abi_and_spec_identifiers() {
    let out = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg("--abi-version")
        .output()
        .expect("execute izelc --abi-version");
    assert!(
        out.status.success(),
        "izelc --abi-version failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let expected_abi = format!("runtime_abi: {}", izel_session::IZEL_RUNTIME_ABI_VERSION);
    let expected_freeze = format!(
        "language_freeze: {}",
        izel_session::IZEL_LANGUAGE_FREEZE_SPEC
    );
    assert!(
        stdout.contains(&expected_abi),
        "expected '{}' in:\n{}",
        expected_abi,
        stdout
    );
    assert!(
        stdout.contains(&expected_freeze),
        "expected '{}' in:\n{}",
        expected_freeze,
        stdout
    );
}
