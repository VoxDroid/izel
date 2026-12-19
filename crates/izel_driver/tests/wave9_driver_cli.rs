#[test]
fn wave9_driver_quiet_logs_no_std_check_effects_and_local_module() {
    let tmp = std::env::temp_dir().join(format!("izel_driver_cli_w9_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let helper_iz = tmp.join("w9_helper.iz");
    let main_iz = tmp.join("w9_main.iz");
    std::fs::write(
        &helper_iz,
        "forge w9_add(a: i64, b: i64) -> i64 { a + b }\n",
    )
    .unwrap();
    std::fs::write(
        &main_iz,
        "draw w9_helper;\nforge main() -> i64 { w9_add(1, 2) }\n",
    )
    .unwrap();

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&main_iz)
        .arg("--emit")
        .arg("llvm-ir")
        .arg("--no-std")
        .arg("--check-effects")
        .output()
        .expect("run izelc");
    assert!(
        out.status.success(),
        "izelc failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
