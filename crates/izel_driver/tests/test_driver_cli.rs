use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_NONCE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_file(ext: &str, content: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.push(format!(
        "izel-driver-test-{}-{}-{}.{}",
        std::process::id(),
        nonce,
        serial,
        ext
    ));
    fs::write(&path, content).expect("failed to write temp fixture");
    path
}

fn run_izelc(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(args)
        .output()
        .expect("failed to execute izelc")
}

fn run_izelc_with_null_stdin(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to execute izelc")
}

fn collect_iz_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("failed to read directory");
    for entry in entries {
        let path = entry.expect("failed to read directory entry").path();
        if path.is_dir() {
            collect_iz_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("iz") {
            out.push(path);
        }
    }
}

#[test]
fn cli_fmt_subcommand_formats_source_file() {
    let input = temp_file("iz", "forge main() { give 0 }");
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc(&["fmt", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "fmt command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("Izel Compiler"));
    assert!(stdout.contains("forge main()"));
}

#[test]
fn cli_fmt_subcommand_reports_missing_file_error() {
    let mut missing = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    missing.push(format!("izel-driver-missing-{}-{}.iz", nonce, serial));
    let missing_arg = missing.to_string_lossy().to_string();

    let output = run_izelc(&["fmt", &missing_arg]);

    assert!(!output.status.success(), "fmt should fail for missing file");
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("No such file") || combined.contains("os error"),
        "missing-file error was not surfaced: {combined}"
    );
}

#[test]
fn cli_deps_subcommand_loads_manifest() {
    let manifest = temp_file(
        "toml",
        r#"[package]
name = "demo"
version = "0.1.0"

[dependencies]
"#,
    );
    let manifest_arg = manifest.to_string_lossy().to_string();

    let output = run_izelc(&["deps", &manifest_arg]);
    let _ = fs::remove_file(&manifest);

    assert!(
        output.status.success(),
        "deps command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Loaded manifest for package: demo v0.1.0"));
}

#[test]
fn cli_deps_subcommand_fails_for_missing_manifest() {
    let mut missing = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    missing.push(format!("izel-driver-missing-{}-{}.toml", nonce, serial));
    let missing_arg = missing.to_string_lossy().to_string();

    let output = run_izelc(&["deps", &missing_arg]);

    assert!(
        !output.status.success(),
        "deps should fail for missing manifest path"
    );
}

#[test]
fn cli_deps_subcommand_fails_for_invalid_manifest() {
    let manifest = temp_file(
        "toml",
        r#"[package]
name = "broken"
version =
"#,
    );
    let manifest_arg = manifest.to_string_lossy().to_string();

    let output = run_izelc(&["deps", &manifest_arg]);
    let _ = fs::remove_file(&manifest);

    assert!(
        !output.status.success(),
        "deps should fail for malformed manifest"
    );

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("failed")
            || combined.contains("Failed")
            || combined.contains("error")
            || combined.contains("Error")
            || combined.contains("invalid"),
        "invalid-manifest error was not surfaced: {combined}"
    );
}

#[test]
fn cli_compile_path_emits_llvm_ir_for_valid_source() {
    let input = temp_file("iz", "forge main() { give 0 }");
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc(&[&input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Type checking..."));
    assert!(stdout.contains("Generating LLVM IR..."));
    assert!(stdout.contains("--- LLVM IR ---"));
}

#[test]
fn cli_compile_with_run_flag_executes_jit_path() {
    let input = temp_file("iz", "forge main() { give 0 }");
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--- JIT Execution ---"));
    assert!(stdout.contains("JIT Exit Code:"));
}

#[test]
fn cli_compile_with_run_flag_normalizes_string_escapes() {
    let input = temp_file(
        "iz",
        r#"@intrinsic("io_print_str")
forge print(msg: str)

forge main() -> int {
    print("line1\nline2\t\x41")
    give 0
}"#,
    );
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("line1\nline2\tA"));
}

#[test]
fn cli_compile_path_surfaces_type_errors() {
    let input = temp_file("iz", "forge main() -> i32 { true }");
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc(&[&input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        !output.status.success(),
        "type error should fail compilation"
    );

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("Block return type mismatch"));
}

#[test]
fn cli_lsp_subcommand_is_reachable_in_test_mode() {
    let output = run_izelc_with_null_stdin(&["lsp"]);
    assert!(
        output.status.success(),
        "lsp command failed with closed stdin: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "lsp command must not write banner text to stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn cli_without_input_reports_required_input_message() {
    let output = run_izelc(&[]);

    assert!(!output.status.success());
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("Input file required for compilation"));
}

#[test]
fn cli_compilation_corpus_does_not_panic_or_crash() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();

    for rel in ["examples", "tests", "std", "library", "compiler"] {
        let dir = repo_root.join(rel);
        if dir.exists() {
            collect_iz_files(&dir, &mut files);
        }
    }

    files.sort();
    files.dedup();
    assert!(!files.is_empty(), "expected at least one .iz corpus file");

    for path in files {
        let arg = path.to_string_lossy().to_string();
        let output = run_izelc(&[&arg]);

        assert!(
            output.status.code().is_some(),
            "izelc terminated by signal for {}",
            arg
        );

        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !combined.contains("thread 'main' panicked"),
            "izelc panicked while compiling {}\n{}",
            arg,
            combined
        );
    }
}

