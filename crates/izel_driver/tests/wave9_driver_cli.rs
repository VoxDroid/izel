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
    // v0.98.0: --run conflicts with -o and --emit; --bench --quiet suppresses human output
    let simple_b = dir.join("simple_b.iz");
    std::fs::write(
        &simple_b,
        "@bench
forge b_ok() {}
forge main() {}
",
    )
    .unwrap();
    let out_run_o = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            simple_b.to_str().unwrap(),
            "--run",
            "-o",
            dir.join("x.bin").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out_run_o.status.success());
    let out_run_emit = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([simple_b.to_str().unwrap(), "--run", "--emit", "mir"])
        .output()
        .unwrap();
    assert!(!out_run_emit.status.success());
    let out_bench_q = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            simple_b.to_str().unwrap(),
            "--bench",
            "--quiet",
            "--bench-iters",
            "1",
        ])
        .output()
        .unwrap();
    assert!(out_bench_q.status.success());
    assert!(String::from_utf8_lossy(&out_bench_q.stdout)
        .trim()
        .is_empty());

    // Cover emit_output parent edges in the izelc binary itself
    let blocker = dir.join("emit_blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([simple_b.to_str().unwrap(), "--emit", "ast", "-o", "/"])
        .output()
        .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            simple_b.to_str().unwrap(),
            "--emit",
            "ast",
            "-o",
            blocker.join("child.ast").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let out_bare = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&dir)
        .args([
            simple_b.to_str().unwrap(),
            "--emit",
            "ast",
            "-o",
            "bare.ast",
        ])
        .output()
        .unwrap();
    assert!(out_bare.status.success());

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

#[test]
fn test_w11d_main_error_edges_bin_out_bench_test() {
    let dir = std::env::temp_dir().join(format!(
        "izel_drv_cli_w11d_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // L731 (--emit bin) & L763 (-o out) without main -> ensure_c_main_wrapper()? Err
    let no_main = dir.join("no_main.iz");
    std::fs::write(&no_main, "forge helper() -> i64 { 1 }\n").unwrap();
    let out1 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            no_main.to_str().unwrap(),
            "--emit",
            "bin",
            "-o",
            dir.join("b1").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out1.status.success());

    let out2 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            no_main.to_str().unwrap(),
            "-o",
            dir.join("b2").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out2.status.success());

    // L827 (--bench) & L929 (--test) with invalid --target and undefined extern
    let bench_test = dir.join("bt.iz");
    std::fs::write(
        &bench_test,
        "@test\nforge t_ok() {}\n@bench\nforge b_ok() {}\nforge main() {}\n",
    )
    .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            bench_test.to_str().unwrap(),
            "--bench",
            "--target",
            "bogus-unknown-triple",
        ])
        .output()
        .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            bench_test.to_str().unwrap(),
            "--test",
            "--target",
            "bogus-unknown-triple",
        ])
        .output()
        .unwrap();

    let ext_bt = dir.join("ext_bt.iz");
    std::fs::write(
        &ext_bt,
        concat!(
            "bridge \"C\" { forge __izel_nonexistent_w11d_sym() -> i64; }\n",
            "@test\nforge t_ext() { let _ = __izel_nonexistent_w11d_sym(); }\n",
            "@bench\nforge b_ext() { let _ = __izel_nonexistent_w11d_sym(); }\n",
            "forge main() {}\n"
        ),
    )
    .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([ext_bt.to_str().unwrap(), "--bench"])
        .output()
        .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([ext_bt.to_str().unwrap(), "--test"])
        .output()
        .unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}
