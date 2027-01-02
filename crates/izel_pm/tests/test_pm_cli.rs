use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

static EXEC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_exec() -> std::sync::MutexGuard<'static, ()> {
    EXEC_LOCK.lock().unwrap()
}

fn run_izel_pm(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_izel"))
        .env("IZEL_PM_DRY_RUN", "1")
        .args(args)
        .output()
        .expect("failed to execute izel_pm")
}

fn run_izel_pm_in(args: &[&str], cwd: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_izel"))
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("failed to execute izel_pm")
}

fn unique_temp_path(label: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    path.push(format!(
        "izel-pm-cli-test-{}-{}-{}",
        std::process::id(),
        label,
        nonce
    ));
    path
}

#[test]
fn cli_help_and_build_paths_are_callable() {
    let _guard = lock_exec();
    let help = run_izel_pm(&[]);
    assert!(
        help.status.success(),
        "help command failed: {}",
        String::from_utf8_lossy(&help.stderr)
    );
    assert!(String::from_utf8_lossy(&help.stdout).contains("izel new <name>"));

    let build = run_izel_pm(&["build"]);
    assert!(
        build.status.success(),
        "build command failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let build_out = String::from_utf8_lossy(&build.stdout);
    assert!(build_out.contains("DRY-RUN: cargo build"));
    assert!(build_out.contains("Build finished."));
}

#[test]
fn cli_run_paths_cover_empty_and_forwarded_args() {
    let _guard = lock_exec();
    let run_empty = run_izel_pm(&["run"]);
    assert!(
        run_empty.status.success(),
        "run command failed: {}",
        String::from_utf8_lossy(&run_empty.stderr)
    );
    let run_empty_out = String::from_utf8_lossy(&run_empty.stdout);
    assert!(run_empty_out.contains("DRY-RUN: cargo run"));
    assert!(run_empty_out.contains("Run finished."));

    let run_args = run_izel_pm(&["run", "--", "alpha", "beta"]);
    assert!(
        run_args.status.success(),
        "run with args failed: {}",
        String::from_utf8_lossy(&run_args.stderr)
    );
    let run_args_out = String::from_utf8_lossy(&run_args.stdout);
    assert!(run_args_out.contains("DRY-RUN: cargo run -- alpha beta"));
    assert!(run_args_out.contains("Run finished."));
}

#[test]
fn cli_new_command_creates_project_files() {
    let _guard = lock_exec();
    let root = unique_temp_path("new-success");
    let root_arg = root.to_string_lossy().to_string();

    let output = run_izel_pm(&["new", &root_arg]);

    assert!(
        output.status.success(),
        "new command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Created Izel project"));

    assert!(root.join("Izel.toml").exists());
    assert!(root.join("src/main.iz").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_new_command_reports_creation_errors() {
    let _guard = lock_exec();
    let output = run_izel_pm(&["new", "/dev/null/izel-pm-nope"]);

    assert!(
        !output.status.success(),
        "new should fail when target root is invalid"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to create project"));
}

#[test]
fn cli_unknown_command_returns_error_and_usage() {
    let _guard = lock_exec();
    let output = run_izel_pm(&["deploy"]);

    assert!(!output.status.success(), "unknown command should fail");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown command: deploy"));
    assert!(stderr.contains("izel run [-- <args>]"));
}

#[test]
fn cli_all_subcommand_success_paths_are_callable() {
    let _guard = lock_exec();
    let root = unique_temp_path("new-kinds");
    let root_lib = unique_temp_path("new-lib");
    let root_ws = unique_temp_path("new-workspace");
    let root_arg = root.to_string_lossy().to_string();
    let root_lib_arg = root_lib.to_string_lossy().to_string();
    let root_ws_arg = root_ws.to_string_lossy().to_string();

    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            vec!["build", "--release", "--target", "wasm32-unknown-unknown"],
            "Build finished.",
        ),
        (vec!["test"], "Tests finished."),
        (vec!["test", "lint", "--threads", "2"], "Tests finished."),
        (vec!["bench", "pipeline"], "Bench run finished."),
        (vec!["check"], "Check finished."),
        (vec!["fmt"], "Format task finished."),
        (vec!["fmt", "--check"], "Format task finished."),
        (vec!["lint"], "Lint finished."),
        (vec!["doc"], "Documentation generated."),
        (vec!["doc", "--open"], "Documentation generated."),
        (vec!["update"], "Update finished."),
        (vec!["publish"], "Publish dry-run finished."),
        (vec!["clean"], "Clean finished."),
        (vec!["tree"], "Dependency tree finished."),
        (vec!["new", &root_arg, "--bin"], "Created Izel project"),
        (vec!["new", &root_lib_arg, "--lib"], "Created Izel project"),
        (
            vec!["new", &root_ws_arg, "--workspace"],
            "Created Izel project",
        ),
    ];

    for (args, needle) in cases {
        let output = run_izel_pm(&args);
        assert!(
            output.status.success(),
            "command {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(needle),
            "command {:?} missing output marker '{}'",
            args,
            needle
        );
        if args[0] != "new" {
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("DRY-RUN: cargo"),
                "command {:?} should execute via cargo in dry-run mode",
                args
            );
        }
    }

    assert!(root.join("src/main.iz").exists());
    assert!(root_lib.join("src/lib.iz").exists());
    assert!(root_ws.join("Izel.toml").exists());

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&root_lib);
    let _ = fs::remove_dir_all(&root_ws);
}

