use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_temp_iz(name: &str, src: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let path = std::env::temp_dir().join(format!("izel_test_runner_{}_{}_{}.iz", name, pid, n));
    fs::write(&path, src).expect("write temp .iz");
    path
}

fn izelc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_izelc")
}

#[test]
fn izelc_test_discovers_and_runs_passing_tests() {
    let src = r#"
forge helper(a: i32, b: i32) -> i32 {
    give a + b;
}

@test
forge test_i32_pass() -> i32 {
    given helper(20, 22) == 42 {
        give 0;
    }
    give 1;
}

@test
forge test_bool_pass() -> bool {
    give helper(3, 4) == 7;
}

@test
forge test_void_pass() {
    let x: i32 = helper(1, 2);
    given x == 3 {
        give;
    }
}
"#;
    let file = unique_temp_iz("passing", src);
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .output()
        .expect("run izelc --test");
    let _ = fs::remove_file(&file);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "expected exit 0, stdout:\n{}\nstderr:\n{}",
        stdout,
        stderr
    );
    assert!(stdout.contains("running 3 test(s)"), "stdout:\n{}", stdout);
    assert!(stdout.contains("test test_i32_pass ... ok"));
    assert!(stdout.contains("test test_bool_pass ... ok"));
    assert!(stdout.contains("test test_void_pass ... ok"));
    assert!(stdout.contains("test result: ok. 3 passed; 0 failed"));
}

#[test]
fn izelc_test_reports_failing_tests_and_exits_nonzero() {
    let src = r#"
@test
forge test_ok() -> i32 {
    give 0;
}

@test
forge test_fail_code() -> i32 {
    give 42;
}

@test
forge test_fail_bool() -> bool {
    give false;
}
"#;
    let file = unique_temp_iz("failing", src);
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .output()
        .expect("run izelc --test");
    let _ = fs::remove_file(&file);

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "expected non-zero exit");
    assert!(stdout.contains("running 3 test(s)"), "stdout:\n{}", stdout);
    assert!(stdout.contains("test test_ok ... ok"));
    assert!(stdout.contains("test test_fail_code ... FAILED (exit code 42)"));
    assert!(stdout.contains("test test_fail_bool ... FAILED (returned false)"));
    assert!(stdout.contains("test result: FAILED. 1 passed; 2 failed"));
}

#[test]
fn izelc_test_filter_runs_only_matching_tests() {
    let src = r#"
@test
forge test_math_add() -> i32 {
    give 0;
}

@test
forge test_unrelated_failure() -> i32 {
    give 9;
}
"#;
    let file = unique_temp_iz("filter", src);
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .arg("--test-filter")
        .arg("math")
        .output()
        .expect("run izelc --test --test-filter");
    let _ = fs::remove_file(&file);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "expected exit 0 when failing test is filtered out, stdout:\n{}\nstderr:\n{}",
        stdout,
        stderr
    );
    assert!(stdout.contains("running 1 test(s)"));
    assert!(stdout.contains("test test_math_add ... ok"));
    assert!(!stdout.contains("test_unrelated_failure"));
    assert!(stdout.contains("test result: ok. 1 passed; 0 failed"));
}

#[test]
fn izelc_test_rejects_cross_compile_target() {
    let src = r#"
@test
forge test_noop() -> i32 {
    give 0;
}
"#;
    let file = unique_temp_iz("cross", src);
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .arg("--target")
        .arg("aarch64-unknown-linux-gnu")
        .output()
        .expect("run izelc --test --target");
    let _ = fs::remove_file(&file);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be combined with cross-compilation"),
        "stderr:\n{}",
        stderr
    );
}

#[test]
fn izelc_test_i64_high_bit_nonzero_fails() {
    let src = r#"
@test
forge test_i64_high_bit() -> i64 {
    let a: i64 = 65536;
    give a * a;
}
"#;
    let file = unique_temp_iz("i64_high", src);
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .output()
        .expect("run izelc --test");
    let _ = fs::remove_file(&file);

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !output.status.success(),
        "expected non-zero i64 (1<<32) to fail, stdout:\n{}",
        stdout
    );
    assert!(stdout.contains("test test_i64_high_bit ... FAILED"));
    assert!(stdout.contains("test result: FAILED. 0 passed; 1 failed"));
}

#[test]
fn izelc_test_rejects_output_flag() {
    let src = r#"
@test
forge test_fail_guard() -> i32 {
    give 1;
}
"#;
    let file = unique_temp_iz("test_out_flag", src);
    let out_bin = file.with_extension("bin");
    let output = Command::new(izelc_bin())
        .arg(&file)
        .arg("--test")
        .arg("-o")
        .arg(&out_bin)
        .output()
        .expect("run izelc --test -o");
    let _ = fs::remove_file(&file);
    let _ = fs::remove_file(&out_bin);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be combined with -o/--output"),
        "stderr:\n{}",
        stderr
    );
}
