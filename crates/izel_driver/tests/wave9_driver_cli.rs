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
    // L541 F, L584 F, L587 F: quiet_logs = true (--bench --bench-json) with drawn module, --no-std, --check-effects
    let out1 = std::process::Command::new(bin)
        .arg(&src_draw)
        .args(["--bench", "--bench-json", "--no-std", "--check-effects"])
        .output()
        .unwrap();
    assert!(out1.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wave11_driver_cli_remaining_main_regions() {
    let dir = std::env::temp_dir().join(format!("izel_w11_cli_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = env!("CARGO_BIN_EXE_izelc");

    // 1. L541 F + L543: quiet_logs=true (--bench --bench-json) with a local drawn module
    std::fs::write(
        dir.join("w11helper.iz"),
        "open forge h() -> i32 { 1 }
",
    )
    .unwrap();
    let src_mod = dir.join("with_mod.iz");
    std::fs::write(
        &src_mod,
        "draw w11helper;
forge main() -> i32 { 0 }
",
    )
    .unwrap();
    let out = std::process::Command::new(bin)
        .arg(&src_mod)
        .args(["--bench", "--bench-json"])
        .output()
        .unwrap();
    assert!(out.status.success());

    // 2. L257: Izel.toml with empty dependency version fails resolve_dependencies_with_registry
    let bad_toml = dir.join("Izel.toml");
    std::fs::write(
        &bad_toml,
        "[package]\nname = \"bad\"\nversion = \"0.1.0\"\n[dependencies]\nfoo = \"\"\n",
    )
    .unwrap();
    let out = std::process::Command::new(bin)
        .arg("deps")
        .arg(&bad_toml)
        .output()
        .unwrap();
    assert!(!out.status.success());

    let src_ok = dir.join("ok.iz");
    std::fs::write(&src_ok, "forge main() -> i32 { 0 }\n").unwrap();

    // 3. L455 & L463: incremental cache hit followed by unwritable output path
    let inc_dir = dir.join("inc_cache");
    let ir_out = dir.join("ok.ll");
    let _ = std::process::Command::new(bin)
        .arg(&src_ok)
        .args([
            "--incremental",
            "--cache-dir",
            inc_dir.to_str().unwrap(),
            "--emit",
            "llvm-ir",
            "-o",
            ir_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let out = std::process::Command::new(bin)
        .arg(&src_ok)
        .args([
            "--incremental",
            "--cache-dir",
            inc_dir.to_str().unwrap(),
            "--emit",
            "llvm-ir",
            "-o",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());

    let obj_out = dir.join("ok.o");
    let _ = std::process::Command::new(bin)
        .arg(&src_ok)
        .args([
            "--incremental",
            "--cache-dir",
            inc_dir.to_str().unwrap(),
            "--emit",
            "obj",
            "-o",
            obj_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let out = std::process::Command::new(bin)
        .arg(&src_ok)
        .args([
            "--incremental",
            "--cache-dir",
            inc_dir.to_str().unwrap(),
            "--emit",
            "obj",
            "-o",
            dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());

    // 4. L717, L735, L759, L787: emit_to_file errors (nonexistent parent dir)
    let bad_out = dir.join("no_such_dir").join("out");
    for extra in [
        vec!["--emit", "obj", "-o", bad_out.to_str().unwrap()],
        vec!["--emit", "asm", "-o", bad_out.to_str().unwrap()],
        vec!["--emit", "bin", "-o", bad_out.to_str().unwrap()],
        vec!["-o", bad_out.to_str().unwrap()],
    ] {
        let out = std::process::Command::new(bin)
            .arg(&src_ok)
            .args(&extra)
            .output()
            .unwrap();
        assert!(!out.status.success(), "expected failure for {:?}", extra);
    }

    // 5. L741 & L773: ensure_c_main_wrapper()? fails when source has no `main`, L974: --run fails
    let src_nomain = dir.join("nomain.iz");
    std::fs::write(
        &src_nomain,
        "forge helper() -> i32 { 42 }
",
    )
    .unwrap();
    for extra in [
        vec!["--emit", "bin", "-o", dir.join("nm1").to_str().unwrap()],
        vec!["-o", dir.join("nm2").to_str().unwrap()],
        vec!["--run"],
    ] {
        let out = std::process::Command::new(bin)
            .arg(&src_nomain)
            .args(&extra)
            .output()
            .unwrap();
        assert!(!out.status.success(), "expected failure for {:?}", extra);
    }

    // 6. L763 & L791: link_res? fails when linking an undefined extern C symbol
    let src_undef = dir.join("undef_link.iz");
    std::fs::write(
        &src_undef,
        r#"bridge "C" { forge izel_definitely_undef_sym_w11(); }
forge main() -> i32 { izel_definitely_undef_sym_w11(); 0 }
"#,
    )
    .unwrap();
    for extra in [
        vec!["--emit", "bin", "-o", dir.join("ul1").to_str().unwrap()],
        vec!["-o", dir.join("ul2").to_str().unwrap()],
    ] {
        let out = std::process::Command::new(bin)
            .arg(&src_undef)
            .args(&extra)
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "expected link failure for {:?}",
            extra
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}
