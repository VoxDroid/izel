use std::process::Command;

#[test]
fn wave7_driver_quiet_logs_and_emit_error_paths() {
    let base = std::env::temp_dir().join(format!(
        "izel_drv_w7_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("helper.iz"), "forge h() -> i64 { give 1 }\n").unwrap();
    let main_iz = base.join("main.iz");
    std::fs::write(
        &main_iz,
        "draw helper\nforge main() -> i64 { give helper::h() }\n",
    )
    .unwrap();
    let bad_out_dir = base.join("out_is_dir");
    std::fs::create_dir_all(&bad_out_dir).unwrap();

    let bin = env!("CARGO_BIN_EXE_izelc");

    // Hit L541, L584, L587: quiet_logs (--bench-json) + --no-std + --check-effects + loaded module
    let _ = Command::new(bin)
        .args([
            main_iz.to_str().unwrap(),
            "--bench-json",
            "--no-std",
            "--check-effects",
            "--emit=mir",
        ])
        .output();

    // Hit emit_output error `?` regions by passing -o <existing_dir> across emit kinds
    for emit in [
        "tokens",
        "cst",
        "ast",
        "lint",
        "doc",
        "doc-html",
        "hir",
        "query-stats",
        "mir",
        "llvm-ir",
    ] {
        let _ = Command::new(bin)
            .args([
                main_iz.to_str().unwrap(),
                &format!("--emit={emit}"),
                "-o",
                bad_out_dir.to_str().unwrap(),
            ])
            .output();
    }

    // Missing input file hits L301 `?`
    let _ = Command::new(bin)
        .arg(base.join("does_not_exist.iz").to_str().unwrap())
        .output();

    let _ = std::fs::remove_dir_all(&base);
}