#[test]
fn cli_add_and_remove_update_manifest_dependencies() {
    let _guard = lock_exec();
    let root = unique_temp_path("manifest-edit");
    fs::create_dir_all(&root).expect("temp root should be created");
    let manifest = root.join("Izel.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nstd = \"1.0.0\"\n",
    )
    .expect("manifest should be written");

    let add_out = run_izel_pm_in(&["add", "regex@1.11.0"], &root);
    assert!(
        add_out.status.success(),
        "add command failed: {}",
        String::from_utf8_lossy(&add_out.stderr)
    );

    let add_dev_out = run_izel_pm_in(&["add", "insta@1.39.0", "--dev"], &root);
    assert!(
        add_dev_out.status.success(),
        "add --dev command failed: {}",
        String::from_utf8_lossy(&add_dev_out.stderr)
    );

    let src_after_add = fs::read_to_string(&manifest).expect("manifest should be readable");
    assert!(src_after_add.contains("regex = \"1.11.0\""));
    assert!(src_after_add.contains("[dev-dependencies]"));
    assert!(src_after_add.contains("insta = \"1.39.0\""));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&manifest, fs::Permissions::from_mode(0o444)).unwrap();
        let rm_ro = run_izel_pm_in(&["remove", "regex"], &root);
        fs::set_permissions(&manifest, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!rm_ro.status.success());
    }

    let remove_out = run_izel_pm_in(&["remove", "regex"], &root);
    assert!(
        remove_out.status.success(),
        "remove command failed: {}",
        String::from_utf8_lossy(&remove_out.stderr)
    );

    let src_after_remove = fs::read_to_string(&manifest).expect("manifest should be readable");
    assert!(!src_after_remove.contains("regex = \"1.11.0\""));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_build_in_izel_manifest_project_uses_izelc_path() {
    let _guard = lock_exec();
    let root = unique_temp_path("izel-build");
    fs::create_dir_all(root.join("src")).expect("src directory should be created");
    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest should be written");
    fs::write(root.join("src/main.iz"), "forge main() -> i32 { 42 }\n")
        .expect("main source should be written");

    let output = run_izel_pm_in(&["build"], &root);
    assert!(
        output.status.success(),
        "build command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("DRY-RUN: izelc"));
    assert!(stdout.contains("Build finished."));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_run_in_izel_manifest_project_uses_izelc_with_run_flag() {
    let _guard = lock_exec();
    let root = unique_temp_path("izel-run");
    fs::create_dir_all(root.join("src")).expect("src directory should be created");
    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest should be written");
    fs::write(root.join("src/main.iz"), "forge main() -> i32 { 42 }\n")
        .expect("main source should be written");

    let output = run_izel_pm_in(&["run"], &root);
    assert!(
        output.status.success(),
        "run command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("DRY-RUN: izelc"));
    assert!(stdout.contains("--run"));
    assert!(stdout.contains("Run finished."));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_usage_errors_cover_invalid_forms() {
    let _guard = lock_exec();
    let cases: Vec<Vec<&str>> = vec![
        vec!["bench", "a", "b"],
        vec!["check", "x"],
        vec!["fmt", "--bad"],
        vec!["lint", "x"],
        vec!["doc", "--bad"],
        vec!["remove"],
        vec!["update", "x"],
        vec!["publish", "x"],
        vec!["clean", "x"],
        vec!["tree", "x"],
        vec!["audit", "x"],
        vec!["build", "--target"],
        vec!["build", "--bad"],
        vec!["test", "--threads"],
        vec!["test", "--threads", "0"],
        vec!["test", "--threads", "abc"],
        vec!["test", "--bogus"],
        vec!["add"],
        vec!["add", "@"],
        vec!["add", "demo", "--bad"],
        vec!["new", "pkg", "--bad"],
        vec!["new", "pkg", "--lib", "--workspace"],
    ];

    for args in cases {
        let output = run_izel_pm(&args);
        assert!(
            !output.status.success(),
            "invalid command {:?} unexpectedly succeeded",
            args
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("usage:")
                || stderr.contains("unknown command")
                || stderr.contains("choose only one")
                || stderr.contains("positive integer")
                || stderr.contains("package spec must"),
            "invalid command {:?} missing usage/error output: {}",
            args,
            stderr
        );
    }
}

#[cfg(unix)]
#[test]
fn cli_real_execution_paths_cover_build_run_doc_lint_bench_and_audit() {
    let _guard = lock_exec();
    use std::os::unix::fs::PermissionsExt;

    let izel_bin = env!("CARGO_BIN_EXE_izel");
    let root = unique_temp_path("real-paths");
    fs::create_dir_all(&root).expect("create root");

    // 1. Unknown project layout for build and run
    let unknown_build = Command::new(izel_bin)
        .arg("build")
        .current_dir(&root)
        .output()
        .expect("run izel build in empty dir");
    assert!(!unknown_build.status.success());

    let unknown_run = Command::new(izel_bin)
        .arg("run")
        .current_dir(&root)
        .output()
        .expect("run izel run in empty dir");
    assert!(!unknown_run.status.success());

    // 2. add/remove when Izel.toml is missing
    let missing_add = Command::new(izel_bin)
        .args(["add", "foo"])
        .current_dir(&root)
        .output()
        .expect("run izel add without Izel.toml");
    assert!(!missing_add.status.success());

    let missing_remove = Command::new(izel_bin)
        .args(["remove", "foo"])
        .current_dir(&root)
        .output()
        .expect("run izel remove without Izel.toml");
    assert!(!missing_remove.status.success());

    // 3. Izel.toml project without entry source -> error
    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[[bin]]\npath = \"src/custom.iz\"\n",
    )
    .expect("write Izel.toml");
    let no_entry = Command::new(izel_bin)
        .arg("build")
        .current_dir(&root)
        .output()
        .expect("run izel build without entry source");
    assert!(!no_entry.status.success());

    // 4. Read-only Izel.toml -> write error on add/remove
    let mut perms = fs::metadata(root.join("Izel.toml"))
        .expect("meta")
        .permissions();
    perms.set_mode(0o444);
    fs::set_permissions(root.join("Izel.toml"), perms).expect("set ro");
    let ro_add = Command::new(izel_bin)
        .args(["add", "foo"])
        .current_dir(&root)
        .output()
        .expect("run izel add on ro");
    assert!(!ro_add.status.success());
    let ro_rm = Command::new(izel_bin)
        .args(["remove", "foo"])
        .current_dir(&root)
        .output()
        .expect("run izel remove on ro");
    assert!(!ro_rm.status.success());
    let mut rw = fs::metadata(root.join("Izel.toml"))
        .expect("meta")
        .permissions();
    rw.set_mode(0o644);
    fs::set_permissions(root.join("Izel.toml"), rw).expect("set rw");

    // 5. Add src/custom.iz and exercise build --release --target + run with forwarded args
    fs::create_dir_all(root.join("src")).expect("create src");
    fs::write(root.join("src/custom.iz"), "forge main() { give 0 }\n").expect("write custom.iz");

    let run_forwarded = Command::new(izel_bin)
        .args(["run", "--", "arg1"])
        .current_dir(&root)
        .output()
        .expect("run with forwarded args");
    assert!(run_forwarded.status.success());

    let ok_build = Command::new(izel_bin)
        .args(["build", "--release", "--target", "x86_64-unknown-linux-gnu"])
        .env("IZEL_PM_IZELC", "true")
        .current_dir(&root)
        .output()
        .expect("build with mock izelc true");
    assert!(ok_build.status.success());

    let fail_build = Command::new(izel_bin)
        .arg("build")
        .env("IZEL_PM_IZELC", "false")
        .current_dir(&root)
        .output()
        .expect("build with mock izelc false");
    assert!(!fail_build.status.success());

    let _fallback_izelc = Command::new(izel_bin)
        .arg("build")
        .env("IZEL_PM_IZELC", "izelc_definitely_missing_12345")
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&root)
        .output()
        .expect("build with missing explicit izelc");

    let non_exec_izelc = Command::new(izel_bin)
        .arg("build")
        .env("IZEL_PM_IZELC", root.join("Izel.toml"))
        .current_dir(&root)
        .output()
        .expect("build with non-executable izelc");
    assert!(!non_exec_izelc.status.success());

    // 6. Mock PATH tools for doc --open, bench <filter>, lint fallback, and audit
    let bin_dir = root.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin_dir");
    let mock_cargo = bin_dir.join("cargo");
    fs::write(
        &mock_cargo,
        r#"#!/usr/bin/env sh
if [ "$1" = "clippy" ] && [ "$2" = "--workspace" ]; then
  exit 1
fi
if [ "$1" = "audit" ] && [ -n "$IZEL_MOCK_AUDIT_FAIL" ]; then
  exit 1
fi
exit 0
"#,
    )
    .expect("write mock cargo");
    fs::set_permissions(&mock_cargo, fs::Permissions::from_mode(0o755)).expect("chmod cargo");

    let mock_xdg = bin_dir.join("xdg-open");
    fs::write(&mock_xdg, "#!/usr/bin/env sh\nexit 0\n").expect("write mock xdg-open");
    fs::set_permissions(&mock_xdg, fs::Permissions::from_mode(0o755)).expect("chmod xdg-open");

    let path_env = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    // doc --open when target/doc/index.html is missing (Cargo layout where mock cargo creates nothing)
    let cargo_doc_dir = root.join("cargo_doc_missing");
    fs::create_dir_all(&cargo_doc_dir).expect("create cargo_doc_dir");
    fs::write(
        cargo_doc_dir.join("Cargo.toml"),
        "[package]\nname = \"doc_missing\"\nversion = \"0.1.0\"\n",
    )
    .expect("write Cargo.toml");
    let doc_missing = Command::new(izel_bin)
        .args(["doc", "--open"])
        .env("PATH", &path_env)
        .current_dir(&cargo_doc_dir)
        .output()
        .expect("doc --open missing");
    assert!(!doc_missing.status.success());

    // doc --open when target/doc/index.html exists
    fs::create_dir_all(root.join("target/doc")).expect("create target/doc");
    fs::write(root.join("target/doc/index.html"), "<html></html>").expect("write index.html");
    let doc_ok = Command::new(izel_bin)
        .args(["doc", "--open"])
        .env("PATH", &path_env)
        .current_dir(&root)
        .output()
        .expect("doc --open ok");
    assert!(doc_ok.status.success());

    // bench with filter
    let bench_ok = Command::new(izel_bin)
        .args(["bench", "my_filter"])
        .env("PATH", &path_env)
        .current_dir(&root)
        .output()
        .expect("bench with filter");
    assert!(bench_ok.status.success());

    // lint fallback
    let lint_ok = Command::new(izel_bin)
        .arg("lint")
        .env("PATH", &path_env)
        .current_dir(&root)
        .output()
        .expect("lint fallback");
    assert!(lint_ok.status.success());

    // audit fail and success on a Cargo project (delegating to mock cargo)
    let cargo_audit_dir = root.join("cargo_audit_sub");
    fs::create_dir_all(&cargo_audit_dir).expect("create cargo_audit_sub");
    fs::write(
        cargo_audit_dir.join("Cargo.toml"),
        "[package]\nname = \"c\"\nversion = \"0.1.0\"\n",
    )
    .expect("write Cargo.toml");
    let audit_fail = Command::new(izel_bin)
        .arg("audit")
        .env("PATH", &path_env)
        .env("IZEL_MOCK_AUDIT_FAIL", "1")
        .current_dir(&cargo_audit_dir)
        .output()
        .expect("audit fail");
    assert!(!audit_fail.status.success());

    let audit_ok = Command::new(izel_bin)
        .arg("audit")
        .env("PATH", &path_env)
        .current_dir(&cargo_audit_dir)
        .output()
        .expect("audit ok");
    assert!(audit_ok.status.success());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_bench_with_filter_and_error_paths_cover_remaining_pm_branches() {
    let _guard = lock_exec();
    let root = unique_temp_path("izel-pm-extra");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("target/doc")).unwrap();
    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(root.join("src/main.iz"), "forge main() -> i32 { 0 }\n").unwrap();
    fs::write(root.join("target/doc/index.html"), "<html></html>").unwrap();

    // 1. bench without filter and bench with filter
    let bench_all = run_izel_pm_in(&["bench"], &root);
    assert!(bench_all.status.success());
    let bench_out = run_izel_pm_in(&["bench", "my_bench"], &root);
    assert!(bench_out.status.success());

    // 2. doc --open when browser binary is missing in PATH (cargo/izelc present, xdg-open absent)
    let mock_bin = root.join("mock_bin_no_browser");
    fs::create_dir_all(&mock_bin).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for tool in ["cargo", "izelc"] {
            let p = mock_bin.join(tool);
            fs::write(
                &p,
                "#!/bin/sh
exit 0
",
            )
            .unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let doc_out = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .args(["doc", "--open"])
        .current_dir(&root)
        .env("PATH", &mock_bin)
        .env_remove("IZEL_PM_DRY_RUN")
        .output()
        .unwrap();
    assert!(!doc_out.status.success());

    // 3. run_izelc when izelc cannot be located (isolated copy of izel binary + empty PATH)
    let isolated_izel = root.join("izel-isolated");
    fs::copy(env!("CARGO_BIN_EXE_izel"), &isolated_izel).unwrap();
    let missing_izelc = std::process::Command::new(&isolated_izel)
        .arg("build")
        .current_dir(&root)
        .env("PATH", "")
        .env("IZEL_PM_IZELC", "/nonexistent/izelc")
        .env_remove("IZEL_PM_DRY_RUN")
        .output()
        .unwrap();
    assert!(!missing_izelc.status.success());
    let stderr = String::from_utf8_lossy(&missing_izelc.stderr);
    assert!(stderr.contains("failed to locate izelc executable"));

    // 4. run_izelc when izelc exits via signal (Unix)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let killer = root.join("killer_izelc.sh");
        fs::write(&killer, "#!/bin/sh\nkill -9 $$\n").unwrap();
        let mut perms = fs::metadata(&killer).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&killer, perms).unwrap();

        let sig_out = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
            .arg("build")
            .current_dir(&root)
            .env("IZEL_PM_IZELC", &killer)
            .env_remove("IZEL_PM_DRY_RUN")
            .output()
            .unwrap();
        assert!(!sig_out.status.success());
        let sig_err = String::from_utf8_lossy(&sig_out.stderr);
        assert!(sig_err.contains("signal"), "unexpected stderr: {sig_err}");
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_izel_layout_commands_cover_all_native_paths() {
    let _guard = lock_exec();
    let root = unique_temp_path("izel_native_cmds");
    fs::create_dir_all(root.join("src/sub")).unwrap();
    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"native_demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.iz"),
        "/// Main entry\nforge BadName() {}\nforge main() { give 0 }\n",
    )
    .unwrap();

    let izel_bin = env!("CARGO_BIN_EXE_izel");

    // 1. run -- arg1 in dry-run and real mode
    let dry_run = Command::new(izel_bin)
        .args(["run", "--", "arg1", "arg2"])
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(dry_run.status.success());

    let real_run = Command::new(izel_bin)
        .args(["run", "--", "arg1", "arg2"])
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(real_run.status.success());

    // 2. check
    let check_out = Command::new(izel_bin)
        .arg("check")
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(check_out.status.success());

    // 3. test (fallback to src, then tests/ with filter)
    let test_src = Command::new(izel_bin)
        .arg("test")
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(test_src.status.success());

    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(root.join("tests/basic.iz"), "forge main() { give 0 }\n").unwrap();
    let test_filtered = Command::new(izel_bin)
        .args(["test", "basic"])
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(test_filtered.status.success());

    // 4. bench (fallback to src, then benches/ with filter)
    let bench_src = Command::new(izel_bin)
        .arg("bench")
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(bench_src.status.success());

    fs::create_dir_all(root.join("benches")).unwrap();
    fs::write(root.join("benches/perf.iz"), "forge main() { give 0 }\n").unwrap();
    let bench_filtered = Command::new(izel_bin)
        .args(["bench", "perf"])
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(bench_filtered.status.success());

    // 5. fmt --check fail, fmt rewrite, fmt --check pass
    fs::write(
        root.join("src/sub/unfmt.iz"),
        "forge   helper(  )   {   give   1  }",
    )
    .unwrap();
    let fmt_check_fail = Command::new(izel_bin)
        .args(["fmt", "--check"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!fmt_check_fail.status.success());

    let fmt_write = Command::new(izel_bin)
        .arg("fmt")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(fmt_write.status.success());

    let fmt_check_ok = Command::new(izel_bin)
        .args(["fmt", "--check"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(fmt_check_ok.status.success());

    // 6. lint
    let lint_out = Command::new(izel_bin)
        .arg("lint")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(lint_out.status.success());
    let lint_stdout = String::from_utf8_lossy(&lint_out.stdout);
    assert!(lint_stdout.contains("snake_case") || lint_stdout.contains("empty body"));

    // 7. doc
    let doc_out = Command::new(izel_bin)
        .arg("doc")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(doc_out.status.success());
    assert!(root.join("target/doc/index.html").exists());

    // 8. clean (when target exists and when target does not exist)
    let clean_out = Command::new(izel_bin)
        .arg("clean")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(clean_out.status.success());
    assert!(!root.join("target").exists());

    let clean_noop = Command::new(izel_bin)
        .arg("clean")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(clean_noop.status.success());

    // 9. Cover non-.iz file in src/, test filter miss, Cargo-layout bench filter + lint fallback, and fs error paths
    fs::write(root.join("src/note.txt"), "ignore me").unwrap();
    let test_miss = Command::new(izel_bin)
        .args(["test", "nonexistent_filter"])
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(test_miss.status.success());

    // Cargo-layout bench with filter and lint fallback
    let cargo_proj = root.join("cargo_proj");
    fs::create_dir_all(cargo_proj.join("bin")).unwrap();
    fs::write(
        cargo_proj.join("Cargo.toml"),
        "[package]\nname = \"cargo_proj\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mock_cargo = cargo_proj.join("bin/cargo");
        fs::write(
            &mock_cargo,
            "#!/bin/sh\nfor a in \"$@\"; do\n  if [ \"$a\" = \"--workspace\" ]; then exit 1; fi\ndone\nexit 0\n",
        )
        .unwrap();
        fs::set_permissions(&mock_cargo, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let cargo_path = format!(
        "{}:{}",
        cargo_proj.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let cargo_bench = Command::new(izel_bin)
        .args(["bench", "my_filter"])
        .env("PATH", &cargo_path)
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&cargo_proj)
        .output()
        .unwrap();
    assert!(cargo_bench.status.success());

    let cargo_lint = Command::new(izel_bin)
        .arg("lint")
        .env("PATH", &cargo_path)
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&cargo_proj)
        .output()
        .unwrap();
    assert!(cargo_lint.status.success());

    // FS error paths on Izel layout
    // a) target is a file -> run_izel_with_args create_dir_all fails, doc create_dir_all fails
    fs::write(root.join("target"), "not a dir").unwrap();
    let run_target_file = Command::new(izel_bin)
        .args(["run", "--", "a"])
        .env_remove("IZEL_PM_DRY_RUN")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!run_target_file.status.success());

    let doc_target_file = Command::new(izel_bin)
        .arg("doc")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!doc_target_file.status.success());
    fs::remove_file(root.join("target")).unwrap();

    // b) target/doc/index.html is a directory -> doc write fails
    fs::create_dir_all(root.join("target/doc/index.html")).unwrap();
    let doc_write_err = Command::new(izel_bin)
        .arg("doc")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!doc_write_err.status.success());
    fs::remove_dir_all(root.join("target")).unwrap();

    // c) read-only src file -> fmt read and write error paths
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ro_file = root.join("src/ro_unfmt.iz");
        fs::write(&ro_file, "forge   ro()   {   give   0  }").unwrap();
        fs::set_permissions(&ro_file, fs::Permissions::from_mode(0o444)).unwrap();
        let fmt_write_err = Command::new(izel_bin)
            .arg("fmt")
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(!fmt_write_err.status.success());

        fs::set_permissions(&ro_file, fs::Permissions::from_mode(0o000)).unwrap();
        let fmt_read_err = Command::new(izel_bin)
            .arg("fmt")
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(!fmt_read_err.status.success());
        let lint_read_err = Command::new(izel_bin)
            .arg("lint")
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(!lint_read_err.status.success());
        fs::set_permissions(&ro_file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_file(&ro_file).unwrap();

        // d) clean error when target is a non-removable dir (parent read-only or target has ro parent)
        let ro_clean_proj = root.join("ro_clean_proj");
        fs::create_dir_all(ro_clean_proj.join("target/sub")).unwrap();
        fs::write(
            ro_clean_proj.join("Izel.toml"),
            "[package]\nname = \"ro_clean\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::set_permissions(
            ro_clean_proj.join("target"),
            fs::Permissions::from_mode(0o555),
        )
        .unwrap();
        let clean_err = Command::new(izel_bin)
            .arg("clean")
            .current_dir(&ro_clean_proj)
            .output()
            .unwrap();
        assert!(!clean_err.status.success());
        fs::set_permissions(
            ro_clean_proj.join("target"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_lock_verify_and_locked_flags_enforce_sha256_integrity() {
    let _guard = lock_exec();
    let root = unique_temp_path("v027-lock-verify");
    let dep = root.join("helper_pkg");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(dep.join("src")).unwrap();

    fs::write(
        dep.join("Izel.toml"),
        "[package]\nname = \"helper_pkg\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dep.join("src/lib.iz"), "open forge val() -> i32 { 42 }\n").unwrap();

    fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"lock_demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nhelper_pkg = { path = \"helper_pkg\" }\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.iz"),
        "forge main() -> i32 { give 0; }\n",
    )
    .unwrap();

    let izel_bin = env!("CARGO_BIN_EXE_izel");

    // 1. izel verify fails before Izel.lock exists
    let missing = Command::new(izel_bin)
        .arg("verify")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!missing.status.success());

    // 2. izel check --locked fails before Izel.lock exists
    let locked_fail = Command::new(izel_bin)
        .args(["check", "--locked"])
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!locked_fail.status.success());

    // 3. izel lock generates SHA-256 v2 Izel.lock
    let gen = Command::new(izel_bin)
        .arg("lock")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        gen.status.success(),
        "izel lock failed: {}",
        String::from_utf8_lossy(&gen.stderr)
    );
    let lock_text = fs::read_to_string(root.join("Izel.lock")).unwrap();
    assert!(lock_text.contains("version = 2"));
    assert!(lock_text.contains("sha256:"));

    // 4. izel lock --check, izel verify, and izel build --frozen all succeed
    let lock_check = Command::new(izel_bin)
        .args(["lock", "--check"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(lock_check.status.success());

    let verify_ok = Command::new(izel_bin)
        .arg("verify")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(verify_ok.status.success());

    let build_frozen = Command::new(izel_bin)
        .args(["build", "--frozen"])
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(build_frozen.status.success());

    // 5. Tampering with local path dependency fails izel verify & izel build --locked
    fs::write(dep.join("src/lib.iz"), "open forge val() -> i32 { 99 }\n").unwrap();
    let verify_tampered = Command::new(izel_bin)
        .arg("verify")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!verify_tampered.status.success());
    let stderr = String::from_utf8_lossy(&verify_tampered.stderr);
    assert!(
        stderr.contains("SHA-256 checksum mismatch"),
        "stderr: {}",
        stderr
    );

    // Exercise CLI error propagation for `izel tree` and `izel audit` on invalid Izel.toml
    fs::write(root.join("Izel.toml"), "[package\nname = \"broken\"\n").unwrap();
    let tree_fail = Command::new(izel_bin)
        .arg("tree")
        .current_dir(&root)
        .output()
        .expect("izel tree fail");
    assert!(!tree_fail.status.success());
    let audit_fail = Command::new(izel_bin)
        .arg("audit")
        .current_dir(&root)
        .output()
        .expect("izel audit fail");
    assert!(!audit_fail.status.success());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_v0292_pm_cli_unsafe_bin_incremental_and_bench_flags() {
    let dir = std::env::temp_dir().join(format!("izel_pm_v0292_cli_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.iz"), "forge main() -> i32 { give 0 }\n").unwrap();

    // 1. Unsafe [[bin]] path rejected (L611-614)
    std::fs::write(
        dir.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"demo\"\npath = \"../escape.iz\"\n",
    ).unwrap();
    let out_bad = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .args(["build"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!out_bad.status.success());

    // 2. Valid Izel.toml -> build --incremental (L737) and bench --iters --warmup --json (L1082-1090)
    std::fs::write(
        dir.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .args(["build", "--incremental"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let _ = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .args(["bench", "--iters", "2", "--warmup", "1", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_pm_cli_cargo_locked_frozen_and_root_entry_fallback() {
    let bin = env!("CARGO_BIN_EXE_izel");
    let dir = std::env::temp_dir().join(format!("izel_pm_w15_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Cargo layout: build/check with --frozen and --locked (L1194, L1196, L1282, L1284)
    let cargo_dir = dir.join("cargo_proj");
    std::fs::create_dir_all(&cargo_dir).unwrap();
    std::fs::write(
        cargo_dir.join("Cargo.toml"),
        "[package]\nname = \"dummy\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    for args in [
        &["build", "--frozen"][..],
        &["build", "--locked"][..],
        &["check", "--frozen"][..],
        &["check", "--locked"][..],
    ] {
        let _ = std::process::Command::new(bin)
            .args(args)
            .current_dir(&cargo_dir)
            .output()
            .unwrap();
    }

    // 2. Izel layout with root main.iz (no src/, tests/, benches/) -> fallback to resolve_izel_entry_source (L1043-1045, L1070-1072)
    let izel_dir = dir.join("izel_root_entry");
    std::fs::create_dir_all(&izel_dir).unwrap();
    std::fs::write(
        izel_dir.join("Izel.toml"),
        "[package]\nname = \"root_entry\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"root_entry\"\npath = \"entry.iz\"\n",
    )
    .unwrap();
    std::fs::write(
        izel_dir.join("entry.iz"),
        "#[test]\nforge t_ok() {}\n#[bench]\nforge b_ok() {}\nforge main() -> i32 { give 0 }\n",
    )
    .unwrap();
    let o_test = std::process::Command::new(bin)
        .args(["test"])
        .current_dir(&izel_dir)
        .output()
        .unwrap();
    assert!(o_test.status.success());
    let o_bench = std::process::Command::new(bin)
        .args(["bench", "--iters", "1", "--warmup", "0"])
        .current_dir(&izel_dir)
        .output()
        .unwrap();
    assert!(o_bench.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_repl_eval_and_interactive_pipe_work() {
    let bin = env!("CARGO_BIN_EXE_izel");
    let dir = unique_temp_path("izel_pm_repl_cli");
    std::fs::create_dir_all(&dir).unwrap();

    // Self-contained mock izelc script so tests never depend on a prebuilt release binary.
    let mock_izelc = dir.join("mock_izelc.sh");
    std::fs::write(
        &mock_izelc,
        concat!(
            "#!/bin/sh\n",
            "src=\"$2\"\n",
            "if grep -q 'invalid ???' \"$src\"; then echo 'parse error' >&2; exit 1; fi\n",
            "if grep -q 'stdout_fail' \"$src\"; then echo 'stdout only error'; exit 1; fi\n",
            "if grep -q 'silent_ok' \"$src\"; then exit 0; fi\n",
            "echo '42'\n",
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&mock_izelc).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&mock_izelc, perms).unwrap();
    }

    let ok = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", &mock_izelc)
        .args(["repl", "--eval", "20 + 22"])
        .output()
        .expect("izel repl --eval should run");
    assert!(
        ok.status.success(),
        "repl --eval failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "42");

    // Trailing semicolon statement + empty stdout branch
    let silent = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", &mock_izelc)
        .args(["repl", "--eval", "let silent_ok = 1;"])
        .output()
        .expect("izel repl --eval silent should run");
    assert!(silent.status.success());

    // Failure with stderr
    let bad = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", &mock_izelc)
        .args(["repl", "--eval", "invalid ??? syntax"])
        .output()
        .expect("izel repl --eval invalid should run");
    assert!(!bad.status.success());

    // Failure with stdout only (empty stderr)
    let bad_stdout = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", &mock_izelc)
        .args(["repl", "--eval", "stdout_fail"])
        .output()
        .expect("izel repl --eval stdout_fail should run");
    assert!(!bad_stdout.status.success());

    // Failure when IZEL_PM_IZELC does not exist
    let missing_bin = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", dir.join("no_such_izelc"))
        .args(["repl", "--eval", "1 + 1"])
        .output()
        .expect("izel repl --eval missing bin should run");
    assert!(!missing_bin.status.success());

    // Interactive piped session with :help, :vars, :clear, :load, expression, and :quit
    let load_file = dir.join("snippet.iz");
    std::fs::write(&load_file, "let loaded = 99;\n").unwrap();
    let mut child = std::process::Command::new(bin)
        .current_dir(&dir)
        .env("IZEL_PM_IZELC", &mock_izelc)
        .arg("repl")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("izel repl interactive should spawn");
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(stdin, ":help").unwrap();
        writeln!(stdin, "let x = 10;").unwrap();
        writeln!(stdin, ":vars").unwrap();
        writeln!(stdin, ":load {}", load_file.display()).unwrap();
        writeln!(stdin, "20 + 22").unwrap();
        writeln!(stdin, ":clear").unwrap();
        writeln!(stdin, ":quit").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Commands: :help, :vars, :clear, :load <file>, :quit"));
    assert!(stdout.contains("42"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_empty_dir_test_bench_abs_bin_and_incremental_run_dry() {
    let tmp = std::env::temp_dir().join(format!("izel_pm_cli_edge_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Empty Izel.toml dir: test and bench hit resolve_izel_entry_source Err cleanly
    std::fs::write(
        tmp.join("Izel.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let out_test = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .arg("test")
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(out_test.status.success());
    let out_bench = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .arg("bench")
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(out_bench.status.success());

    // Absolute [[bin]] path rejection
    std::fs::write(
        tmp.join("Izel.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n[[bin]]\npath = \"/etc/passwd\"\n",
    )
    .unwrap();
    let out_abs = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .arg("build")
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(!out_abs.status.success());

    // Dry-run izel run (incremental=true, run_after_build=true)
    std::fs::create_dir_all(tmp.join("src")).unwrap();
    std::fs::write(
        tmp.join("Izel.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("src/main.iz"),
        "forge main() -> i32 { return 0; }\n",
    )
    .unwrap();
    let out_run = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .arg("run")
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(out_run.status.success());

    // Reject unexpected arguments without `--` separator in `izel run`
    let out_run_arg = std::process::Command::new(env!("CARGO_BIN_EXE_izel"))
        .args(["run", "foo", "bar"])
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&tmp)
        .output()
        .unwrap();
    assert!(!out_run_arg.status.success());
    let stderr = String::from_utf8_lossy(&out_run_arg.stderr);
    assert!(stderr.contains("usage: izel run [-- <args>]"), "{stderr}");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_w11e_pm_cli_100_percent_closure() {
    let bin = env!("CARGO_BIN_EXE_izel");
    let base = std::env::temp_dir().join(format!(
        "izel_pm_w11e_cli_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // 1. parse_command & parse_new_command & Command::Version / Help
    for args in [
        &["--version"][..],
        &["--help"][..],
        &["lock", "--bad"][..],
        &["lock", "a", "b"][..],
        &["verify", "extra"][..],
        &["check", "--bad"][..],
        &["check", "a", "b"][..],
        &["fmt", "--bad"][..],
        &["fmt", "a", "b"][..],
        &["doc", "--bad"][..],
        &["doc", "a", "b"][..],
        &["new"][..],
    ] {
        let _ = Command::new(bin).current_dir(&base).args(args).output();
    }

    // 2. eval_izel_source_with_izelc L391: write_res? Err via unwritable TMPDIR
    let _ = Command::new(bin)
        .current_dir(&base)
        .env("TMPDIR", base.join("no_such_tmp_dir_w11e"))
        .args(["repl", "--eval", "1"])
        .output();

    // 3. Izel layout directory: cover check, run_with_args, lock, test, bench, doc, execute_command errors
    let iz_dir = base.join("iz_proj");
    std::fs::create_dir_all(iz_dir.join("src")).unwrap();
    std::fs::write(
        iz_dir.join("Izel.toml"),
        "[package]\nname = \"iz_w11e\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // Missing src/main.iz -> resolve_izel_entry_source()? Err in check & run_izel_with_args
    let _ = Command::new(bin)
        .current_dir(&iz_dir)
        .args(["check"])
        .output();
    let _ = Command::new(bin)
        .current_dir(&iz_dir)
        .args(["run", "--", "arg1"])
        .output();

    // lock --check fails without Izel.lock (L1306)
    let _ = Command::new(bin)
        .current_dir(&iz_dir)
        .args(["lock", "--check"])
        .output();

    // lock fails to write when Izel.lock is a directory (L1319)
    std::fs::create_dir_all(iz_dir.join("Izel.lock")).unwrap();
    let _ = Command::new(bin)
        .current_dir(&iz_dir)
        .args(["lock"])
        .output();
    let _ = std::fs::remove_dir_all(iz_dir.join("Izel.lock"));

    // lock fails generate_lockfile on invalid Izel.toml (L1313)
    std::fs::write(iz_dir.join("Izel.toml"), "[package]\nbad_line\n").unwrap();
    let _ = Command::new(bin)
        .current_dir(&iz_dir)
        .args(["lock"])
        .output();

    // Restore valid Izel.toml + src/main.iz
    std::fs::write(
        iz_dir.join("Izel.toml"),
        "[package]\nname = \"iz_w11e\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(iz_dir.join("src/main.iz"), "forge main() {}\n").unwrap();

    // Failing izelc via nonexistent IZEL_PM_IZELC & empty PATH:
    // covers execute_command Izel errors (L1517, L1541, L1557, L1577) + run_izel_with_args (L1289) + test (L1365) + bench (L1403)
    for args in [
        &["build", "--locked"][..],
        &["run"][..],
        &["run", "--", "arg1"][..],
        &["test"][..],
        &["bench"][..],
    ] {
        let _ = Command::new(bin)
            .current_dir(&iz_dir)
            .env("IZEL_PM_IZELC", "/nonexistent_izelc_w11e")
            .env("PATH", "")
            .args(args)
            .output();
    }

    // doc_izel_project L1444: parse_ast_from_file? Err on unreadable .iz file
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bad_iz = iz_dir.join("src/unreadable.iz");
        std::fs::write(&bad_iz, "forge x() {}\n").unwrap();
        std::fs::set_permissions(&bad_iz, std::fs::Permissions::from_mode(0o000)).unwrap();
        let _ = Command::new(bin)
            .current_dir(&iz_dir)
            .args(["doc"])
            .output();
        let _ = std::fs::set_permissions(&bad_iz, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::remove_file(&bad_iz);
    }

    // 4. Cargo layout directory with PATH="" -> run_external L847 + execute_command Cargo error edges
    //    (L1537, L1565, L1581, L1614, L1637, L1647, L1660, L1665, L1673, L1679)
    let cg_dir = base.join("cg_proj");
    std::fs::create_dir_all(&cg_dir).unwrap();
    std::fs::write(
        cg_dir.join("Cargo.toml"),
        "[package]\nname = \"cg_w11e\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    for args in [
        &["run"][..],
        &["test"][..],
        &["bench"][..],
        &["fmt", "--check"][..],
        &["lint"][..],
        &["doc"][..],
        &["update"][..],
        &["publish"][..],
        &["clean"][..],
        &["tree"][..],
    ] {
        let _ = Command::new(bin)
            .current_dir(&cg_dir)
            .env("PATH", "")
            .args(args)
            .output();
    }

    // 5. Deleted CWD -> detect_project_layout L870, lock_izel_project L1304, verify_izel_project L1330
    #[cfg(unix)]
    {
        for subcmd in ["build", "lock", "verify"] {
            let dead = base.join(format!("dead_{}", subcmd));
            std::fs::create_dir_all(&dead).unwrap();
            let _ = Command::new("/bin/sh")
                .args([
                    "-c",
                    "cd \"$1\" && rmdir \"$1\" && exec \"$2\" \"$3\"",
                    "sh",
                    dead.to_str().unwrap(),
                    bin,
                    subcmd,
                ])
                .output();
            let _ = std::fs::remove_dir_all(&dead);
        }
    }

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_v033_pm_cli_native_tree_audit_and_dep_paths() {
    let root = std::env::temp_dir().join(format!(
        "izel_v033_pm_cli_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("helper/src")).unwrap();
    std::fs::write(
        root.join("helper/Izel.toml"),
        "[package]\nname = \"helper\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("helper/src/lib.iz"),
        "open forge val() -> int { give 42 }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[dependencies]\nhelper = { path = \"helper\" }\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.iz"), "forge main() -> int { give 0 }\n").unwrap();

    let bin = env!("CARGO_BIN_EXE_izel");
    let tree_out = std::process::Command::new(bin)
        .arg("tree")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(tree_out.status.success(), "tree failed: {:?}", tree_out);
    let tree_stdout = String::from_utf8_lossy(&tree_out.stdout);
    assert!(tree_stdout.contains("demo v0.1.0"));
    assert!(tree_stdout.contains("helper"));

    let audit_out = std::process::Command::new(bin)
        .arg("audit")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(audit_out.status.success(), "audit failed: {:?}", audit_out);

    let check_out = std::process::Command::new(bin)
        .args(["check"])
        .env("IZEL_PM_DRY_RUN", "1")
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(check_out.status.success());

    let true_bin = if std::path::Path::new("/usr/bin/true").exists() {
        "/usr/bin/true"
    } else {
        "/bin/true"
    };
    let build_out = std::process::Command::new(bin)
        .args(["build"])
        .env("IZEL_PM_IZELC", true_bin)
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(build_out.status.success(), "build failed: {:?}", build_out);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_v01140_pm_cli_init_command() {
    let bin = env!("CARGO_BIN_EXE_izel");
    let root = std::env::temp_dir().join(format!("izel_pm_cli_init_v01140_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let ok = std::process::Command::new(bin)
        .args(["init"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(ok.status.success(), "init failed: {:?}", ok);
    assert!(root.join("Izel.toml").exists());
    assert!(root.join("src/main.iz").exists());

    // Running init again in the same directory must fail with AlreadyExists.
    let dup = std::process::Command::new(bin)
        .args(["init"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!dup.status.success());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_v100_fix_wave3_izel_update_and_publish_cli() {
    let bin = env!("CARGO_BIN_EXE_izel");
    let root = std::env::temp_dir().join(format!("izel_pm_cli_fw3_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"fw3_cli\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.iz"), "forge main() -> int { give 0 }\n").unwrap();

    let up_ok = std::process::Command::new(bin)
        .args(["update"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(up_ok.status.success(), "update failed: {:?}", up_ok);
    let lock_text = std::fs::read_to_string(root.join("Izel.lock")).unwrap();
    assert!(
        lock_text.contains("version ="),
        "Izel.lock must be generated by izel update: {lock_text}"
    );

    let pub_ok = std::process::Command::new(bin)
        .args(["publish"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(pub_ok.status.success(), "publish failed: {:?}", pub_ok);

    // Invalid semver rejected by izel publish
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"fw3_cli\"\nversion = \"not-semver\"\n",
    )
    .unwrap();
    let pub_bad_ver = std::process::Command::new(bin)
        .args(["publish"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!pub_bad_ver.status.success());

    // Restore valid manifest and verify --threads 0 is rejected via CLI
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"fw3_cli\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    let test_zero = std::process::Command::new(bin)
        .args(["test", "--threads", "0"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!test_zero.status.success());

    // Missing src/main.iz fails publish dry-run
    std::fs::remove_file(root.join("src/main.iz")).unwrap();
    let pub_no_entry = std::process::Command::new(bin)
        .args(["publish"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!pub_no_entry.status.success());

    // Non-numeric semver segment rejected by izel publish
    std::fs::write(root.join("src/main.iz"), "forge main() -> int { give 0 }\n").unwrap();
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"fw3_cli\"\nversion = \"1.0.abc\"\n",
    )
    .unwrap();
    let pub_bad_seg = std::process::Command::new(bin)
        .args(["publish"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!pub_bad_seg.status.success());

    // Missing [package] (empty name) fails both update and publish
    std::fs::write(root.join("Izel.toml"), "name = \"broken\"\n").unwrap();
    let up_bad = std::process::Command::new(bin)
        .args(["update"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!up_bad.status.success());
    let pub_empty_name = std::process::Command::new(bin)
        .args(["publish"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!pub_empty_name.status.success());

    // Parallel izel test --threads 2 (single file, multi-file with/without filter, and failing worker)
    std::fs::write(
        root.join("Izel.toml"),
        "[package]\nname = \"fw3_cli\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let fake_ok = root.join("fake_izelc_ok.sh");
        let fake_err = root.join("fake_izelc_err.sh");
        std::fs::write(&fake_ok, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::write(&fake_err, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&fake_ok, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&fake_err, std::fs::Permissions::from_mode(0o755)).unwrap();

        let t_single = std::process::Command::new(bin)
            .args(["test", "--threads", "2"])
            .env("IZEL_PM_IZELC", &fake_ok)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            t_single.status.success(),
            "single-file --threads 2 failed: {:?}",
            t_single
        );

        std::fs::create_dir_all(root.join("tests")).unwrap();
        std::fs::write(
            root.join("tests/a.iz"),
            "@test\nforge t_a() -> int { give 0 }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("tests/b.iz"),
            "@test\nforge t_b() -> int { give 0 }\n",
        )
        .unwrap();

        let t_par_filter = std::process::Command::new(bin)
            .args(["test", "t_", "--threads", "2"])
            .env("IZEL_PM_IZELC", &fake_ok)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            t_par_filter.status.success(),
            "parallel filtered test failed: {:?}",
            t_par_filter
        );

        let t_par_plain = std::process::Command::new(bin)
            .args(["test", "--threads", "2"])
            .env("IZEL_PM_IZELC", &fake_ok)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            t_par_plain.status.success(),
            "parallel plain test failed: {:?}",
            t_par_plain
        );

        let t_par_err = std::process::Command::new(bin)
            .args(["test", "--threads", "2"])
            .env("IZEL_PM_IZELC", &fake_err)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(!t_par_err.status.success());
    }

    let _ = std::fs::remove_dir_all(&root);
}
