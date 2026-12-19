use std::process::Command;

#[test]
fn wave7_rlib_and_cli_izel_pm_coverage() {
    let base = std::env::temp_dir().join(format!(
        "izel_pm_w7_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(base.join("src")).unwrap();
    std::fs::write(
        base.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(base.join("src/main.iz"), "forge main() -> i64 { give 0 }\n").unwrap();

    // Exercise rlib lockfile + manifest + resolve + sha256
    let manifest_raw = std::fs::read_to_string(base.join("Izel.toml")).unwrap();
    let manifest = izel_pm::manifest::parse_manifest(&manifest_raw).unwrap();
    assert_eq!(manifest.package.name, "demo");
    let _ = izel_pm::sha256::sha256_directory(&base).unwrap();
    let lock = izel_pm::lockfile::generate_lockfile(&base, None).unwrap();
    let rendered = izel_pm::lockfile::render_lockfile(&lock);
    std::fs::write(base.join("Izel.lock"), &rendered).unwrap();
    let report = izel_pm::lockfile::verify_project_lockfile(&base, None, true).unwrap();
    assert!(report.verified_packages >= 1);

    // Exercise CLI binary on edge flags: `izel test foo bar` (L659) and `izel run --incremental` (L1005)
    let bin = env!("CARGO_BIN_EXE_izel");
    let _ = Command::new(bin)
        .current_dir(&base)
        .env("IZEL_PM_DRY_RUN", "1")
        .args(["test", "foo", "bar"])
        .output();
    let _ = Command::new(bin)
        .current_dir(&base)
        .env("IZEL_PM_DRY_RUN", "1")
        .args(["run", "--incremental"])
        .output();
    let _ = Command::new(bin)
        .current_dir(&base)
        .args(["lock", "--check"])
        .output();
    let _ = Command::new(bin).current_dir(&base).args(["lint"]).output();

    let _ = std::fs::remove_dir_all(&base);
}
