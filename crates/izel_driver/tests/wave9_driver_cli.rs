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

#[test]
fn wave10_driver_cli_quiet_logs_branches() {
    let dir = std::env::temp_dir().join(format!("izel_w10_cli_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let src_draw = dir.join("draw_test.iz");
    std::fs::write(
        &src_draw,
        "draw std/math;
forge main() -> i32 { 0 }
",
    )
    .unwrap();
    let src_simple = dir.join("simple.iz");
    std::fs::write(
        &src_simple,
        "forge main() -> i32 { 0 }
",
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_izelc");
    // L541 F: loaded module with quiet_logs = true (--error-format json --emit mir)
    let out1 = std::process::Command::new(bin)
        .arg(&src_draw)
        .args(["--error-format", "json", "--emit", "mir"])
        .output()
        .unwrap();
    assert!(out1.status.success());
    // L584 F & L587 F: --no-std and --check-effects with quiet_logs = true
    let out2 = std::process::Command::new(bin)
        .arg(&src_simple)
        .args([
            "--no-std",
            "--check-effects",
            "--error-format",
            "json",
            "--emit",
            "mir",
        ])
        .output()
        .unwrap();
    assert!(out2.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