#[test]
fn cli_emit_supports_intermediate_stages_and_output_file() {
    let input = temp_file("iz", "forge main() -> int { give 42 }");
    let input_arg = input.to_string_lossy().to_string();

    for (stage, marker) in [
        ("tokens", "--- Tokens ---"),
        ("cst", "--- CST ---"),
        ("ast", "--- AST ---"),
        ("hir", "--- HIR ---"),
        ("mir", "--- MIR ---"),
        ("llvm-ir", "--- LLVM IR ---"),
    ] {
        let output = run_izelc(&["--emit", stage, &input_arg]);
        assert!(
            output.status.success(),
            "--emit {} failed: {}",
            stage,
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(marker),
            "--emit {} output missing '{}': {}",
            stage,
            marker,
            stdout
        );
    }

    let out_file = temp_file("ll", "");
    let out_arg = out_file.to_string_lossy().to_string();
    let output = run_izelc(&["--emit", "llvm-ir", "-o", &out_arg, &input_arg]);
    assert!(
        output.status.success(),
        "--emit llvm-ir -o failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = fs::read_to_string(&out_file).expect("output file should exist");
    assert!(
        written.contains("define") && written.contains("main"),
        "expected LLVM IR in output file, got: {}",
        written
    );

    let bad = run_izelc(&["--emit", "unknown_stage", &input_arg]);
    assert!(!bad.status.success(), "unknown --emit target should fail");

    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(&out_file);
}

#[test]
fn cli_method_calls_borrow_receiver_without_copy_errors() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for rel in [
        "examples/collections_test.iz",
        "sample_applications/018_sliding_window_deque_max.iz",
        "sample_applications/100_stage3_selfhost_crc_fib_verify.iz",
    ] {
        let path = repo_root.join(rel);
        let arg = path.to_string_lossy().to_string();
        let output = run_izelc(&[&arg]);
        assert!(
            output.status.success(),
            "izelc failed for {}: {}",
            rel,
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("Borrow Check Error"),
            "unexpected borrow check error for {}:\n{}",
            rel,
            stderr
        );
    }
}

#[test]
fn cli_target_triple_sets_llvm_module_triple_and_rejects_jit() {
    let src_path = temp_file("iz", "forge main() -> i32 { give 0; }");
    let src_str = src_path.to_str().unwrap();

    let ok_out = run_izelc(&[
        src_str,
        "--target",
        "wasm32-unknown-unknown",
        "--emit",
        "llvm-ir",
    ]);
    assert!(ok_out.status.success(), "{:?}", ok_out);
    let stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(stdout.contains("target triple = \"wasm32-unknown-unknown\""));

    let err_out = run_izelc(&[src_str, "--target", "wasm32-unknown-unknown", "--run"]);
    assert!(!err_out.status.success());
    let stderr = String::from_utf8_lossy(&err_out.stderr);
    assert!(stderr.contains("cannot be combined with cross-compilation --target"));

    let _ = fs::remove_file(src_path);
}

#[test]
fn cli_native_emission_and_session_flags_work() {
    let src = temp_file("iz", "forge main() -> int { give 42 }");
    let src_arg = src.to_str().unwrap();

    let obj_path = src.with_extension("o");
    let asm_path = src.with_extension("s");
    let bin_path = src.with_extension("out");

    let obj_out = run_izelc(&[
        "--emit",
        "obj",
        "-O",
        "1",
        "-o",
        obj_path.to_str().unwrap(),
        src_arg,
    ]);
    assert!(obj_out.status.success(), "{:?}", obj_out);
    assert!(obj_path.exists());

    let asm_out = run_izelc(&[
        "--emit",
        "asm",
        "-O",
        "2",
        "--target-cpu",
        "generic",
        "-o",
        asm_path.to_str().unwrap(),
        src_arg,
    ]);
    assert!(asm_out.status.success(), "{:?}", asm_out);
    assert!(asm_path.exists());

    let bin_out = run_izelc(&[
        "--emit",
        "bin",
        "-O",
        "3",
        "--lto",
        "--strip",
        "--no-std",
        "--check-effects",
        "--keep-witnesses",
        "-o",
        bin_path.to_str().unwrap(),
        src_arg,
    ]);
    assert!(bin_out.status.success(), "{:?}", bin_out);
    let exec_status = Command::new(&bin_path).status().unwrap();
    assert_eq!(exec_status.code(), Some(42));

    // Default -o without --emit produces executable
    let default_bin = src.with_extension("default_bin");
    let def_out = run_izelc(&["--debug", "-o", default_bin.to_str().unwrap(), src_arg]);
    assert!(def_out.status.success(), "{:?}", def_out);
    let def_status = Command::new(&default_bin).status().unwrap();
    assert_eq!(def_status.code(), Some(42));

    // Error format json and invalid error format
    let bad_src = temp_file("iz", "forge main() -> i32 { true }");
    let json_err = run_izelc(&["--error-format", "json", bad_src.to_str().unwrap()]);
    assert!(!json_err.status.success());
    assert!(String::from_utf8_lossy(&json_err.stderr).contains("\"severity\":\"error\""));

    let bad_fmt = run_izelc(&["--error-format", "xml", src_arg]);
    assert!(!bad_fmt.status.success());

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&bad_src);
    let _ = fs::remove_file(&obj_path);
    let _ = fs::remove_file(&asm_path);
    let _ = fs::remove_file(&bin_path);
    let _ = fs::remove_file(&default_bin);
}

#[test]
fn cli_emit_obj_asm_bin_default_paths_and_opt_loop() {
    let src = temp_file(
        "iz",
        "forge main() -> int { ~ x = 0; ~ i = 0; while i < 3 { i = i + 1; x = 10; } give x }",
    );
    let src_arg = src.to_str().unwrap();

    for stage in ["obj", "asm", "bin"] {
        let out = run_izelc(&["--emit", stage, "-O", "2", src_arg]);
        assert!(out.status.success(), "--emit {} failed: {:?}", stage, out);
    }

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(src.with_extension("o"));
    let _ = fs::remove_file(src.with_extension("s"));
    let _ = fs::remove_file(src.with_extension(""));
}

#[test]
fn cli_borrow_check_errors_abort_compilation_including_inside_ward() {
    let dir = std::env::temp_dir().join("izel_borrow_abort_test");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ward_borrow_err.iz");
    std::fs::write(
        &file,
        "ward bad {\n    forge check() {\n        let x = 10;\n        let y = &~x;\n        let z = &x;\n    }\n}\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .output()
        .expect("run izelc");
    assert!(
        !output.status.success(),
        "expected non-zero status for borrow error inside ward"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Borrow Check Error"),
        "expected borrow check diagnostic, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_std_str_module_runs_end_to_end() {
    let dir = std::env::temp_dir().join("izel_std_str_e2e_test");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("str_demo.iz");
    std::fs::write(
        &file,
        r#"draw std/str
draw std/io

forge main() -> int {
    let s = "izel-lang"
    println_int(len(s))
    println_int(byte_at(s, 0))
    given !is_empty(s) && is_empty("") {
        println("empty-ok")
    }
    given eq(s, "izel-lang") && !eq(s, "other") {
        println("eq-ok")
    }
    given starts_with(s, "izel") && ends_with(s, "lang") && contains(s, "-la") && !contains(s, "xyz") {
        println("match-ok")
    }
    give 0
}
"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&repo_root)
        .arg(&file)
        .arg("--run")
        .output()
        .expect("run izelc --run");
    assert!(
        output.status.success(),
        "izelc --run failed ({:?}): stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("9\n"), "stdout: {stdout}");
    assert!(stdout.contains("105\n"), "stdout: {stdout}");
    assert!(stdout.contains("empty-ok\n"), "stdout: {stdout}");
    assert!(stdout.contains("eq-ok\n"), "stdout: {stdout}");
    assert!(stdout.contains("match-ok\n"), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_emit_query_stats_reports_memoized_hits_and_dependencies() {
    let dir = std::env::temp_dir().join(format!("izel_cli_qstats_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("qstats.iz");
    std::fs::write(
        &file,
        r#"
draw std/str

forge main() -> int {
    give len("izel")
}
"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&repo_root)
        .arg(&file)
        .arg("--emit")
        .arg("query-stats")
        .output()
        .expect("run izelc --emit query-stats");
    assert!(
        output.status.success(),
        "izelc --emit query-stats failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("revision: "), "stdout: {stdout}");
    assert!(stdout.contains("hits: 2"), "stdout: {stdout}");
    assert!(stdout.contains("misses: 9"), "stdout: {stdout}");
    assert!(stdout.contains("ast_deps: cst:"), "stdout: {stdout}");
    assert!(stdout.contains("hir_deps: ast:"), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_emit_lint_reports_ast_warnings() {
    let dir = std::env::temp_dir().join(format!("izel_cli_lint_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lint_case.iz");
    std::fs::write(
        &file,
        r#"
forge BadName() -> int {
    let ~x = 1
    x = x
    give x
}
"#,
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .arg("--emit")
        .arg("lint")
        .output()
        .expect("run izelc --emit lint");
    assert!(
        output.status.success(),
        "izelc --emit lint failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("warning[W0001]: forge 'BadName' should use snake_case naming"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("warning[W0006]: redundant self-assignment to 'x'"),
        "stdout: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_std_math_module_runs_end_to_end() {
    let dir = std::env::temp_dir().join(format!("izel_cli_std_math_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("std_math_demo.iz");
    std::fs::write(
        &file,
        r#"
draw std/math
draw std/io

forge main() -> int {
    println_int(min(9, -3))
    println_int(max(9, -3))
    println_int(clamp(42, 0, 10))
    println_int(sign(-99))
    println_int(pow(2, 10))
    println_int(gcd(48, 18))
    println_int(lcm(12, 18))
    given is_even(42) && is_odd(43) {
        println("parity-ok")
    }
    give 0
}
"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&repo_root)
        .arg(&file)
        .arg("--run")
        .output()
        .expect("run izelc --run");
    assert!(
        output.status.success(),
        "izelc --run failed ({:?}): stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("-3\n"), "stdout: {stdout}");
    assert!(stdout.contains("9\n"), "stdout: {stdout}");
    assert!(stdout.contains("10\n"), "stdout: {stdout}");
    assert!(stdout.contains("-1\n"), "stdout: {stdout}");
    assert!(stdout.contains("1024\n"), "stdout: {stdout}");
    assert!(stdout.contains("6\n"), "stdout: {stdout}");
    assert!(stdout.contains("36\n"), "stdout: {stdout}");
    assert!(stdout.contains("parity-ok\n"), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_emit_doc_and_doc_html_outputs() {
    let dir = std::env::temp_dir().join(format!("izel_cli_doc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("doc_demo.iz");
    std::fs::write(
        &file,
        r#"
@doc("Adds two integers.")
forge add(a: int, b: int) -> int {
    give a + b
}
"#,
    )
    .unwrap();

    let md_out = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .arg("--emit")
        .arg("doc")
        .output()
        .expect("run izelc --emit doc");
    assert!(md_out.status.success());
    let md_stdout = String::from_utf8_lossy(&md_out.stdout);
    assert!(
        md_stdout.contains("# Module Documentation"),
        "md: {md_stdout}"
    );
    assert!(md_stdout.contains("Adds two integers."), "md: {md_stdout}");

    let html_out = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .arg("--emit")
        .arg("doc-html")
        .output()
        .expect("run izelc --emit doc-html");
    assert!(html_out.status.success());
    let html_stdout = String::from_utf8_lossy(&html_out.stdout);
    assert!(
        html_stdout.contains("<title>doc_demo</title>"),
        "html: {html_stdout}"
    );
    assert!(
        html_stdout.contains("Adds two integers."),
        "html: {html_stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_std_bits_module_runs_end_to_end() {
    let dir = std::env::temp_dir().join(format!("izel_cli_std_bits_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("std_bits_demo.iz");
    std::fs::write(
        &file,
        r#"
draw std/bits
draw std/io

forge main() -> int {
    println_int(bit_set(0, 3))
    println_int(bit_clear(15, 1))
    println_int(bit_toggle(10, 0))
    println_int(popcount(255))
    println_int(ctz(40))
    println_int(next_power_of_two(19))
    println_int(highest_bit(64))
    given bit_get(8, 3) && !bit_get(8, 2) && is_power_of_two(64) && !is_power_of_two(18) {
        println("bits-ok")
    }
    give 0
}
"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&repo_root)
        .arg(&file)
        .arg("--run")
        .output()
        .expect("run izelc --run");
    assert!(
        output.status.success(),
        "izelc --run failed ({:?}): stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("8\n"), "stdout: {stdout}");
    assert!(stdout.contains("13\n"), "stdout: {stdout}");
    assert!(stdout.contains("11\n"), "stdout: {stdout}");
    assert!(stdout.contains("8\n"), "stdout: {stdout}");
    assert!(stdout.contains("3\n"), "stdout: {stdout}");
    assert!(stdout.contains("32\n"), "stdout: {stdout}");
    assert!(stdout.contains("6\n"), "stdout: {stdout}");
    assert!(stdout.contains("bits-ok\n"), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_std_edge_cases_run_end_to_end() {
    let dir = std::env::temp_dir().join(format!("izel_cli_std_edges_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("std_edges_demo.iz");
    std::fs::write(
        &file,
        r#"
draw std/bits
draw std/math
draw std/io
draw std/tui

forge main() -> int {
    println_int(next_power_of_two(1073741825))
    println_int(popcount(-1))
    println_int(popcount(-2147483648))
    println_int(bit_set(5, -1))
    println_int(bit_set(5, 32))
    println_int(bit_clear(5, 99))
    println_int(bit_toggle(5, -2))
    given !bit_get(1, -1) && !bit_get(1, 32) {
        println("bounds-ok")
    }
    println_int(pow(2, -3))
    println_int(gcd(-2147483648, 4))
    println_int(gcd(-12, 8))
    println_int(lcm(-6, 4))
    print_int(7)
    println_int(8)
    tui_progress("big", 50000000, 100000000)
    give 0
}
"#,
    )
    .unwrap();

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(&repo_root)
        .arg(&file)
        .arg("--run")
        .output()
        .expect("run izelc --run");
    assert!(
        output.status.success(),
        "izelc --run failed ({:?}): stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("0\n"), "stdout: {stdout}");
    assert!(stdout.contains("32\n"), "stdout: {stdout}");
    assert!(stdout.contains("1\n"), "stdout: {stdout}");
    assert!(stdout.contains("5\n"), "stdout: {stdout}");
    assert!(stdout.contains("bounds-ok\n"), "stdout: {stdout}");
    assert!(stdout.contains("4\n"), "stdout: {stdout}");
    assert!(stdout.contains("12\n"), "stdout: {stdout}");
    assert!(stdout.contains("78\n"), "stdout: {stdout}");
    assert!(stdout.contains("big: 50\n"), "stdout: {stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn debug_flag_emits_dwarf_metadata_in_llvm_ir_and_object_file() {
    let fixture = temp_file(
        "iz",
        "forge add_vals(a: i32, b: i32) -> i32 {\n    let sum: i32 = a + b;\n    give sum;\n}\nforge main() -> i32 {\n    give add_vals(20, 22);\n}\n",
    );

    let ir_out = run_izelc(&["-g", fixture.to_str().unwrap(), "--emit", "llvm-ir"]);
    assert!(
        ir_out.status.success(),
        "izelc -g --emit llvm-ir failed: {}",
        String::from_utf8_lossy(&ir_out.stderr)
    );
    let ir_stdout = String::from_utf8_lossy(&ir_out.stdout);
    assert!(
        ir_stdout.contains("!llvm.dbg.cu"),
        "missing !llvm.dbg.cu in IR"
    );
    assert!(
        ir_stdout.contains("!DICompileUnit"),
        "missing !DICompileUnit in IR"
    );
    assert!(
        ir_stdout.contains("!DISubprogram"),
        "missing !DISubprogram in IR"
    );
    assert!(
        ir_stdout.contains("!DILocation"),
        "missing !DILocation in IR"
    );
    assert!(
        ir_stdout.contains("Dwarf Version"),
        "missing Dwarf Version flag in IR"
    );
    assert!(
        ir_stdout.contains("Debug Info Version"),
        "missing Debug Info Version flag in IR"
    );

    let obj_path = fixture.with_extension("o");
    let obj_out = run_izelc(&[
        "-g",
        fixture.to_str().unwrap(),
        "--emit",
        "obj",
        "-o",
        obj_path.to_str().unwrap(),
    ]);
    assert!(
        obj_out.status.success(),
        "izelc -g --emit obj failed: {}",
        String::from_utf8_lossy(&obj_out.stderr)
    );
    let obj_bytes = fs::read(&obj_path).expect("object file should exist");
    let obj_lossy = String::from_utf8_lossy(&obj_bytes);
    assert!(
        obj_lossy.contains(".debug_info") || obj_lossy.contains("__debug_info"),
        "compiled object missing DWARF .debug_info section"
    );
    assert!(
        obj_lossy.contains(".debug_line") || obj_lossy.contains("__debug_line"),
        "compiled object missing DWARF .debug_line section"
    );

    let _ = fs::remove_file(&obj_path);
    let _ = fs::remove_file(&fixture);
}

#[test]
fn explain_flag_and_json_error_codes_work() {
    let explain_ok = run_izelc(&["--explain", "E0301"]);
    assert!(explain_ok.status.success());
    let stdout = String::from_utf8_lossy(&explain_ok.stdout);
    assert!(stdout.contains("E0301 [typeck]: Type mismatch"));

    let explain_warn = run_izelc(&["--explain", "W0009"]);
    assert!(explain_warn.status.success());
    assert!(String::from_utf8_lossy(&explain_warn.stdout).contains("W0009 [lint]:"));

    let explain_bad = run_izelc(&["--explain", "Z9999"]);
    assert!(!explain_bad.status.success());

    let bad_fixture = temp_file(
        "iz",
        "forge main() -> i32 {\n    let x: i32 = \"not_an_int\";\n    give x;\n}\n",
    );
    let json_err = run_izelc(&[bad_fixture.to_str().unwrap(), "--error-format", "json"]);
    assert!(!json_err.status.success());
    let stderr = String::from_utf8_lossy(&json_err.stderr);
    assert!(
        stderr.contains("\"code\":\"E0"),
        "expected structured JSON error code, got: {}",
        stderr
    );
    let _ = fs::remove_file(&bad_fixture);
}

#[test]
fn fmt_check_flag_detects_unformatted_and_accepts_formatted() {
    let unformatted = temp_file("iz", "forge main()->i32{give 0;}\n");
    let check_fail = run_izelc(&["fmt", "--check", unformatted.to_str().unwrap()]);
    assert!(!check_fail.status.success());

    let fmt_out = run_izelc(&["fmt", unformatted.to_str().unwrap()]);
    assert!(fmt_out.status.success());
    let formatted_text = String::from_utf8_lossy(&fmt_out.stdout);
    let formatted_file = temp_file("iz", &formatted_text);
    let check_ok = run_izelc(&["fmt", "--check", formatted_file.to_str().unwrap()]);
    assert!(
        check_ok.status.success(),
        "expected formatted output to pass fmt --check, stderr: {}",
        String::from_utf8_lossy(&check_ok.stderr)
    );

    let _ = fs::remove_file(&unformatted);
    let _ = fs::remove_file(&formatted_file);
}

#[test]
fn test_v0292_cli_test_flag_conflicts_zero_tests_ward_and_incremental_ir_cache() {
    let bin = env!("CARGO_BIN_EXE_izelc");
    let dir = std::env::temp_dir().join(format!("izel_drv_v0292_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("sample.iz");
    std::fs::write(&src_path, "forge main() {}\n").unwrap();

    let o1 = std::process::Command::new(bin)
        .args([src_path.to_str().unwrap(), "--test", "--emit", "mir"])
        .output()
        .unwrap();
    assert!(!o1.status.success());

    let o2 = std::process::Command::new(bin)
        .args([src_path.to_str().unwrap(), "--test-filter", "foo"])
        .output()
        .unwrap();
    assert!(!o2.status.success());

    let o3 = std::process::Command::new(bin)
        .args([src_path.to_str().unwrap(), "--test"])
        .output()
        .unwrap();
    assert!(o3.status.success());
    assert!(String::from_utf8_lossy(&o3.stdout).contains("0 passed; 0 failed"));

    let o4 = std::process::Command::new(bin)
        .current_dir(&dir)
        .args([
            src_path.to_str().unwrap(),
            "--incremental",
            "--emit",
            "llvm-ir",
        ])
        .output()
        .unwrap();
    assert!(o4.status.success());
    let o5 = std::process::Command::new(bin)
        .current_dir(&dir)
        .args([
            src_path.to_str().unwrap(),
            "--incremental",
            "--emit",
            "llvm-ir",
        ])
        .output()
        .unwrap();
    assert!(o5.status.success());

    let ward_path = dir.join("ward_tb.iz");
    std::fs::write(
        &ward_path,
        "ward sub {\n    #[test]\n    forge t_in_ward() {}\n    #[bench]\n    forge b_in_ward() {}\n}\n",
    )
    .unwrap();
    let o6 = std::process::Command::new(bin)
        .args([ward_path.to_str().unwrap(), "--test"])
        .output()
        .unwrap();
    assert!(o6.status.success());
    let o7 = std::process::Command::new(bin)
        .args([
            ward_path.to_str().unwrap(),
            "--bench",
            "--bench-iters",
            "2",
            "--bench-warmup",
            "1",
            "--bench-json",
        ])
        .output()
        .unwrap();
    assert!(o7.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_driver_cli_bench_flags_opt_level_and_dot_o_output() {
    let bin = env!("CARGO_BIN_EXE_izelc");
    let dir = std::env::temp_dir().join(format!("izel_driver_w15_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let src = dir.join("prog.iz");
    std::fs::write(&src, "forge main() -> i32 { give 0 }\n").unwrap();
    let src_str = src.to_str().unwrap();

    // L201: --bench + --run
    let o = std::process::Command::new(bin)
        .args([src_str, "--bench", "--run"])
        .output()
        .unwrap();
    assert!(!o.status.success());

    // L204: --bench + -o
    let o = std::process::Command::new(bin)
        .args([
            src_str,
            "--bench",
            "-o",
            dir.join("out_b").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!o.status.success());

    // L207: --bench + --emit
    let o = std::process::Command::new(bin)
        .args([src_str, "--bench", "--emit", "llvm-ir"])
        .output()
        .unwrap();
    assert!(!o.status.success());

    // L213: --bench-filter without --bench
    let o = std::process::Command::new(bin)
        .args([src_str, "--bench-filter", "foo"])
        .output()
        .unwrap();
    assert!(!o.status.success());

    // L279-281: unsupported -O level
    let o = std::process::Command::new(bin)
        .args([src_str, "-O", "9"])
        .output()
        .unwrap();
    assert!(!o.status.success());

    // L827: --bench with 0 matching benchmarks
    let o = std::process::Command::new(bin)
        .args([src_str, "--bench", "--bench-json"])
        .output()
        .unwrap();
    assert!(o.status.success());

    // L746: --emit bin with .o output filename
    let out_o1 = dir.join("bin_named.o");
    let o = std::process::Command::new(bin)
        .args([src_str, "--emit", "bin", "-o", out_o1.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success());

    // L774: default executable emit with .o output filename
    let out_o2 = dir.join("bin_default.o");
    let o = std::process::Command::new(bin)
        .args([src_str, "-o", out_o2.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(o.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0292_driver_bare_debug_path_and_bench_test_non_forge_items() {
    let bin = env!("CARGO_BIN_EXE_izelc");
    let dir = std::env::temp_dir().join(format!("izel_drv_wave19_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // L672: -g with a bare relative filename whose parent() is ""
    std::fs::write(dir.join("bare.iz"), "forge main() -> i32 { 0 }\n").unwrap();
    let o = std::process::Command::new(bin)
        .current_dir(&dir)
        .args(["-g", "bare.iz", "--emit", "ir"])
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );

    // L814 & L846: --bench --bench-json with a non-Forge item (shape) and an erroring @bench fn
    let bench_src = dir.join("bench_items.iz");
    std::fs::write(
        &bench_src,
        "shape Dummy { x: i32 }\n@bench\nforge bad_bench(x: i32) -> i32 { x }\n",
    )
    .unwrap();
    let o = std::process::Command::new(bin)
        .args([
            bench_src.to_str().unwrap(),
            "--bench",
            "--bench-json",
            "--bench-warmup",
            "0",
            "--bench-iters",
            "1",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("bad_bench"), "stdout: {}", stdout);

    // L929: --test with a non-Forge item (shape)
    let test_src = dir.join("test_items.iz");
    std::fs::write(
        &test_src,
        "shape Dummy { x: i32 }\n@test\nforge ok_t() -> i32 { 0 }\n",
    )
    .unwrap();
    let o = std::process::Command::new(bin)
        .args([test_src.to_str().unwrap(), "--test"])
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_quiet_run_flags_and_cross_target_bench_guard() {
    let dir = std::env::temp_dir().join(format!("izel_cli_cov_w4a_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let helper = dir.join("helper_mod.iz");
    std::fs::write(
        &helper,
        "forge answer() -> i32 { return 7; }
",
    )
    .unwrap();

    let main_iz = dir.join("main.iz");
    std::fs::write(
        &main_iz,
        "draw helper_mod;
forge main() -> i32 { return helper_mod::answer(); }
",
    )
    .unwrap();

    // --run with loaded module (quiet_logs == true during loaded module HIR lowering)
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&main_iz)
        .arg("--run")
        .output()
        .unwrap();
    assert!(out.status.success());

    // --no-std --run and --check-effects --run (quiet_logs == true)
    let simple = dir.join("simple.iz");
    std::fs::write(
        &simple,
        "forge main() -> i32 { return 0; }
",
    )
    .unwrap();
    let out_nostd = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&simple)
        .args(["--no-std", "--check-effects", "--run"])
        .output()
        .unwrap();
    assert!(out_nostd.status.success());

    // --target + --bench rejection
    let out_bench = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&simple)
        .args(["--target", "x86_64-unknown-linux-gnu", "--bench"])
        .output()
        .unwrap();
    assert!(!out_bench.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0530_emit_lint_json_is_pure_json_without_banners() {
    let dir = std::env::temp_dir().join(format!(
        "izel_v0530_lint_json_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("lint_sample.iz");
    std::fs::write(&src_path, "forge main() -> int { let x = 1; give 0 }\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src_path)
        .arg("--emit")
        .arg("lint")
        .arg("--error-format")
        .arg("json")
        .output()
        .expect("izelc should run");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("=== "),
        "unexpected banner in JSON lint output: {stdout}"
    );
    assert!(
        !stdout.contains("Compiling"),
        "unexpected log in JSON lint output: {stdout}"
    );
    assert!(
        stdout.trim_start().starts_with('{'),
        "expected JSON object: {stdout}"
    );
    assert!(
        stdout.contains("\"span\":"),
        "expected span field in JSON lint output: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0540_emit_lint_json_quiet_output_and_clean_file() {
    let dir = std::env::temp_dir().join(format!("izel_v0540_lint_clean_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("clean.iz");
    std::fs::write(&src, "forge main() -> int { give 0 }\n").unwrap();
    let out_file = dir.join("lint.json");

    let out_stdout = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--emit")
        .arg("lint")
        .arg("--error-format")
        .arg("json")
        .output()
        .expect("izelc should run");
    assert!(out_stdout.status.success());
    assert!(String::from_utf8_lossy(&out_stdout.stdout).is_empty());

    let out_to_file = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--emit")
        .arg("lint")
        .arg("--error-format")
        .arg("json")
        .arg("-o")
        .arg(&out_file)
        .output()
        .expect("izelc should run");
    assert!(out_to_file.status.success());
    assert!(String::from_utf8_lossy(&out_to_file.stdout).is_empty());
    assert!(std::fs::read_to_string(&out_file).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0900_incremental_mir_stdout_cache_hit_banner() {
    let dir = std::env::temp_dir().join(format!("izel_v0900_mir_cache_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("mir_cache.iz");
    let cache_dir = dir.join("cache");
    std::fs::write(&src, "forge main() -> int { give 42 }\n").unwrap();

    let first = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--emit")
        .arg("mir")
        .arg("--incremental")
        .arg("--cache-dir")
        .arg(&cache_dir)
        .output()
        .expect("first izelc --emit mir run");
    assert!(first.status.success());

    let second = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--emit")
        .arg("mir")
        .arg("--incremental")
        .arg("--cache-dir")
        .arg(&cache_dir)
        .output()
        .expect("second izelc --emit mir run");
    assert!(second.status.success());
    let stdout = String::from_utf8_lossy(&second.stdout);
    assert!(stdout.contains("--- MIR ---"));
    assert!(stdout.contains("Incremental cache hit"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v0960_driver_quiet_flag_suppresses_mir_and_llvm_banners() {
    let dir = std::env::temp_dir().join(format!("izel_quiet_v0960_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("q.iz");
    std::fs::write(&src, "forge main() -> i32 { give 0; }\n").unwrap();

    for flag in ["-q", "--quiet"] {
        let out_mir = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .arg(&src)
            .arg("--emit")
            .arg("mir")
            .arg(flag)
            .output()
            .expect("izelc --emit mir -q");
        assert!(out_mir.status.success());
        let s = String::from_utf8_lossy(&out_mir.stdout);
        assert!(
            !s.contains("--- MIR ---"),
            "quiet flag {flag} must suppress MIR banner: {s}"
        );

        let out_ir = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .arg(&src)
            .arg("--emit")
            .arg("llvm-ir")
            .arg(flag)
            .output()
            .expect("izelc --emit llvm-ir -q");
        assert!(out_ir.status.success());
        let s_ir = String::from_utf8_lossy(&out_ir.stdout);
        assert!(
            !s_ir.contains("--- LLVM IR ---"),
            "quiet flag {flag} must suppress LLVM IR banner: {s_ir}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v0960_driver_quiet_flag_empty_lint() {
    let dir = std::env::temp_dir().join(format!("izel_v0960_q_lint_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("clean.iz");
    std::fs::write(&src, "forge main() -> i32 {\n    give 0\n}\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(["--quiet", "--emit", "lint"])
        .arg(&src)
        .output()
        .expect("run izelc");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v01020_typeck_json_diagnostic_includes_label_file() {
    let dir = std::env::temp_dir().join(format!("izel_v01020_diag_json_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("mismatch.iz");
    std::fs::write(&src, "@requires(n > 0)\nforge pos(n: int) -> int { give n }\nforge main() -> int { give pos(0) }\n").unwrap();
    let out = run_izelc(&["--error-format", "json", src.to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("mismatch.iz"),
        "expected file path in JSON stderr, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v01040_multifile_contract_json_diagnostic_reports_caller_file() {
    let dir =
        std::env::temp_dir().join(format!("izel_v01040_multifile_diag_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.iz");
    let main = dir.join("main.iz");
    std::fs::write(
        &bad,
        "@requires(n > 0)
forge pos(n: int) -> int { give n }
",
    )
    .unwrap();
    std::fs::write(
        &main,
        "draw bad
forge main() -> int { give pos(0) }
",
    )
    .unwrap();
    let out = run_izelc(&["--error-format", "json", main.to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("\"code\":\"E-REQ-0\"") && stderr.contains("main.iz"),
        "expected E-REQ-0 diagnostic anchored to main.iz in JSON stderr, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v01050_drawn_module_parse_error_reports_module_file() {
    let dir = std::env::temp_dir().join(format!("izel_v01050_mod_parse_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.iz");
    let main = dir.join("main.iz");
    std::fs::write(&bad, "forge broken() -> int { give 1 };\n").unwrap();
    std::fs::write(&main, "draw bad\nforge main() -> int { give 0 }\n").unwrap();
    let out = run_izelc(&["--error-format", "json", main.to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("\"code\":\"E0101\"") && stderr.contains("bad.iz"),
        "expected E0101 diagnostic anchored to bad.iz in JSON stderr, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v01050_drawn_module_body_type_error_reports_module_file() {
    let dir = std::env::temp_dir().join(format!("izel_v01050_mod_type_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.iz");
    let main = dir.join("main.iz");
    std::fs::write(&bad, "forge wrong() -> int { give \"oops\" }\n").unwrap();
    std::fs::write(&main, "draw bad\nforge main() -> int { give 0 }\n").unwrap();
    let out = run_izelc(&["--error-format", "json", main.to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("\"code\":\"E0305\"") && stderr.contains("bad.iz"),
        "expected E0305 diagnostic anchored to bad.iz in JSON stderr, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v01080_cli_run_cannot_be_combined_with_test() {
    let dir = std::env::temp_dir().join(format!(
        "izel_v01080_run_test_conflict_{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let src = dir.join("main.iz");
    std::fs::write(&src, "forge main() -> i32 { give 0 }\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--run")
        .arg("--test")
        .output()
        .expect("run izelc");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--run cannot be combined with --test"),
        "unexpected stderr: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
