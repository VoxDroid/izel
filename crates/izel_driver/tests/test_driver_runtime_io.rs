use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_NONCE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("failed to resolve repository root")
}

fn temp_iz_file(content: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.push(format!(
        "izel-driver-runtime-io-{}-{}-{}.iz",
        std::process::id(),
        nonce,
        serial
    ));
    fs::write(&path, content).expect("failed to write runtime io fixture");
    path
}

fn temp_data_file_path(prefix: &str, ext: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.push(format!(
        "izel-driver-runtime-data-{}-{}-{}-{}.{}",
        prefix,
        std::process::id(),
        nonce,
        serial,
        ext
    ));
    path
}

fn temp_data_dir_path(prefix: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock should be after UNIX epoch")
        .as_nanos();
    let serial = TEMP_NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    path.push(format!(
        "izel-driver-runtime-dir-{}-{}-{}-{}",
        prefix,
        std::process::id(),
        nonce,
        serial
    ));
    path
}

fn run_izelc_from_repo(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("failed to execute izelc")
}

fn run_izelc_with_stdin_from_repo(args: &[&str], stdin_input: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(args)
        .current_dir(repo_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to execute izelc with piped stdin");

    {
        let mut stdin = child
            .stdin
            .take()
            .expect("expected child stdin pipe to be present");
        stdin
            .write_all(stdin_input.as_bytes())
            .expect("failed to write stdin payload");
    }

    child
        .wait_with_output()
        .expect("failed to collect izelc output")
}

fn extract_runtime_stdout(full_stdout: &str) -> String {
    let mut in_runtime = false;
    let mut between_markers = Vec::new();
    let mut after_footer = Vec::new();
    let mut seen_footer = false;

    for line in full_stdout.lines() {
        if line == "--- JIT Execution ---" {
            in_runtime = true;
            continue;
        }

        if !in_runtime && !seen_footer {
            continue;
        }

        if line.starts_with("JIT Exit Code:") {
            continue;
        }

        if line == "----------------------" {
            seen_footer = true;
            in_runtime = false;
            continue;
        }

        if in_runtime {
            between_markers.push(line.to_string());
        } else if seen_footer {
            after_footer.push(line.to_string());
        }
    }

    let lines = if between_markers.is_empty() {
        after_footer
    } else {
        between_markers
    };

    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

#[test]
fn runtime_io_streams_snapshot_stdout_and_stderr_separately() {
    let source = r#"draw std/io

forge main() -> int {
    println("stdout-line")
    eprintln("stderr-line")
    println_int(7)
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let runtime_stdout = extract_runtime_stdout(&stdout);
    let stdout_snapshot = "stdout-line\n7\n";
    let stderr_snapshot = "stderr-line\n";

    assert_eq!(runtime_stdout, stdout_snapshot);
    assert_eq!(stderr, stderr_snapshot);
}

#[test]
fn runtime_io_streams_preserve_escaped_string_snapshots() {
    let source = r#"draw std/io

forge main() -> int {
    println("stdout-\x41\tend")
    eprintln("stderr-\u{1F600}")
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let runtime_stdout = extract_runtime_stdout(&stdout);
    let stdout_snapshot = "stdout-A\tend\n";
    let stderr_snapshot = "stderr-😀\n";

    assert_eq!(runtime_stdout, stdout_snapshot);
    assert_eq!(stderr, stderr_snapshot);
}

#[test]
fn runtime_io_file_roundtrip_snapshot() {
    let data_path = temp_data_file_path("roundtrip", "txt");
    let escaped_path = data_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let path = "{path}"
    write_file(path, "alpha-line")
    let loaded = read_file(path)
    println(loaded)
    free_str(loaded)
    give 0
}}
"#,
        path = escaped_path
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let runtime_stdout = extract_runtime_stdout(&stdout);
    assert_eq!(runtime_stdout, "alpha-line\n");
    assert_eq!(stderr, "");

    let written = fs::read_to_string(&data_path).expect("runtime should create output file");
    assert_eq!(written, "alpha-line");

    let _ = fs::remove_file(&data_path);
}

#[test]
fn runtime_io_file_ops_append_exists_remove_and_list_snapshot() {
    let data_dir = temp_data_dir_path("ops");
    fs::create_dir(&data_dir).expect("failed to create runtime data directory");
    let data_path = data_dir.join("ledger.txt");

    let escaped_path = data_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_dir = data_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let path = "{path}"
    let dir = "{dir}"
    write_file(path, "line-a")
    append_file(path, "\nline-b")
    println_int(file_exists(path))
    let listed = list_dir(dir)
    print(listed)
    free_str(listed)
    println_int(remove_file(path))
    println_int(file_exists(path))
    give 0
}}
"#,
        path = escaped_path,
        dir = escaped_dir
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let runtime_stdout = extract_runtime_stdout(&stdout);
    assert_eq!(runtime_stdout, "1\nledger.txt\n0\n0\n");
    assert_eq!(stderr, "");
    assert!(
        !data_path.exists(),
        "remove_file should delete the target file"
    );

    let _ = fs::remove_file(&data_path);
    let _ = fs::remove_dir(&data_dir);
}

#[test]
fn runtime_io_missing_paths_surface_error_status() {
    let missing_file = temp_data_file_path("missing", "txt");
    let missing_dir = temp_data_dir_path("missing");
    let escaped_file = missing_file
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_dir = missing_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let path = "{path}"
    let dir = "{dir}"

    let loaded = read_file(path)
    free_str(loaded)
    println_int(io_last_status())

    let listed = list_dir(dir)
    free_str(listed)
    println_int(io_last_status())

    let removed = remove_file(path)
    println_int(removed)
    println_int(io_last_status())
    give 0
}}
"#,
        path = escaped_file,
        dir = escaped_dir
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let runtime_stdout = extract_runtime_stdout(&stdout);
    let values: Vec<i32> = runtime_stdout
        .lines()
        .map(|line| line.parse::<i32>().expect("runtime line should be an i32"))
        .collect();
    assert_eq!(
        values.len(),
        4,
        "expected four status lines, got: {runtime_stdout}"
    );
    assert_ne!(
        values[0], 0,
        "read_file missing-path status should be nonzero"
    );
    assert_ne!(
        values[1], 0,
        "list_dir missing-path status should be nonzero"
    );
    assert_eq!(
        values[2], -1,
        "remove_file missing-path status should return -1"
    );
    assert_ne!(
        values[3], 0,
        "remove_file missing-path io_last_status should be nonzero"
    );
    assert_eq!(stderr, "");
}

#[test]
fn runtime_io_bool_exists_and_status_helpers_work() {
    let data_dir = temp_data_dir_path("try");
    fs::create_dir(&data_dir).expect("failed to create runtime data directory");
    let data_path = data_dir.join("try.txt");

    let escaped_path = data_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_dir = data_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let path = "{path}"
    let dir = "{dir}"
    write_file(path, "alpha")
    append_file(path, "\nbeta")
    let listed = list_dir(dir)
    print(listed)
    free_str(listed)
    println_int(io_last_status())

    given file_exists_bool(path) {{
        println("exists")
    }}

    remove_file(path)
    give 0
}}
"#,
        path = escaped_path,
        dir = escaped_dir
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();

    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "try.txt\n0\nexists\n");
    assert_eq!(stderr, "");

    let _ = fs::remove_file(&data_path);
    let _ = fs::remove_dir(&data_dir);
}

#[test]
fn runtime_io_stdin_numeric_parsing_snapshots() {
    let int_source = r#"draw std/io

forge main() -> int {
    let value = read_stdin_int()
    println_int(value)
    give 0
}
"#;

    let int_input = temp_iz_file(int_source);
    let int_input_arg = int_input.to_string_lossy().to_string();
    let int_output = run_izelc_with_stdin_from_repo(&["--run", &int_input_arg], "37\n");
    let _ = fs::remove_file(&int_input);

    assert!(
        int_output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&int_output.stdout),
        String::from_utf8_lossy(&int_output.stderr)
    );

    let int_stdout = String::from_utf8_lossy(&int_output.stdout);
    let int_stderr = String::from_utf8_lossy(&int_output.stderr);
    assert_eq!(extract_runtime_stdout(&int_stdout), "37\n");
    assert_eq!(int_stderr, "");

    let float_source = r#"draw std/io

forge main() -> int {
    read_stdin_float()
    println_int(io_last_status())
    give 0
}
"#;

    let float_input = temp_iz_file(float_source);
    let float_input_arg = float_input.to_string_lossy().to_string();
    let float_output = run_izelc_with_stdin_from_repo(&["--run", &float_input_arg], "3.5\n");
    let _ = fs::remove_file(&float_input);

    assert!(
        float_output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&float_output.stdout),
        String::from_utf8_lossy(&float_output.stderr)
    );

    let float_stdout = String::from_utf8_lossy(&float_output.stdout);
    let float_stderr = String::from_utf8_lossy(&float_output.stderr);
    assert_eq!(extract_runtime_stdout(&float_stdout), "0\n");
    assert_eq!(float_stderr, "");

    let invalid_int_source = r#"draw std/io

forge main() -> int {
    let value = read_stdin_int()
    println_int(value)
    println_int(io_last_status())
    give 0
}
"#;

    let invalid_int_input = temp_iz_file(invalid_int_source);
    let invalid_int_arg = invalid_int_input.to_string_lossy().to_string();
    let invalid_int_output =
        run_izelc_with_stdin_from_repo(&["--run", &invalid_int_arg], "not-a-number\n");
    let _ = fs::remove_file(&invalid_int_input);

    assert!(
        invalid_int_output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&invalid_int_output.stdout),
        String::from_utf8_lossy(&invalid_int_output.stderr)
    );

    let invalid_int_stdout = String::from_utf8_lossy(&invalid_int_output.stdout);
    let invalid_int_stderr = String::from_utf8_lossy(&invalid_int_output.stderr);
    assert_eq!(extract_runtime_stdout(&invalid_int_stdout), "0\n-2\n");
    assert_eq!(invalid_int_stderr, "");

    let invalid_float_source = r#"draw std/io

forge main() -> int {
    read_stdin_float()
    println("float-read")
    println_int(io_last_status())
    give 0
}
"#;

    let invalid_float_input = temp_iz_file(invalid_float_source);
    let invalid_float_arg = invalid_float_input.to_string_lossy().to_string();
    let invalid_float_output =
        run_izelc_with_stdin_from_repo(&["--run", &invalid_float_arg], "oops\n");
    let _ = fs::remove_file(&invalid_float_input);

    assert!(
        invalid_float_output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&invalid_float_output.stdout),
        String::from_utf8_lossy(&invalid_float_output.stderr)
    );

    let invalid_float_stdout = String::from_utf8_lossy(&invalid_float_output.stdout);
    let invalid_float_stderr = String::from_utf8_lossy(&invalid_float_output.stderr);
    assert_eq!(
        extract_runtime_stdout(&invalid_float_stdout),
        "float-read\n-2\n"
    );
    assert_eq!(invalid_float_stderr, "");
}

#[test]
fn runtime_io_try_helpers_and_error_kind_snapshot() {
    let data_path = temp_data_file_path("try-kind", "txt");
    let missing_path = temp_data_file_path("try-kind-missing", "txt");

    let escaped_data = data_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_missing = missing_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let missing = "{missing}"
    let missing_loaded = try_read_file(missing)
    free_str(missing_loaded)
    println_int(io_last_error_kind())
    println(io_last_error_kind_name())

    let path = "{path}"
    try_write_file(path, "alpha")
    println_int(io_last_status())
    let loaded = try_read_file(path)
    println(loaded)
    free_str(loaded)
    remove_file(path)
    give 0
}}
"#,
        missing = escaped_missing,
        path = escaped_data,
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "1\nnot_found\n0\nalpha\n");
    assert_eq!(stderr, "");

    let _ = fs::remove_file(&data_path);
}

#[test]
fn runtime_io_structured_listing_and_bytes_hex_snapshot() {
    let data_dir = temp_data_dir_path("structured");
    fs::create_dir(&data_dir).expect("failed to create runtime data directory");
    let text_path = data_dir.join("note.txt");
    let bytes_path = data_dir.join("payload.bin");

    let escaped_dir = data_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_text = text_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let escaped_bytes = bytes_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let dir = "{dir}"
    let text_path = "{text_path}"
    let bytes_path = "{bytes_path}"

    write_file(text_path, "hello")
    write_file_bytes_hex(bytes_path, "0001feff")
    println_int(io_last_status())

    let structured = list_dir_structured(dir)
    print(structured)
    free_str(structured)

    let loaded_hex = read_file_bytes_hex(bytes_path)
    println(loaded_hex)
    free_str(loaded_hex)

    remove_file(text_path)
    remove_file(bytes_path)
    give 0
}}
"#,
        dir = escaped_dir,
        text_path = escaped_text,
        bytes_path = escaped_bytes,
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        extract_runtime_stdout(&stdout),
        "0\nnote.txt\tfile\npayload.bin\tfile\n0001feff\n"
    );
    assert_eq!(stderr, "");

    let _ = fs::remove_file(&text_path);
    let _ = fs::remove_file(&bytes_path);
    let _ = fs::remove_dir(&data_dir);
}

#[test]
fn runtime_io_large_append_and_special_path_stress() {
    let data_dir = temp_data_dir_path("stress path");
    fs::create_dir(&data_dir).expect("failed to create runtime data directory");
    let data_path = data_dir.join("payload spaced #1.txt");

    let escaped_path = data_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let path = "{path}"
    write_file(path, "")

    ~i = 0
    while i < 256 {{
        append_file(path, "0123456789abcdef")
        i = i + 1
    }}

    println_int(io_last_status())
    let loaded = read_file(path)
    free_str(loaded)
    println_int(io_last_status())
    give 0
}}
"#,
        path = escaped_path,
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "0\n0\n");
    assert_eq!(stderr, "");

    let written = fs::read(&data_path).expect("expected stress payload to exist");
    assert_eq!(written.len(), 256 * 16, "unexpected stress payload size");

    let _ = fs::remove_file(&data_path);
    let _ = fs::remove_dir(&data_dir);
}

#[test]
fn runtime_io_cross_platform_path_separator_snapshot() {
    let data_dir = temp_data_dir_path("path-style");
    fs::create_dir(&data_dir).expect("failed to create runtime data directory");
    let data_path = data_dir.join("cross-platform.txt");

    let native = data_path.to_string_lossy().to_string();
    let forward = native.replace('\\', "/");
    let backward = native.replace('/', "\\\\");

    let escaped_native = native.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_forward = forward.replace('\\', "\\\\").replace('"', "\\\"");
    let escaped_backward = backward.replace('\\', "\\\\").replace('"', "\\\"");

    let source = format!(
        r#"draw std/io

forge main() -> int {{
    let native = "{native}"
    let forward = "{forward}"
    let backward = "{backward}"

    write_file(native, "x")
    println_int(file_exists(native))
    println_int(file_exists(forward))
    println_int(file_exists(backward))
    remove_file(native)
    give 0
}}
"#,
        native = escaped_native,
        forward = escaped_forward,
        backward = escaped_backward,
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let values: Vec<i32> = extract_runtime_stdout(&stdout)
        .lines()
        .map(|line| line.parse::<i32>().expect("runtime line should be an i32"))
        .collect();

    assert_eq!(values.len(), 3, "expected three path existence lines");
    assert_eq!(values[0], 1, "native path should always resolve");

    if cfg!(windows) {
        assert_eq!(values[1], 1, "forward-slash path should resolve on windows");
        assert_eq!(values[2], 1, "backslash path should resolve on windows");
    } else {
        assert_eq!(values[1], 1, "forward-slash path should resolve on unix");
        assert_eq!(values[2], 0, "backslash path should not resolve on unix");
    }

    assert_eq!(stderr, "");

    let _ = fs::remove_file(&data_path);
    let _ = fs::remove_dir(&data_dir);
}

#[test]
fn runtime_io_empty_stdin_numeric_reports_parse_kind() {
    let source = r#"draw std/io

forge main() -> int {
    let int_value = read_stdin_int()
    println_int(int_value)
    println_int(io_last_error_kind())

    read_stdin_float()
    println_int(io_last_error_kind())
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_with_stdin_from_repo(&["--run", &input_arg], "\n\n");
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "0\n5\n5\n");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_control_flow_while_plain_assignment_executes_iterations() {
    let source = r#"draw std/io

forge main() -> int {
    ~i = 0
    while i < 3 {
        println_int(i)
        i = i + 1
    }
    println("done")
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "0\n1\n2\ndone\n");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_control_flow_while_tilde_reassignment_executes_iterations() {
    let source = r#"draw std/io

forge main() -> int {
    ~i = 0
    while i < 3 {
        println_int(i)
        ~i = i + 1
    }
    println("done")
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(extract_runtime_stdout(&stdout), "0\n1\n2\ndone\n");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_control_flow_each_placeholder_callee_reports_error_without_segfault() {
    let source = r#"draw std/io

forge main() -> int {
    each x in [1, 2, 3] {
        println("tick")
    }
    println("each-done")
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        !output.status.success(),
        "expected compilation to fail cleanly"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unresolved callee")
            || stderr.contains("unresolved external function")
            || stderr.contains("placeholder from earlier lowering"),
        "missing unresolved-callee diagnostic\nstderr:\n{}",
        stderr
    );
}

#[test]
fn runtime_std_env_path_hash_and_str_map_end_to_end() {
    let source = r#"draw std/io
draw std/env
draw std/path
draw std/hash
draw std/collections

forge main() -> int {
    let ok = env_set("IZEL_E2E_V0160", "alpha42")
    println_int(ok)
    println_int(env_has("IZEL_E2E_V0160"))
    let val = env_get("IZEL_E2E_V0160")
    println(val)
    env_free_str(val)
    let u = env_unset("IZEL_E2E_V0160")
    println_int(u)
    println_int(env_has("IZEL_E2E_V0160"))
    let cwd = env_cwd()
    given str_len(cwd) > 0 {
        println_int(1)
    } else {
        println_int(0)
    }
    env_free_str(cwd)

    given path_is_abs("/usr/local/bin/izelc") {
        println_int(1)
    } else {
        println_int(0)
    }
    println_int(path_basename_offset("dir/sub/hello.iz"))
    println_int(path_dirname_len("dir/sub/hello.iz"))
    println_int(path_ext_offset("dir/sub/hello.iz"))
    println_int(path_stem_len("dir/sub/hello.iz"))
    println_int(path_ext_offset("/home/user/.gitignore"))
    given path_is_hidden("/home/user/.gitignore") {
        println_int(1)
    } else {
        println_int(0)
    }
    println_int(path_depth("/a/b/c/"))

    let h1 = fnv1a_32_str("izel")
    let h2 = fnv1a_32_str("izel")
    let h3 = fnv1a_32_str("rust")
    given h1 == h2 && h1 != h3 {
        println_int(1)
    } else {
        println_int(0)
    }
    given hash_str_nonneg("izel") >= 0 {
        println_int(1)
    } else {
        println_int(0)
    }
    let hc = hash_combine(h1, djb2_str("v0.16.0"))
    given hc != 0 {
        println_int(1)
    } else {
        println_int(0)
    }

    let m = map_new(8)
    let _p1 = map_put_str(m, "alpha", 100)
    let _p2 = map_put_str(m, "beta", 200)
    println_int(map_get_str_or(m, "alpha", -1))
    println_int(map_get_str_or(m, "beta", -1))
    let _rm = map_remove_str(m, "alpha")
    println_int(map_get_str_or(m, "alpha", -1))
    map_free(m)
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        extract_runtime_stdout(&stdout),
        "0\n1\nalpha42\n0\n0\n1\n1\n8\n7\n13\n5\n-1\n1\n3\n1\n1\n1\n100\n200\n-1\n"
    );
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_time_rand_and_json_end_to_end() {
    let source = r#"
draw std/io
draw std/time
draw std/rand
draw std/json

forge test_i64_max(z: i64) -> i64 {
    let one = z + 1
    give ((one << 62) - one) + (one << 62)
}

forge test_i64_min(z: i64) -> i64 {
    give (z - test_i64_max(z)) - 1
}

forge main() -> int {
    // std/time
    let now = time_now_secs()
    given now > 1500000000 {
        println_int(1)
    } else {
        println_int(0)
    }
    let t0 = time_mono_us()
    given time_sleep_ok(0) {
        println_int(1)
    } else {
        println_int(0)
    }
    given time_elapsed_us(t0) >= 0 && time_elapsed_ms(0) >= 0 {
        println_int(1)
    } else {
        println_int(0)
    }
    given time_secs_to_ms(2) == 2000 && time_ms_to_us(3) == 3000 {
        println_int(1)
    } else {
        println_int(0)
    }

    // std/rand
    given rand_seed_ok(1337) {
        println_int(1)
    } else {
        println_int(0)
    }
    let r1 = rand_next()
    let r2 = rand_next()
    let _s = rand_seed(1337)
    let r1b = rand_next()
    given r1 == r1b && r1 != r2 {
        println_int(1)
    } else {
        println_int(0)
    }
    let in_rng = rand_range(10, 20)
    given in_rng >= 10 && in_rng < 20 {
        println_int(1)
    } else {
        println_int(0)
    }
    given lcg32_next(1) >= 0 && xorshift32_next(0) != 0 {
        println_int(1)
    } else {
        println_int(0)
    }

    // std/json
    let payload = "{\"name\":\"izel\",\"ver\":17,\"neg\":-42,\"ok\":true,\"off\":false,\"arr\":[1,2,3]}"
    given json_is_valid(payload) && !json_is_valid("{\"bad\":}") {
        println_int(1)
    } else {
        println_int(0)
    }
    given json_has_key(payload, "name") && !json_has_key(payload, "missing") {
        println_int(1)
    } else {
        println_int(0)
    }
    println_int(json_get_int_or(payload, "ver", -1))
    println_int(json_get_int_or(payload, "neg", 0))
    println_int(json_get_int_or(payload, "missing", 99))
    given json_get_bool_or(payload, "ok", false) && !json_get_bool_or(payload, "off", true) {
        println_int(1)
    } else {
        println_int(0)
    }
    println_int(json_get_str_len(payload, "name"))
    println_int(json_object_len(payload))
    println_int(json_array_len("[10, \"x\", true, null]"))
    println_int(json_array_len("[]"))
    println_int(json_array_len("[1,2,]"))
    given !time_sleep_ok(-1) && time_elapsed_us(t0 + 1000000000) == 0 {
        println_int(1)
    } else {
        println_int(0)
    }
    given json_get_int_or("{\"a\":1,\"bad\":}", "a", -7) == -7
        && json_get_int_or("{\"big\":999999999999999}", "big", -5) == -5
        && json_get_int_or("{\"max\":2147483647}", "max", 0) == 2147483647
        && json_get_int_or("{\"ovf\":2147483648}", "ovf", -8) == -8
        && json_get_int_or("{\"min\":-2147483648}", "min", 0) == -2147483648
        && json_get_int_or("{\"und\":-2147483649}", "und", -9) == -9
        && json_get_int_or("{\"exp\":1e3}", "exp", -4) == -4
        && json_get_int_or("{\"f\":12.5}", "f", -3) == -3
        && !json_get_bool_or("{\"t\":true1}", "t", false)
        && json_parse_number_end("", -1) == -1
    {
        println_int(1)
    } else {
        println_int(0)
    }
    let z64 = t0 - t0
    let imax = test_i64_max(z64)
    let imin = test_i64_min(z64)
    let neg_sample = rand_range(imin, z64)
    given time_elapsed_ms(z64 - 5) == z64
        && time_elapsed_us(z64 - 5) == z64
        && time_secs_to_ms(imax) == imax
        && time_secs_to_ms(imin) == imin
        && neg_sample >= imin
        && neg_sample < z64
    {
        println_int(1)
    } else {
        println_int(0)
    }
    let esc_doc = "{\"a\\\"b\":1,\"c\\\\d\":2,\"e\\nf\":3,\"\\u0041\":4,\"\\u00e9\":5}"
    given json_get_int_or(esc_doc, "a\"b", 0) == 1
        && json_get_int_or(esc_doc, "c\\d", 0) == 2
        && json_get_int_or(esc_doc, "e\nf", 0) == 3
        && json_get_int_or(esc_doc, "A", 0) == 4
        && json_get_int_or(esc_doc, "é", 0) == 5
    {
        println_int(1)
    } else {
        println_int(0)
    }
    give 0
}
"#;

    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        extract_runtime_stdout(&stdout),
        "1\n1\n1\n1\n1\n1\n1\n1\n1\n1\n17\n-42\n99\n1\n4\n6\n4\n0\n-1\n1\n1\n1\n1\n"
    );
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_bytes_and_csv_end_to_end() {
    let source = r#"
draw std/io
draw std/bytes
draw std/csv

forge main() -> int {
    // std/bytes checks
    given !bytes_is_ascii_digit(53) || bytes_is_ascii_digit(65) {
        println("FAIL_DIGIT")
        give 1
    }
    given !bytes_is_ascii_alpha(90) || !bytes_is_ascii_alnum(57) || !bytes_is_ascii_ws(10) {
        println("FAIL_ALPHA")
        give 1
    }
    given bytes_to_ascii_lower(65) != 97 || bytes_to_ascii_upper(122) != 90 {
        println("FAIL_CASE")
        give 1
    }
    given bytes_hex_nibble_val(70) != 15 || bytes_hex_nibble_val(97) != 10 || bytes_hex_nibble_val(71) != -1 {
        println("FAIL_NIBVAL")
        give 1
    }
    given bytes_hex_nibble_char(10) != 97 || bytes_hex_nibble_char(16) != -1 {
        println("FAIL_NIBCH")
        give 1
    }
    given !bytes_hex_is_valid("deadBEEF00") || bytes_hex_is_valid("abc") || bytes_hex_is_valid("zz") {
        println("FAIL_HEXVAL")
        give 1
    }
    given bytes_hex_decode_byte("deadBEEF", 0) != 222 || bytes_hex_decode_byte("deadBEEF", 3) != 239 || bytes_hex_decode_byte("deadBEEF", 4) != -1 || bytes_hex_decode_byte("deadBEEF", -1) != -1 || bytes_hex_decode_byte("deadBEEF", 2147483647) != -1 {
        println("FAIL_HEXDEC")
        give 1
    }
    given !bytes_eq_const_time("izel-v18", "izel-v18") || bytes_eq_const_time("izel-v18", "izel-v17") || bytes_eq_const_time("izel", "izel!") {
        println("FAIL_CTEQ")
        give 1
    }
    given bytes_find_byte("a,b,c", 44, 0) != 1 || bytes_find_byte("a,b,c", 44, 2) != 3 || bytes_count_byte("a,b,c", 44) != 2 {
        println("FAIL_FIND")
        give 1
    }
    given !bytes_starts_with("izel_std", "izel") || !bytes_ends_with("izel_std", "_std") || bytes_ends_with("iz", "izel") {
        println("FAIL_AFFX")
        give 1
    }
    let u16_be = bytes_pack_u16_be(18, 52)
    let u16_le = bytes_pack_u16_le(52, 18)
    given u16_be != 4660 || u16_le != 4660 || bytes_unpack_u16_hi(u16_be) != 18 || bytes_unpack_u16_lo(u16_be) != 52 {
        println("FAIL_U16")
        give 1
    }
    let u32_be = bytes_pack_u32_be(0, 1, 2, 3)
    let u32_le = bytes_pack_u32_le(3, 2, 1, 0)
    given u32_be != 66051 || u32_le != 66051 {
        println("FAIL_U32")
        give 1
    }

    // std/csv checks
    let table = "id,name,score\n1,\"Ada, \"\"Lovelace\"\"\",98\n2,Grace,-42\n3,Empty,\n"
    given !csv_is_valid(table) || !csv_is_valid("") {
        println("FAIL_CSV_VALID")
        give 1
    }
    given csv_is_valid("a,\"unterminated") || csv_is_valid("a,\"b\"x") || csv_is_valid("a,b\"c") {
        println("FAIL_CSV_INVALID")
        give 1
    }
    given csv_row_count(table) != 4 || csv_row_count("") != 0 {
        println("FAIL_CSV_ROWS")
        give 1
    }
    given csv_field_count(table, 0) != 3 || csv_field_count(table, 1) != 3 || csv_field_count(table, 3) != 3 || csv_field_count(table, 4) != -1 {
        println("FAIL_CSV_FIELDS")
        give 1
    }
    given !csv_field_is_quoted(table, 1, 1) || csv_field_is_quoted(table, 2, 1) {
        println("FAIL_CSV_QUOTED")
        give 1
    }
    given csv_field_offset(table, 1, 1) != 17 || csv_field_len(table, 1, 1) != 17 {
        println("FAIL_CSV_SPAN")
        give 1
    }
    given csv_field_len(table, 3, 2) != 0 {
        println("FAIL_CSV_TRAILING")
        give 1
    }
    given csv_field_get_int_or(table, 1, 2, -1) != 98 || csv_field_get_int_or(table, 2, 2, 0) != -42 {
        println("FAIL_CSV_INT")
        give 1
    }
    given csv_field_get_int_or(table, 1, 1, 777) != 777 || csv_field_get_int_or("99999999999999", 0, 0, -9) != -9 {
        println("FAIL_CSV_OVF")
        give 1
    }

    // CRLF support
    let crlf = "k,v\r\n\"x\r\ny\",+15\r\n"
    given !csv_is_valid(crlf) || csv_row_count(crlf) != 2 || csv_field_get_int_or(crlf, 1, 1, -1) != 15 {
        println("FAIL_CSV_CRLF")
        give 1
    }

    println("BYTES_CSV_OK")
    give 0
}
"#;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(extract_runtime_stdout(&stdout).trim(), "BYTES_CSV_OK");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_base64_and_url_end_to_end() {
    let source = r#"
draw std/io
draw std/base64
draw std/url

forge main() -> int {
    // std/base64 checks
    given b64_char_val(65) != 0 || b64_char_val(97) != 26 || b64_char_val(48) != 52 || b64_char_val(43) != 62 || b64_char_val(47) != 63 || b64_char_val(61) != -1 {
        println("FAIL_B64_CHAR")
        give 1
    }
    given b64_url_char_val(45) != 62 || b64_url_char_val(95) != 63 || b64_url_char_val(43) != -1 {
        println("FAIL_B64_URL_CHAR")
        give 1
    }
    given !b64_is_std_char(43) || b64_is_std_char(45) || !b64_is_url_char(95) || b64_is_url_char(47) {
        println("FAIL_B64_IS_CHAR")
        give 1
    }
    given b64_encode_char(0) != 65 || b64_encode_char(62) != 43 || b64_encode_char(63) != 47 || b64_encode_char(64) != -1 {
        println("FAIL_B64_ENC")
        give 1
    }
    given b64_url_encode_char(62) != 45 || b64_url_encode_char(63) != 95 || b64_url_encode_char(-1) != -1 {
        println("FAIL_B64_URL_ENC")
        give 1
    }
    given b64_encoded_len(0) != 0 || b64_encoded_len(1) != 4 || b64_encoded_len(3) != 4 || b64_encoded_len(4) != 8 || b64_encoded_len(-1) != -1 || b64_encoded_len(1610612734) != -1 {
        println("FAIL_B64_ELEN")
        give 1
    }
    // "Izel" -> "SXplbA==" (4 bytes), "Hi" -> "SGk=" (2 bytes), "cat" -> "Y2F0" (3 bytes)
    given !b64_is_valid("") || !b64_is_valid("SXplbA==") || !b64_is_valid("SGk=") || !b64_is_valid("Y2F0") {
        println("FAIL_B64_VALID")
        give 1
    }
    // Reject bad length, bad chars, mid-string '=', non-canonical trailing pad bits ("SGj=" has v2 & 3 != 0, "SXplbB==" has v1 & 15 != 0)
    given b64_is_valid("abc") || b64_is_valid("====") || b64_is_valid("SG=k") || b64_is_valid("SGj=") || b64_is_valid("SXplbB==") || b64_is_valid("A===") {
        println("FAIL_B64_INVALID")
        give 1
    }
    given b64_decoded_len("") != 0 || b64_decoded_len("SXplbA==") != 4 || b64_decoded_len("SGk=") != 2 || b64_decoded_len("Y2F0") != 3 || b64_decoded_len("SGj=") != -1 {
        println("FAIL_B64_DLEN")
        give 1
    }
    // Decode "Izel" = [73, 122, 101, 108]
    given b64_decode_byte_at("SXplbA==", 0) != 73 || b64_decode_byte_at("SXplbA==", 1) != 122 || b64_decode_byte_at("SXplbA==", 2) != 101 || b64_decode_byte_at("SXplbA==", 3) != 108 {
        println("FAIL_B64_DEC")
        give 1
    }
    given b64_decode_byte_at("SXplbA==", 4) != -1 || b64_decode_byte_at("SXplbA==", -1) != -1 {
        println("FAIL_B64_DECOOB")
        give 1
    }

    // std/url checks
    given !url_is_unreserved(65) || !url_is_unreserved(126) || url_is_unreserved(32) || !url_is_scheme_char(43) || url_is_scheme_char(95) {
        println("FAIL_URL_CHARS")
        give 1
    }
    given !url_pct_is_valid("hello%20world%21") || url_pct_is_valid("bad%2") || url_pct_is_valid("bad%2G") || url_pct_is_valid("%") {
        println("FAIL_URL_PCT_VAL")
        give 1
    }
    given url_pct_decoded_len("hello%20world%21") != 12 || url_pct_decoded_len("bad%ZZ") != -1 {
        println("FAIL_URL_PCT_LEN")
        give 1
    }
    // "a%20b%2F" -> [97, 32, 98, 47]
    given url_pct_decode_byte_at("a%20b%2F", 0) != 97 || url_pct_decode_byte_at("a%20b%2F", 1) != 32 || url_pct_decode_byte_at("a%20b%2F", 2) != 98 || url_pct_decode_byte_at("a%20b%2F", 3) != 47 || url_pct_decode_byte_at("a%20b%2F", 4) != -1 {
        println("FAIL_URL_PCT_DEC")
        give 1
    }
    let u = "https://user:pw@example.com:8443/v1/items?q=1#top"
    given url_scheme_len(u) != 5 || !url_has_authority(u) {
        println("FAIL_URL_SCHEME")
        give 1
    }
    given url_host_offset(u) != 16 || url_host_len(u) != 11 || url_port(u) != 8443 {
        println("FAIL_URL_AUTH")
        give 1
    }
    given url_path_offset(u) != 32 || url_query_offset(u) != 42 || url_fragment_offset(u) != 46 {
        println("FAIL_URL_PARTS")
        give 1
    }
    // IPv6 host + port + no query + fragment with '?'
    let v6 = "http://[::1]:8080/api#sec?notquery"
    given url_host_offset(v6) != 7 || url_host_len(v6) != 5 || url_port(v6) != 8080 || url_query_offset(v6) != -1 || url_fragment_offset(v6) != 22 {
        println("FAIL_URL_V6")
        give 1
    }
    // Invalid port / empty host / mailto without authority
    given url_port("http://example.com:70000/") != -1 || url_port("http://example.com:/") != -1 || url_host_len("http://:80/") != -1 {
        println("FAIL_URL_BADPORT")
        give 1
    }
    given url_scheme_len("mailto:dev@izel.dev") != 6 || url_has_authority("mailto:dev@izel.dev") || url_path_offset("mailto:dev@izel.dev") != 7 {
        println("FAIL_URL_MAILTO")
        give 1
    }

    // Extra RFC 4648 & RFC 3986 edge cases
    given b64_is_valid("AA=A") || b64_is_valid("AAA!") || b64_decode_byte_at("SGj=", 0) != -1 {
        println("FAIL_B64_EDGE")
        give 1
    }
    given url_pct_decode_byte_at("x%2f", 1) != 47 || url_pct_decode_byte_at("abc", -1) != -1 {
        println("FAIL_URL_PCT_EDGE")
        give 1
    }
    given url_host_len("http://[]/") != -1 || url_port("http://[]:80/") != -1 || url_host_len("http://[[::1]:80/") != -1 {
        println("FAIL_URL_V6_BAD")
        give 1
    }
    given url_host_len("http://[::1/p") != -1 || url_host_len("http://[::1]x/") != -1 || url_host_len("http://foo[bar]/") != -1 || url_host_len("http://example.com]/") != -1 {
        println("FAIL_URL_BRACKETS")
        give 1
    }
    given url_host_offset("http://:80/") != -1 || url_host_offset("http://user@:80/") != -1 || url_port("http://example.com:80a/") != -1 || url_path_offset("a/b") != 0 {
        println("FAIL_URL_EMPTYHOST")
        give 1
    }
    given url_host_len("http://[not:ipv6]/") != -1 || url_host_len("http://[1::2::3]/") != -1 || url_host_len("http://[12345::1]/") != -1 || url_host_len("http://[1:2:3]/") != -1 {
        println("FAIL_URL_V6_SYNTAX")
        give 1
    }
    given url_host_len("http://[2001:db8:0:0:0:0:0:1]:443/") != 22 || url_port("http://example.com:0/") != -1 || url_port("http://example.com:0080/") != -1 {
        give 26
    }
    given url_host_len("http://evil.com\\@good.com/") != -1 || url_host_len("http://[::ffff:127.0.0.1]:8080/ok") != 18 || url_host_len("http://[::ffff:999.0.0.1]/") != -1 || url_host_len("http://[::ffff:01.0.0.1]/") != -1 || url_host_len("http://bad<host>/") != -1 || url_host_len("http://bad%ZZ.com/") != -1 || url_host_len("http://ok%20host.com/") != 13 {
        println("FAIL_URL_V6_FULL_OR_PORT")
        give 1
    }

    println("STD_BASE64_URL_OK")
    give 0
}
"#;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(extract_runtime_stdout(&stdout).trim(), "STD_BASE64_URL_OK");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_semver_and_uuid_end_to_end() {
    let source = r#"
draw std/io
draw std/semver
draw std/uuid

forge main() -> int {
    // SemVer 2.0.0 validation (valid + invalid edge cases)
    let sv_ok = semver_is_valid("1.2.3")
        && semver_is_valid("0.0.0")
        && semver_is_valid("2.10.4-alpha.1+build.001")
        && semver_is_valid("1.0.0-01a")
        && semver_is_valid("1.0.0-0")
        && semver_is_valid("2147483647.0.0")
        && !semver_is_valid("")
        && !semver_is_valid("1.2")
        && !semver_is_valid("01.2.3")
        && !semver_is_valid("1.02.3")
        && !semver_is_valid("1.2.03")
        && !semver_is_valid("1.2.3-")
        && !semver_is_valid("1.2.3+")
        && !semver_is_valid("1.2.3-01")
        && !semver_is_valid("1.2.3-a..b")
        && !semver_is_valid("1.2.3+a..b")
        && !semver_is_valid("1.2.3-+build")
        && !semver_is_valid("2147483648.0.0")
        && !semver_is_valid("1.2.3.4");
    given !sv_ok { println("FAIL_SV_VALID"); give 1; }

    // SemVer extraction & offsets
    given semver_major("2.10.4-alpha.1+build.001") != 2 { println("FAIL_MAJ"); give 2; }
    given semver_minor("2.10.4-alpha.1+build.001") != 10 { println("FAIL_MIN"); give 3; }
    given semver_patch("2.10.4-alpha.1+build.001") != 4 { println("FAIL_PAT"); give 4; }
    given semver_major("bad") != -1 || semver_minor("bad") != -1 || semver_patch("bad") != -1 { println("FAIL_BAD"); give 5; }
    given !semver_has_prerelease("2.10.4-alpha.1+build.001") || semver_has_prerelease("2.10.4+build") { println("FAIL_PRE"); give 6; }
    given semver_prerelease_offset("2.10.4-alpha.1+build.001") != 7 { println("FAIL_PRE_OFF"); give 7; }
    given !semver_has_build("2.10.4-alpha.1+build.001") || semver_has_build("2.10.4-alpha.1") { println("FAIL_BLD"); give 8; }
    given semver_build_offset("2.10.4-alpha.1+build.001") != 15 { println("FAIL_BLD_OFF"); give 9; }

    // SemVer 2.0.0 precedence comparison (including build-metadata ignore & huge numeric prerelease)
    let cmp_ok = semver_compare("1.0.0-alpha", "1.0.0-alpha.1") == -1
        && semver_compare("1.0.0-alpha.1", "1.0.0-alpha.beta") == -1
        && semver_compare("1.0.0-alpha.beta", "1.0.0-beta") == -1
        && semver_compare("1.0.0-beta", "1.0.0-beta.2") == -1
        && semver_compare("1.0.0-beta.2", "1.0.0-beta.11") == -1
        && semver_compare("1.0.0-beta.11", "1.0.0-rc.1") == -1
        && semver_compare("1.0.0-rc.1", "1.0.0") == -1
        && semver_compare("1.0.0+20130313", "1.0.0+exp.sha") == 0
        && semver_compare("1.0.0-2", "1.0.0-99999999999999999999") == -1
        && semver_compare("1.0.0-1", "1.0.0-alpha") == -1
        && semver_compare("2.0.0", "1.9.9") == 1
        && semver_compare("bad", "1.0.0") == -2;
    given !cmp_ok { println("FAIL_CMP"); give 10; }

    // SemVer caret compatibility
    let compat_ok = semver_is_compatible("1.2.3", "1.9.0")
        && semver_is_compatible("1.2.3", "1.2.3")
        && !semver_is_compatible("1.2.3", "2.0.0")
        && !semver_is_compatible("1.2.3", "1.2.2")
        && semver_is_compatible("0.2.3", "0.2.9")
        && !semver_is_compatible("0.2.3", "0.3.0")
        && semver_is_compatible("0.0.3", "0.0.3")
        && !semver_is_compatible("0.0.3", "0.0.4")
        && !semver_is_compatible("bad", "1.0.0");
    given !compat_ok { println("FAIL_COMPAT"); give 11; }

    // UUID validation, nil/max, version, variant, byte decoding, eq, compare
    let u_v4 = "550e8400-e29b-41d4-a716-446655440000";
    let u_v4_upper = "550E8400-E29B-41D4-A716-446655440000";
    let u_v7 = "018f6b1c-9c3a-7b2e-8a10-123456789abc";
    let u_nil = "00000000-0000-0000-0000-000000000000";
    let u_max = "ffffffff-ffff-ffff-ffff-ffffffffffff";
    let u_max_up = "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF";

    let uuid_ok = uuid_is_valid(u_v4)
        && uuid_is_valid(u_v4_upper)
        && uuid_is_valid(u_nil)
        && uuid_is_valid(u_max)
        && !uuid_is_valid("")
        && !uuid_is_valid("550e8400e29b41d4a716446655440000")
        && !uuid_is_valid("550e8400-e29b-41d4-a716-44665544000g")
        && !uuid_is_valid("550e8400_e29b-41d4-a716-446655440000")
        && uuid_is_compact_valid("550e8400e29b41d4a716446655440000")
        && !uuid_is_compact_valid(u_v4)
        && !uuid_is_compact_valid("550e8400e29b41d4a71644665544000z");
    given !uuid_ok { println("FAIL_UUID_VALID"); give 12; }

    given !uuid_is_nil(u_nil) || uuid_is_nil(u_v4) || uuid_is_nil("bad") { println("FAIL_NIL"); give 13; }
    given !uuid_is_max(u_max) || !uuid_is_max(u_max_up) || uuid_is_max(u_v4) { println("FAIL_MAX"); give 14; }
    given uuid_version(u_v4) != 4 || uuid_version(u_v7) != 7 || uuid_version("bad") != -1 { println("FAIL_VER"); give 15; }
    given uuid_variant(u_nil) != 0 || uuid_variant(u_v4) != 1 || uuid_variant("00000000-0000-4000-c000-000000000000") != 2 || uuid_variant(u_max) != 3 || uuid_variant("bad") != -1 { println("FAIL_VAR"); give 16; }

    given uuid_byte_at(u_v4, 0) != 85 || uuid_byte_at(u_v4, 4) != 226 || uuid_byte_at(u_v4, 6) != 65 || uuid_byte_at(u_v4, 8) != 167 || uuid_byte_at(u_v4, 10) != 68 || uuid_byte_at(u_v4, 15) != 0 { println("FAIL_BYTE"); give 17; }
    given uuid_byte_at(u_v4, -1) != -1 || uuid_byte_at(u_v4, 16) != -1 || uuid_byte_at("bad", 0) != -1 { println("FAIL_BYTE_OOB"); give 18; }

    given !uuid_eq(u_v4, u_v4_upper) || uuid_eq(u_v4, u_v7) || uuid_eq("bad", "bad") { println("FAIL_EQ"); give 19; }
    given uuid_compare(u_v4, u_v4_upper) != 0 || uuid_compare(u_v7, u_v4) != -1 || uuid_compare(u_v4, u_v7) != 1 || uuid_compare("bad", u_v4) != -2 { println("FAIL_UCMP"); give 20; }

    println("STD_SEMVER_UUID_OK");
    give 0;
}
"#;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(extract_runtime_stdout(&stdout).trim(), "STD_SEMVER_UUID_OK");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_toml_and_glob_end_to_end() {
    let source = r##"
draw std/io;
draw std/toml;
draw std/glob;

forge main() -> int {
    let doc = "# Izel package\nname = \"izel\"\nport = 8_080\ndebug = true\n\n[package]\nversion = '0.21.0'\nretries = -3\nflags = [1, 2, 3,]\n\n[[bin]]\nname = \"izelc\"\nenabled = false\n";

    given !toml_is_valid(doc) { println("FAIL_TOML_VALID"); give 1; }
    given toml_is_valid("bad line without equals") { println("FAIL_TOML_BAD1"); give 2; }
    given toml_is_valid("[unclosed\na = 1") { println("FAIL_TOML_BAD2"); give 3; }
    given toml_is_valid("x = 01") { println("FAIL_TOML_BAD3"); give 4; }
    given toml_is_valid("x = \"unterminated") { println("FAIL_TOML_BAD4"); give 5; }
    given toml_is_valid("x = [1, 2") { println("FAIL_TOML_BAD5"); give 6; }

    given toml_section_count(doc) != 2 { println("FAIL_TOML_SECS"); give 7; }
    given toml_key_count(doc) != 8 { println("FAIL_TOML_KEYS"); give 8; }
    given !toml_has_section(doc, "package") || !toml_has_section(doc, "bin") || toml_has_section(doc, "missing") {
        println("FAIL_TOML_HAS_SEC"); give 9;
    }
    given !toml_has_key(doc, "name") || !toml_has_key(doc, "retries") || toml_has_key(doc, "nope") {
        println("FAIL_TOML_HAS_KEY"); give 10;
    }
    given toml_find_value_offset(doc, "name") <= 0 || toml_find_value_len(doc, "name") != 6 {
        println("FAIL_TOML_OFF_LEN"); give 11;
    }
    given toml_find_in_section(doc, "", "port") <= 0 || toml_find_in_section(doc, "package", "version") <= 0 || toml_find_in_section(doc, "bin", "enabled") <= 0 || toml_find_in_section(doc, "package", "port") != -1 {
        println("FAIL_TOML_IN_SEC"); give 12;
    }
    given toml_get_int_or(doc, "port", -1) != 8080 || toml_get_int_or(doc, "retries", 0) != -3 || toml_get_int_or(doc, "name", 99) != 99 || toml_get_int_or("big = 999999999999", "big", -7) != -7 {
        println("FAIL_TOML_INT"); give 13;
    }
    given !toml_get_bool_or(doc, "debug", false) || toml_get_bool_or(doc, "enabled", true) || !toml_get_bool_or(doc, "missing", true) {
        println("FAIL_TOML_BOOL"); give 14;
    }

    // Glob validation, wildcard matching, case-insensitive, path-aware `**`, metadata helpers
    given !glob_is_valid("src/**/*.iz") || !glob_is_valid("[a-z0-9_]?.txt") || !glob_is_valid("[!0-9]*") {
        println("FAIL_GLOB_VALID"); give 15;
    }
    given glob_is_valid("[abc") || glob_is_valid("[]") || glob_is_valid("[z-a]") || glob_is_valid("trail\\") {
        println("FAIL_GLOB_INVALID"); give 16;
    }
    given !glob_match("*.iz", "main.iz") || glob_match("*.iz", "main.rs") || !glob_match("a?c", "abc") || glob_match("a?c", "abbc") {
        println("FAIL_GLOB_MATCH1"); give 17;
    }
    given !glob_match("[a-z][0-9]*", "k7_test") || glob_match("[a-z][0-9]*", "K7_test") || !glob_match("[!0-9]foo", "afoo") || glob_match("[!0-9]foo", "5foo") {
        println("FAIL_GLOB_MATCH2"); give 18;
    }
    given !glob_match("a\\*b", "a*b") || glob_match("a\\*b", "axb") {
        println("FAIL_GLOB_ESC"); give 19;
    }
    given !glob_match_nocase("*.IZ", "Main.iz") || !glob_match_nocase("[a-z]*", "Zebra") || glob_match_nocase("foo*", "bar") {
        println("FAIL_GLOB_NOCASE"); give 20;
    }
    given !glob_match_path("src/*.iz", "src/main.iz") || glob_match_path("src/*.iz", "src/sub/main.iz") {
        println("FAIL_GLOB_PATH1"); give 21;
    }
    given !glob_match_path("src/**/*.iz", "src/main.iz") || !glob_match_path("src/**/*.iz", "src/a/b/main.iz") || glob_match_path("src/**/*.iz", "lib/a/main.iz") {
        println("FAIL_GLOB_PATH2"); give 22;
    }
    given !glob_match_path("**/test_*.iz", "test_a.iz") || !glob_match_path("**/test_*.iz", "x/y/test_b.iz") || !glob_match_path("docs/**", "docs/guide/intro.md") {
        println("FAIL_GLOB_PATH3"); give 23;
    }
    given !glob_has_meta("a*.iz") || glob_has_meta("plain.iz") || glob_has_meta("a\\*b") {
        println("FAIL_GLOB_META"); give 24;
    }
    given glob_literal_prefix_len("src/std/*.iz") != 8 || glob_literal_prefix_len("exact") != 5 || glob_star_count("src/**/*.iz") != 3 || !glob_is_exact("plain.iz") || glob_is_exact("a*") || glob_is_exact("[bad") {
        println("FAIL_GLOB_HELPERS"); give 25;
    }

    given toml_is_valid("a = 1\rb = 2") { println("FAIL_TOML_BARE_CR"); give 26; }
    given !toml_is_valid("a = 1\r\nb = 2\r\n") { println("FAIL_TOML_CRLF"); give 27; }
    given toml_is_valid("a = [1,\r2]") { println("FAIL_TOML_ARR_CR"); give 28; }
    given !toml_is_valid("a = [\r\n  1, # comment\r\n  2,\r\n]\r\n") { println("FAIL_TOML_ARR_CRLF"); give 29; }
    given !glob_match_nocase("[Z-a]", "z") || !glob_match_nocase("[Z-a]", "A") || !glob_match_nocase("[A-z]", "m") {
        println("FAIL_GLOB_NOCASE_RNG"); give 30;
    }
    given glob_match_path("a**/c", "ac") || !glob_match_path("a**/c", "ab/c") {
        println("FAIL_GLOB_DSTAR_SEG"); give 31;
    }
    given glob_star_count("[*]") != 0 || glob_star_count("[*]a*") != 1 {
        println("FAIL_GLOB_STAR_CLS"); give 32;
    }

    println("STD_TOML_GLOB_OK");
    give 0;
}
"##;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(extract_runtime_stdout(&stdout).trim(), "STD_TOML_GLOB_OK");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_datetime_and_ip_end_to_end() {
    let source = r##"
draw std/io
draw std/datetime
draw std/ip

forge main() -> int {
    // std/datetime: leap years, calendar math, weekday, ISO-8601/RFC 3339, Unix seconds
    given !datetime_is_leap_year(2000) || datetime_is_leap_year(1900) || !datetime_is_leap_year(2024) || datetime_is_leap_year(2026) {
        println("FAIL_DT_LEAP"); give 1;
    }
    given datetime_days_in_month(2024, 2) != 29 || datetime_days_in_month(2026, 2) != 28 || datetime_days_in_month(2026, 4) != 30 || datetime_days_in_month(2026, 13) != 0 {
        println("FAIL_DT_DIM"); give 2;
    }
    given !datetime_is_valid_date(2024, 2, 29) || datetime_is_valid_date(2026, 2, 29) || datetime_is_valid_date(2026, 0, 1) {
        println("FAIL_DT_VALID_DATE"); give 3;
    }
    given datetime_day_of_year(2024, 3, 1) != 61 || datetime_day_of_year(2026, 3, 1) != 60 || datetime_day_of_year(2026, 12, 31) != 365 || datetime_day_of_year(2024, 12, 31) != 366 {
        println("FAIL_DT_DOY"); give 4;
    }
    given datetime_days_since_epoch(1970, 1, 1) != 0 || datetime_days_since_epoch(1970, 1, 2) != 1 || datetime_days_since_epoch(1969, 12, 31) != -1 || datetime_days_since_epoch(2000, 1, 1) != 10957 {
        println("FAIL_DT_EPOCH"); give 5;
    }
    given datetime_weekday(1970, 1, 1) != 4 || datetime_weekday(2026, 12, 18) != 5 || datetime_weekday(2000, 1, 1) != 6 {
        println("FAIL_DT_WDAY"); give 6;
    }
    given !datetime_is_valid("2026-12-18") || !datetime_is_valid("2026-12-18T10:30:45Z") || !datetime_is_valid("2026-12-18T18:30:45.123456+08:00") || !datetime_is_valid("2024-02-29 23:59:59-05:30") {
        println("FAIL_DT_ISO_OK"); give 7;
    }
    given datetime_is_valid("2026-02-29") || datetime_is_valid("2026-12-18T24:00:00Z") || datetime_is_valid("2026-12-18T10:30:45") || datetime_is_valid("2026-12-18T10:30:45.Z") || datetime_is_valid("2026-12-18T10:30:45+25:00") {
        println("FAIL_DT_ISO_BAD"); give 8;
    }
    given datetime_year("2026-12-18T10:30:45Z") != 2026 || datetime_month("2026-12-18T10:30:45Z") != 12 || datetime_day("2026-12-18T10:30:45Z") != 18 || datetime_year("bad") != -1 {
        println("FAIL_DT_PARTS"); give 9;
    }
    given datetime_tz_offset_mins("2026-12-18T10:30:45Z") != 0 || datetime_tz_offset_mins("2026-12-18T18:30:45+08:00") != 480 || datetime_tz_offset_mins("2026-12-18T05:00:45-05:30") != -330 {
        println("FAIL_DT_TZ"); give 10;
    }
    let u0: i64 = 0;
    let u_eq1 = datetime_to_unix_secs("2026-12-18T10:30:45Z");
    let u_eq2 = datetime_to_unix_secs("2026-12-18T18:30:45+08:00");
    given datetime_to_unix_secs("1970-01-01") != u0 || datetime_to_unix_secs("1970-01-01T00:00:00Z") != u0 || u_eq1 != u_eq2 {
        println("FAIL_DT_UNIX"); give 11;
    }

    // std/ip: IPv4, IPv6, CIDR validation, packing, classification, containment
    given !ip_is_valid_v4("0.0.0.0") || !ip_is_valid_v4("192.168.1.42") || !ip_is_valid_v4("255.255.255.255") {
        println("FAIL_IP_V4_OK"); give 12;
    }
    given ip_is_valid_v4("256.0.0.1") || ip_is_valid_v4("01.2.3.4") || ip_is_valid_v4("1.2.3") || ip_is_valid_v4("1.2.3.4.5") || ip_is_valid_v4("1.2.3.-1") {
        println("FAIL_IP_V4_BAD"); give 13;
    }
    let packed_loop: i64 = 2130706433;
    given ip_v4_to_u32("127.0.0.1") != packed_loop || ip_v4_octet("192.168.1.42", 2) != 1 || ip_v4_octet("192.168.1.42", 4) != -1 {
        println("FAIL_IP_V4_PACK"); give 14;
    }
    given !ip_v4_is_loopback("127.0.0.1") || ip_v4_is_loopback("128.0.0.1") || !ip_v4_is_private("10.0.0.1") || !ip_v4_is_private("172.16.5.1") || !ip_v4_is_private("192.168.0.1") || ip_v4_is_private("172.32.0.1") || ip_v4_is_private("8.8.8.8") {
        println("FAIL_IP_V4_CLASS"); give 15;
    }
    given !ip_is_valid_cidr_v4("10.0.0.0/8") || !ip_is_valid_cidr_v4("0.0.0.0/0") || !ip_is_valid_cidr_v4("192.168.1.1/32") || ip_is_valid_cidr_v4("10.0.0.0/33") || ip_is_valid_cidr_v4("10.0.0.0/08") {
        println("FAIL_IP_CIDR4"); give 16;
    }
    given !ip_v4_in_cidr("192.168.1.42", "192.168.1.0/24") || ip_v4_in_cidr("192.168.2.42", "192.168.1.0/24") || !ip_v4_in_cidr("8.8.8.8", "0.0.0.0/0") || !ip_v4_in_cidr("10.0.0.5", "10.0.0.5/32") || ip_v4_in_cidr("10.0.0.6", "10.0.0.5/32") {
        println("FAIL_IP_IN_CIDR4"); give 17;
    }
    given !ip_is_valid_v6("::1") || !ip_is_valid_v6("::") || !ip_is_valid_v6("2001:db8::1") || !ip_is_valid_v6("fe80::1ff:fe23:4567:890a") || !ip_is_valid_v6("2001:0db8:0000:0000:0000:ff00:0042:8329") || !ip_is_valid_v6("::ffff:192.0.2.128") {
        println("FAIL_IP_V6_OK"); give 18;
    }
    given ip_is_valid_v6(":::") || ip_is_valid_v6("2001::db8::1") || ip_is_valid_v6("1:2:3:4:5:6:7:8:9") || ip_is_valid_v6("1:2:3:4:5:6:7:8::") || ip_is_valid_v6("2001:db8:gggg::1") || ip_is_valid_v6(":1") {
        println("FAIL_IP_V6_BAD"); give 19;
    }
    given !ip_is_valid_cidr_v6("2001:db8::/32") || !ip_is_valid_cidr_v6("::/0") || !ip_is_valid_cidr_v6("::1/128") || ip_is_valid_cidr_v6("::1/129") || ip_is_valid_cidr_v6("::1/08") {
        println("FAIL_IP_CIDR6"); give 20;
    }
    given !ip_v6_is_loopback("::1") || !ip_v6_is_loopback("0:0:0:0:0:0:0:1") || !ip_v6_is_loopback("0000::0001") || !ip_v6_is_loopback("::0.0.0.1") || ip_v6_is_loopback("::") || ip_v6_is_loopback("2001:db8::1") {
        println("FAIL_IP_V6_LOOP"); give 21;
    }

    println("STD_DATETIME_IP_OK");
    give 0;
}
"##;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(extract_runtime_stdout(&stdout).trim(), "STD_DATETIME_IP_OK");
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_regex_and_crypto_end_to_end() {
    let source = r##"
draw std/io;
draw std/regex;
draw std/crypto;

forge main() -> int {
    // 1. std/regex validation
    given !regex_is_valid("^[a-z]+-[0-9]+$") || !regex_is_valid("^[a-z]+-\\d+$") {
        println("FAIL_RE_VALID"); give 1;
    }
    given regex_is_valid("(abc") || regex_is_valid("[a-z") || regex_is_valid("*abc") || regex_is_valid("a**b") || regex_is_valid("trail\\") || regex_is_valid("[]") || regex_is_valid("[z-a]") || regex_is_valid("[a-\\d]") || regex_is_valid("[\\d-z]") {
        println("FAIL_RE_INVALID"); give 2;
    }

    // 2. std/regex matching, anchors, classes, escapes, alternation, groups, quantifiers, backtracking
    given !regex_match_full("^v\\d+\\.\\d+\\.\\d+$", "v0.23.0") || regex_match_full("^v\\d+\\.\\d+\\.\\d+$", "v0.23.x") {
        println("FAIL_RE_FULL"); give 3;
    }
    given !regex_match_full("(a+)a", "aa") || !regex_match_full("(a*)a", "a") || !regex_match_full("(a|ab)", "ab") || !regex_match_full("(a|ab)?c", "abc") || !regex_match_full("(a|ab)+c", "abc") || !regex_match_full("(|a)*b", "ab") {
        println("FAIL_RE_BACKTRACK"); give 22;
    }
    given !regex_is_match("(cat|dog)s?", "two dogs here") || regex_is_match("(cat|dog)s?", "two birds here") {
        println("FAIL_RE_ALT"); give 4;
    }
    given regex_find_start("\\d+", "port=8080, next=9090") != 5 || regex_find_end("\\d+", "port=8080, next=9090") != 9 {
        println("FAIL_RE_FIND"); give 5;
    }
    given regex_find_from("\\d+", "port=8080, next=9090", 9) != 16 {
        println("FAIL_RE_FIND_FROM"); give 6;
    }
    given regex_match_at("[A-Za-z_]+", "123_izel_99", 3) != 9 {
        println("FAIL_RE_MATCH_AT"); give 7;
    }
    given regex_count("\\d+", "a1 b22 c333 d") != 3 || regex_count("(ab)+", "ababxab") != 2 {
        println("FAIL_RE_COUNT"); give 8;
    }
    given !regex_match_full("[^0-9]+", "izel") || regex_match_full("[^0-9]+", "iz3l") {
        println("FAIL_RE_NEG_CLS"); give 9;
    }

    // 3. std/crypto: CRC-32, Adler-32, FNV-1a-64, Luhn, hex/ct_eq
    let zero64: i64 = 0;
    let exp_crc: i64 = 3421780262;
    let crc_init: i64 = 4294967295;
    let crc_step = crc32_update(crc_init, 97) ^ crc_init;
    given crc32_str("123456789") != exp_crc || crc_step != crc32_str("a") {
        println("FAIL_CRC32"); give 10;
    }
    let exp_adler: i64 = 300286872;
    given adler32_str("Wikipedia") != exp_adler {
        println("FAIL_ADLER32"); give 11;
    }
    let fnv_mag: i64 = 3750763034362895579;
    let exp_fnv: i64 = zero64 - fnv_mag;
    given fnv1a_64_str("") != exp_fnv || fnv1a_64_str("a") == fnv1a_64_str("b") {
        println("FAIL_FNV64"); give 12;
    }
    given !crypto_ct_eq("izel-v0.23.0", "izel-v0.23.0") || crypto_ct_eq("izel-v0.23.0", "izel-v0.23.1") || crypto_ct_eq("abc", "abcd") {
        println("FAIL_CT_EQ"); give 13;
    }
    given crypto_hex_nibble(48) != 0 || crypto_hex_nibble(97) != 10 || crypto_hex_nibble(70) != 15 || crypto_hex_nibble(122) != -1 {
        println("FAIL_HEX_NIB"); give 14;
    }
    given !crypto_is_hex_digest("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", 32) || crypto_is_hex_digest("zzzz", 2) {
        println("FAIL_IS_HEX"); give 15;
    }
    given !crypto_luhn_is_valid("79927398713") || crypto_luhn_is_valid("79927398714") || crypto_luhn_is_valid("1") || crypto_luhn_is_valid("12a4") {
        println("FAIL_LUHN"); give 16;
    }

    // 4. std/crypto: FIPS 180-4 SHA-256 (empty, "abc", and 56-byte 2-block NIST vector)
    let neg1: i64 = zero64 - 1;
    let exp_sha0: i64 = 3820012610;
    given sha256_word("", 0) != exp_sha0 || sha256_word("", 8) != neg1 {
        println("FAIL_SHA256_WORD"); give 17;
    }
    given !sha256_matches_hex("", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855") {
        println("FAIL_SHA256_EMPTY"); give 18;
    }
    given !sha256_matches_hex("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad") {
        println("FAIL_SHA256_ABC"); give 19;
    }
    given !sha256_matches_hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq", "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1") {
        println("FAIL_SHA256_2BLK"); give 20;
    }
    given sha256_matches_hex("abc", "0000000000000000000000000000000000000000000000000000000000000000") {
        println("FAIL_SHA256_NEG"); give 21;
    }

    println("STD_REGEX_CRYPTO_OK");
    give 0;
}
"##;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);

    assert!(
        output.status.success(),
        "compile+run failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        extract_runtime_stdout(&stdout).trim(),
        "STD_REGEX_CRYPTO_OK"
    );
    assert_eq!(stderr, "");
}

#[test]
fn runtime_std_args_and_process_end_to_end() {
    let source = r##"
draw std/io;
draw std/args;
draw std/process;

forge main() -> int {
    // 1. std/args runtime inspection
    let argc = args_count();
    given argc < 1 {
        println("FAIL_ARGS_COUNT"); give 1;
    }
    let prog = args_program();
    given str_len(prog) == 0 {
        args_free_str(prog);
        println("FAIL_ARGS_PROG"); give 2;
    }
    args_free_str(prog);
    let oob = args_get(9999);
    given str_len(oob) != 0 {
        args_free_str(oob);
        println("FAIL_ARGS_OOB"); give 3;
    }
    args_free_str(oob);
    given !args_is_flag("--run") || !args_is_flag("-v") || args_is_flag("-") || args_is_flag("--") || args_is_flag("file.iz") {
        println("FAIL_ARGS_IS_FLAG"); give 4;
    }
    given !args_has_flag("--run") || args_find_flag("--run") < 1 || args_has_flag("--definitely-absent-flag-xyz") {
        println("FAIL_ARGS_HAS_FLAG"); give 5;
    }
    given args_positional_count() < 1 {
        println("FAIL_ARGS_POS"); give 6;
    }

    // 2. std/process runtime inspection & subprocess execution
    let pid = proc_pid();
    given pid <= 0 {
        println("FAIL_PROC_PID"); give 7;
    }
    let ok_rc = proc_run("true");
    given !proc_is_ok(ok_rc) || proc_is_error(ok_rc) || proc_exit_code(ok_rc) != 0 {
        println("FAIL_PROC_TRUE"); give 8;
    }
    let err_rc = proc_run("exit 7");
    given proc_is_ok(err_rc) || !proc_is_error(err_rc) || proc_exit_code(err_rc) != 7 {
        println("FAIL_PROC_EXIT7"); give 9;
    }
    given !proc_run_ok("true") || proc_run_ok("false") {
        println("FAIL_PROC_RUN_OK"); give 10;
    }
    given proc_run("") != -1 || proc_exit_code(-1) != -1 {
        println("FAIL_PROC_EMPTY"); give 11;
    }
    given !proc_is_signaled(137) || proc_signal_num(137) != 9 || proc_is_signaled(0) || proc_signal_num(0) != 0 {
        println("FAIL_PROC_SIG"); give 12;
    }

    println("STD_ARGS_PROCESS_OK");
    give 0;
}
"##;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "expected exit 0, stderr: {}, stdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("STD_ARGS_PROCESS_OK"),
        "missing STD_ARGS_PROCESS_OK in stdout: {stdout}"
    );
}

#[test]
fn std_fs_net_sync_thread_e2e_runtime_works() {
    let base_dir = std::env::temp_dir().join(format!("izel_v025_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base_dir);
    let base_str = base_dir.to_string_lossy().replace('\\', "/");

    let source = format!(
        r##"
draw std/io
draw std/str
draw std/fs
draw std/net
draw std/sync
draw std/thread

forge main() -> int {{
    // 1. std/fs expansion
    let tmp = fs_temp_dir();
    given str_len(tmp) == 0 {{
        fs_free_str(tmp);
        println("FAIL_FS_TMP"); give 1;
    }}
    fs_free_str(tmp);

    let root_dir = "{base_str}";
    let sub_dir = "{base_str}/nested/deep";
    let f_a = "{base_str}/nested/deep/a.txt";
    let f_b = "{base_str}/nested/deep/b.txt";
    let f_c = "{base_str}/nested/deep/c.txt";

    given !fs_is_ok(fs_mkdir_all(sub_dir)) {{ println("FAIL_FS_MKDIR"); give 2; }}
    given !fs_is_dir(sub_dir) || fs_is_file(sub_dir) {{ println("FAIL_FS_IS_DIR"); give 3; }}
    given !fs_is_ok(write_checked(f_a, "izel-v025-sys")) {{ println("FAIL_FS_WRITE"); give 4; }}
    given !fs_is_file(f_a) || fs_is_dir(f_a) {{ println("FAIL_FS_IS_FILE"); give 5; }}
    given fs_file_size(f_a) != 13 || fs_mtime_secs(f_a) <= 0 {{ println("FAIL_FS_META"); give 6; }}
    given fs_copy(f_a, f_b) != 13 {{ println("FAIL_FS_COPY"); give 7; }}
    given !fs_is_ok(fs_rename(f_b, f_c)) {{ println("FAIL_FS_RENAME"); give 8; }}
    given fs_is_file(f_b) || !fs_is_file(f_c) {{ println("FAIL_FS_RENAME_CHK"); give 9; }}
    given fs_is_ok(fs_remove_dir_all("/")) {{ println("FAIL_FS_ROOT_GUARD"); give 10; }}
    given !fs_is_ok(fs_remove_dir_all(root_dir)) {{ println("FAIL_FS_RMDIR"); give 11; }}
    given fs_is_dir(root_dir) {{ println("FAIL_FS_RMDIR_CHK"); give 12; }}

    // 2. std/net TCP & UDP loopback
    let listener = net_tcp_listen("127.0.0.1:0");
    let port = net_tcp_local_port(listener);
    given !net_is_ok(listener) || !net_is_valid_port(port) {{ println("FAIL_TCP_LISTEN"); give 13; }}
    let client = net_tcp_connect_port("127.0.0.1", port, 1000);
    let server = net_tcp_accept(listener, 1000);
    given !net_is_ok(client) || !net_is_ok(server) {{ println("FAIL_TCP_CONN"); give 14; }}
    given net_tcp_write(client, "hello-tcp") != 9 {{ println("FAIL_TCP_WRITE"); give 15; }}
    let tcp_in = net_tcp_read(server, 64, 1000);
    given str_len(tcp_in) != 9 || !eq(tcp_in, "hello-tcp") {{
        net_free_str(tcp_in);
        println("FAIL_TCP_READ"); give 16;
    }}
    net_free_str(tcp_in);
    given net_tcp_close(client) != 0 || net_tcp_close(server) != 0 || net_tcp_close(listener) != 0 {{
        println("FAIL_TCP_CLOSE"); give 17;
    }}

    let u1 = net_udp_bind("127.0.0.1:0");
    let u2 = net_udp_bind("127.0.0.1:0");
    let up2 = net_udp_local_port(u2);
    given !net_is_ok(u1) || !net_is_ok(u2) || !net_is_valid_port(up2) {{ println("FAIL_UDP_BIND"); give 18; }}
    given net_udp_send_to_port(u1, "127.0.0.1", up2, "hello-udp") != 9 {{ println("FAIL_UDP_SEND"); give 19; }}
    let udp_in = net_udp_recv(u2, 64, 1000);
    given str_len(udp_in) != 9 || !eq(udp_in, "hello-udp") {{
        net_free_str(udp_in);
        println("FAIL_UDP_RECV"); give 20;
    }}
    net_free_str(udp_in);
    given net_udp_close(u1) != 0 || net_udp_close(u2) != 0 {{ println("FAIL_UDP_CLOSE"); give 21; }}

    // 3. std/sync & std/thread
    let atom = sync_atomic_new(10);
    given !sync_atomic_cas(atom, 10, 100) || sync_atomic_fetch_add(atom, 25) != 100 {{
        println("FAIL_ATOMIC"); give 22;
    }}
    let w1 = thread_spawn_add(atom, 3, 50);
    let w2 = thread_spawn_add(atom, 4, 50);
    given w1 < 1 || w2 < 1 {{ println("FAIL_THREAD_HANDLE"); give 23; }}
    let r1 = thread_join(w1);
    let r2 = thread_join(w2);
    given r1 <= 0 || r2 <= 0 || sync_atomic_load(atom) != 475 {{ println("FAIL_THREAD_ADD"); give 23; }}
    given sync_atomic_free(atom) != 0 {{ println("FAIL_ATOMIC_FREE"); give 24; }}

    let mtx = sync_mutex_new(5);
    given sync_mutex_add(mtx, 37) != 42 || sync_mutex_get(mtx) != 42 || sync_mutex_set(mtx, 9) != 0 || sync_mutex_get(mtx) != 9 || sync_mutex_free(mtx) != 0 {{
        println("FAIL_MUTEX"); give 25;
    }}

    let ch = sync_chan_new();
    given sync_chan_send(ch, 777) != 0 || sync_chan_recv(ch, 500) != 777 || sync_chan_free(ch) != 0 {{
        println("FAIL_CHAN"); give 26;
    }}

    given thread_available_parallelism() < 1 || thread_current_id() < 1 || thread_sleep_ms(1) != 0 {{
        println("FAIL_THREAD_META"); give 27;
    }}
    thread_yield();

    println("STD_SYS_NET_SYNC_THREAD_OK");
    give 0;
}}
"##
    );

    let input = temp_iz_file(&source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);
    let _ = fs::remove_dir_all(&base_dir);
    assert!(
        output.status.success(),
        "expected exit 0, stderr: {}, stdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("STD_SYS_NET_SYNC_THREAD_OK"),
        "missing STD_SYS_NET_SYNC_THREAD_OK in stdout: {stdout}"
    );
}

#[test]
fn std_http_loopback_client_server_roundtrip() {
    let source = r##"
draw std/io
draw std/net
draw std/http

forge main() -> int {
    let sample = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nhello-izel";
    let code = http_status_code(sample);
    let off = http_body_offset(sample);
    given code != 200 || http_is_success(code) == false || http_is_redirect(code) {
        give 1;
    }
    given http_is_redirect(302) == false || http_is_client_error(404) == false || http_is_server_error(503) == false {
        give 2;
    }
    given off <= 0 || http_status_code("invalid") != -1 || http_status_code("HTTP/1.1 2000 OK\r\n\r\n") != -1 || http_status_code("HTTP/1.1 099 Bad\r\n\r\n") != -1 || http_status_code("HTTP/1.1 600 Bad\r\n\r\n") != -1 || http_body_offset("no-crlf") != -1 || !http_has_invalid_path("") || !http_has_invalid_path("/a b") {
        give 3;
    }

    let srv = net_tcp_listen("127.0.0.1:0");
    given srv < 1 { give 10; }
    let port = net_tcp_local_port(srv);
    given port < 1 { give 11; }

    let cli = net_tcp_connect_port("127.0.0.1", port, 2000);
    given cli < 1 { give 12; }
    let accepted = net_tcp_accept(srv, 2000);
    given accepted < 1 { give 13; }
    let w = net_tcp_write(cli, "GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    given w <= 0 { give 14; }
    let req = net_tcp_read(accepted, 1024, 2000);
    net_free_str(req);
    let sent = http_send_response(accepted, "201 Created", "application/json", "{\"ok\":true}");
    given sent <= 0 { give 15; }
    let ca = net_tcp_close(accepted);
    given ca < 0 { give 16; }
    let resp = net_tcp_read(cli, 4096, 2000);
    let resp_code = http_status_code(resp);
    let resp_off = http_body_offset(resp);
    http_free_str(resp);
    let cc = net_tcp_close(cli);
    let cs = net_tcp_close(srv);
    given cc < 0 || cs < 0 || resp_code != 201 || resp_off <= 0 { give 17; }

    println("STD_HTTP_LOOPBACK_OK");
    give 0;
}
"##;
    let input = temp_iz_file(source);
    let input_arg = input.to_string_lossy().to_string();
    let output = run_izelc_from_repo(&["--run", &input_arg]);
    let _ = fs::remove_file(&input);
    assert!(
        output.status.success(),
        "expected exit 0, stderr: {}, stdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("STD_HTTP_LOOPBACK_OK"),
        "missing STD_HTTP_LOOPBACK_OK in stdout: {stdout}"
    );
}

#[test]
fn runtime_std_collections_v033_growable_vec_and_strmap() {
    let src = r#"
draw std/collections

forge main() -> int {
    let ~v = vec_new(2)
    v = vec_push_grow(v, 10)
    v = vec_push_grow(v, 20)
    v = vec_push_grow(v, 30)
    v = vec_push_grow(v, 40)
    v = vec_push_grow(v, 50)
    let vlen = vec_len(v)
    let vcap = vec_cap(v)
    let vsum = vec_get(v, 0) + vec_get(v, 4)
    vec_free(v)

    let m = strmap_new(8)
    let _p1 = strmap_put(m, "alpha", 11)
    let _p2 = strmap_put(m, "beta", 22)
    let _p3 = strmap_put(m, "alpha", 33)
    let has_b = strmap_contains(m, "beta")
    let a = strmap_get_or(m, "alpha", -1)
    let b = strmap_get_or(m, "beta", -1)
    let _rm = strmap_remove(m, "beta")
    let mlen = strmap_len(m)
    strmap_free(m)

    given vlen == 5 && vcap >= 8 && vsum == 60 && has_b && a == 33 && b == 22 && mlen == 1 {
        give 0
    }
    give 1
}
"#;
    let dir = std::env::temp_dir().join(format!(
        "izel_v033_coll_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("coll_v033.iz");
    std::fs::write(&file, src).unwrap();

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .arg("--run")
        .env(
            "IZEL_STD_PATH",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"),
        )
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "coll_v033 failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn runtime_v034_reference_projects_compile_and_run() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let std_dir = repo_root.join("std");
    let projects = [
        "sample_applications/projects/cli_kv_processor/src/main.iz",
        "sample_applications/projects/http_json_service/src/main.iz",
    ];
    for rel in projects {
        let entry = repo_root.join(rel);
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .arg(&entry)
            .arg("--run")
            .env("IZEL_STD_PATH", &std_dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "reference project {} failed: stdout={} stderr={}",
            rel,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn runtime_v036_strmap_grow_and_http_content_length() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let std_dir = repo_root.join("std");
    let src = r#"
draw std/collections
draw std/http

forge main() -> int {
    let ~m = strmap_new(4)
    m = strmap_put_grow(m, "k1", 10)
    m = strmap_put_grow(m, "k2", 20)
    m = strmap_put_grow(m, "k3", 30)
    m = strmap_put_grow(m, "k4", 40)
    m = strmap_put_grow(m, "k5", 50)
    m = strmap_put_grow(m, "k2", 25)
    let sum = strmap_get_or(m, "k1", 0)
        + strmap_get_or(m, "k2", 0)
        + strmap_get_or(m, "k5", 0)
    let ok_len = strmap_len(m)
    strmap_free(m)

    let cl1 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 42\r\n\r\nhi")
    let cl2 = http_content_length("HTTP/1.1 200 OK\r\ncontent-length:  7  \r\n\r\nabcdefg")
    let cl3 = http_content_length("HTTP/1.1 200 OK\r\nX-Other: 1\r\n\r\n")
    let cl3_st = http_raw_io_last_status()
    let cl4 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 123abc\r\n\r\n")
    let cl4_st = http_raw_io_last_status()
    let cl5 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 123, 456\r\n\r\n")
    let cl6 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 5")
    let bad_ver = http_status_code("HTTP/bad 200 OK\r\n")
    let empty_ver = http_status_code("HTTP/ 200 OK\r\n")
    let dots_ver = http_status_code("HTTP/.. 200 OK\r\n")
    let multi_ver = http_status_code("HTTP/1.1.1 200 OK\r\n")
    let v2_ver = http_status_code("HTTP/2.0 200 OK\r\n")
    let v10_ver = http_status_code("HTTP/1.0 200 OK\r\n")
    given v2_ver != -1 || v10_ver != 200 { give 99 }
    let empty_host = http_get("", 80, "/", 50)
    let slash_host = http_get("evil.com/path", 80, "/", 50)
    let at_host = http_get("user@evil.com", 80, "/", 50)
    let raw_bad_host = http_raw_request("bad host", 80, "GET / HTTP/1.1\r\n\r\n", 50)
    let crlf_get = http_get("127.0.0.1", 80, "/ok\r\nX-Injected: 1", 50)
    let crlf_resp = http_send_response(1, "200 OK\r\nX-Bad: 1", "text/plain", "hi")
    let bad_status_resp = http_send_response(1, "OK 200", "text/plain", "hi")
    let bad_status_sep = http_send_response(1, "200OK", "text/plain", "hi")
    let preported_host = http_get("example.com:8080", 80, "/", 50)
    let bslash_host = http_get("evil.com\\path", 80, "/", 50)
    let cl_te = http_content_length("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\nhello")
    let cl_byte0 = http_content_length("Content-Length: 5\r\n\r\nhello")
    let cl_ws_colon = http_content_length("HTTP/1.1 200 OK\r\nContent-Length : 5\r\n\r\nhello")
    let cl_te_ws = http_content_length("HTTP/1.1 200 OK\r\nTransfer-Encoding : chunked\r\nContent-Length: 5\r\n\r\nhello")
    let cl_max_i32 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 2147483647\r\n\r\n")
    let cl_ovf_i32 = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 2147483648\r\n\r\n")
    let cl_ovf_st = http_raw_io_last_status()
    let cl_ovf_big = http_content_length("HTTP/1.1 200 OK\r\nContent-Length: 9999999999999999999\r\n\r\n")
    let htab_reason = http_status_code("HTTP/1.1 200 O\tK\r\n\r\n")
    given sum == 85 && ok_len == 5 && cl1 == 42 && cl2 == 7 && cl3 == -1 && cl3_st == 0 && cl4 == -1 && cl4_st == -1 && cl_ovf_st == -1 && cl5 == -1 && cl6 == -1 && cl_te == -1 && cl_byte0 == -1 && cl_ws_colon == -1 && cl_te_ws == -1 && cl_max_i32 == 2147483647 && cl_ovf_i32 == -1 && cl_ovf_big == -1 && htab_reason == 200 && bad_ver == -1 && empty_ver == -1 && dots_ver == -1 && multi_ver == -1 && http_raw_str_len(empty_host) == 0 && http_raw_str_len(slash_host) == 0 && http_raw_str_len(at_host) == 0 && http_raw_str_len(preported_host) == 0 && http_raw_str_len(bslash_host) == 0 && http_raw_str_len(raw_bad_host) == 0 && http_raw_str_len(crlf_get) == 0 && crlf_resp == -1 && bad_status_resp == -1 && bad_status_sep == -1 {
        give 0
    }
    give 1
}
"#;
    let tmp = std::env::temp_dir().join(format!("izel_v036_rt_{}.iz", std::process::id()));
    std::fs::write(&tmp, src).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&tmp)
        .arg("--run")
        .env("IZEL_STD_PATH", &std_dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!(
        out.status.success(),
        "v036 runtime test failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn test_v0500_driver_borrow_error_json_format() {
    let tmp =
        std::env::temp_dir().join(format!("izel_v0500_borrow_json_{}.iz", std::process::id()));
    std::fs::write(
        &tmp,
        "forge main() -> int {\n    let ~x = 1\n    let r = &x\n    x = 2\n    let _ = r\n    give x\n}\n",
    )
    .unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args(["--error-format", "json", tmp.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    assert!(!out.status.success(), "expected borrow error exit");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(r#""severity":"error","code":"E0402""#),
        "expected JSON borrow diagnostic, got: {stderr}"
    );
    assert!(
        stderr.contains(r#""span":{"start":"#),
        "expected non-null span in JSON borrow diagnostic, got: {stderr}"
    );
    assert!(
        !stderr.contains("compilation aborted due to borrow check error(s)"),
        "expected pure JSON stderr without trailing plain-text bail, got: {stderr}"
    );
    for line in stderr.lines().filter(|l| !l.trim().is_empty()) {
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "expected every stderr line to be JSON, got: {line}"
        );
    }
}

#[test]
fn test_v0850_http_raw_request_loopback_and_human_multi_borrow_error() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // 1. Live loopback test for http_raw_request
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 512];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npong");
        req
    });

    let std_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("std");
    let src = format!(
        "draw std::http::*\nforge main() -> int {{\n    let resp = http_raw_request(\"127.0.0.1\", {port}, \"GET /ping HTTP/1.1\\r\\nHost: localhost\\r\\n\\r\\n\", 2000)\n    let st = http_last_status()\n    let code = http_status_code(resp)\n    http_free_str(resp)\n    given st == 0 && code == 200 {{ give 0 }}\n    give 1\n}}\n"
    );
    let tmp = std::env::temp_dir().join(format!("izel_v0850_http_{}.iz", std::process::id()));
    std::fs::write(&tmp, src).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&tmp)
        .arg("--run")
        .env("IZEL_STD_PATH", &std_dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp);
    let req_received = server.join().unwrap();
    assert!(
        out.status.success(),
        "expected http_raw_request loopback success, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        req_received.starts_with("GET /ping HTTP/1.1\r\n"),
        "unexpected request received: {req_received:?}"
    );

    // 2. Human-mode multi-borrow-error diagnostic exercises lazy SourceMap init + reuse
    let tmp_borrow =
        std::env::temp_dir().join(format!("izel_v0850_borrow_human_{}.iz", std::process::id()));
    std::fs::write(
        &tmp_borrow,
        "forge f1() -> int {
    let ~x = 1
    let r = &x
    x = 2
    let _ = r
    give x
}
forge f2() -> int {
    let ~y = 1
    let r = &y
    y = 2
    let _ = r
    give y
}
forge main() -> int {
    give f1() + f2()
}
",
    )
    .unwrap();
    let out_borrow = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&tmp_borrow)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&tmp_borrow);
    assert!(!out_borrow.status.success());
    let stderr = String::from_utf8_lossy(&out_borrow.stderr);
    assert!(
        stderr.contains("Borrow Check Error in 'f1'")
            && stderr.contains("Borrow Check Error in 'f2'"),
        "expected both human-mode borrow diagnostics, got: {stderr}"
    );
}

#[test]
fn test_v0860_link_preserves_existing_dot_o_and_url_ipv4_overflow_guard() {
    let dir = std::env::temp_dir().join(format!("izel_v0860_obj_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let src = dir.join("app.iz");
    let out_bin = dir.join("app");
    let user_obj = dir.join("app.o");
    let sentinel = b"USER_PREEXISTING_OBJECT_FILE_SENTINEL";
    std::fs::write(&user_obj, sentinel).unwrap();
    std::fs::write(
        &src,
        "forge main() -> int {
    give 0
}
",
    )
    .unwrap();

    let run1 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([src.to_str().unwrap(), "-o", out_bin.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        run1.status.success(),
        "izelc -o failed: {}",
        String::from_utf8_lossy(&run1.stderr)
    );
    assert_eq!(std::fs::read(&user_obj).unwrap(), sentinel);

    let exec_res = std::process::Command::new(&out_bin).output().unwrap();
    assert!(exec_res.status.success(), "compiled binary failed");

    let run2 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            src.to_str().unwrap(),
            "--emit",
            "bin",
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        run2.status.success(),
        "izelc --emit bin failed: {}",
        String::from_utf8_lossy(&run2.stderr)
    );
    assert_eq!(std::fs::read(&user_obj).unwrap(), sentinel);

    let url_src = dir.join("url_overflow.iz");
    std::fs::write(
        &url_src,
        r#"draw std/url
forge main() -> int {
    given url_is_valid_ipv4_span("999999999999999.0.0.1", 0, 21) {
        give 1
    }
    give 0
}
"#,
    )
    .unwrap();
    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let run_url = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .current_dir(workspace_root)
        .args(["--run", url_src.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        run_url.status.success(),
        "izelc --run url_overflow failed: {}",
        String::from_utf8_lossy(&run_url.stderr)
    );

    let bad_bin = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            src.to_str().unwrap(),
            "--emit",
            "bin",
            "--target",
            "nonexistent-arch-unknown-none",
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad_bin.status.success());

    let bad_default = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .args([
            src.to_str().unwrap(),
            "--target",
            "nonexistent-arch-unknown-none",
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!bad_default.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0870_driver_temp_obj_create_failure_in_bin_and_default_out() {
    let dir = std::env::temp_dir().join(format!(
        "izel_v0870_badtmp_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.iz");
    std::fs::write(&src, "forge main() -> int { give 0 }\n").unwrap();
    let out_bin = dir.join("out_bin");
    let bad_tmpdir = dir.join("nonexistent_tmpdir_v0870");

    let status1 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("--emit")
        .arg("bin")
        .arg("-o")
        .arg(&out_bin)
        .env("TMPDIR", &bad_tmpdir)
        .output()
        .unwrap();
    assert!(
        !status1.status.success(),
        "expected --emit bin to fail when TMPDIR does not exist"
    );

    let status2 = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&src)
        .arg("-o")
        .arg(&out_bin)
        .env("TMPDIR", &bad_tmpdir)
        .output()
        .unwrap();
    assert!(
        !status2.status.success(),
        "expected default -o binary compile to fail when TMPDIR does not exist"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0910_std_http_empty_reason_and_json_lone_surrogate() {
    let dir = std::env::temp_dir().join(format!("izel_v0910_std_http_json_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();

    let cases = [
        (
            "http_main.iz",
            "http_bin",
            r#"draw std::http::*

forge main() -> int {
    given !http_has_valid_status_line("200 ") {
        give 1
    }
    given http_has_valid_status_line("200  ") {
        give 2
    }
    give 0
}
"#,
        ),
        (
            "json_main.iz",
            "json_bin",
            r#"draw std::json::*

forge main() -> int {
    given json_is_valid("\"\\uD800\"") {
        give 3
    }
    given !json_is_valid("\"\\u0041\"") {
        give 4
    }
    give 0
}
"#,
        ),
    ];

    for (src_name, bin_name, code) in cases {
        let src = dir.join(src_name);
        let bin = dir.join(bin_name);
        std::fs::write(&src, code).unwrap();
        let compile = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .current_dir(&repo_root)
            .arg(&src)
            .arg("-o")
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "izelc compile failed for {src_name}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = std::process::Command::new(&bin).output().unwrap();
        assert!(
            run.status.success(),
            "{bin_name} exited with {:?}",
            run.status.code()
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0920_stdlib_json_surrogates_and_http_rfc9112() {
    let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let dir = std::env::temp_dir().join(format!(
        "izel_v0920_stdlib_io_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    let cases = [
        (
            "json_surrogates.iz",
            "json_surrogates_bin",
            r#"draw std::json::*

forge main() -> int {
    given !json_is_valid("\"\\uD83D\\uDE00\"") {
        give 1
    }
    given json_is_valid("\"\\uD83D\"") {
        give 2
    }
    given json_is_valid("\"\\uDE00\"") {
        give 3
    }
    given json_is_valid("\"\\uD83D\\u0041\"") {
        give 4
    }
    given json_is_valid("\"\\uD83Dabc\"") {
        give 5
    }
    give 0
}
"#,
        ),
        (
            "http_rfc9112.iz",
            "http_rfc9112_bin",
            r#"draw std::http::*

forge main() -> int {
    given http_has_valid_status_line("200 \tOK") {
        give 1
    }
    given !http_has_valid_status_line("200 café") {
        give 2
    }
    give 0
}
"#,
        ),
    ];

    for (src_name, bin_name, code) in cases {
        let src = dir.join(src_name);
        let bin = dir.join(bin_name);
        std::fs::write(&src, code).unwrap();
        let compile = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .current_dir(&repo_root)
            .arg(&src)
            .arg("-o")
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "izelc compile failed for {src_name}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = std::process::Command::new(&bin).output().unwrap();
        assert!(
            run.status.success(),
            "{bin_name} exited with {:?}",
            run.status.code()
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v0930_json_quiet_logs_and_json_surrogate_key() {
    let dir = std::env::temp_dir().join(format!("izel_v0930_integ_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = env!("CARGO_BIN_EXE_izelc");

    // 1. --error-format json suppresses "Wrote ..." stdout for obj, asm, bin, and default -o
    let src_path = dir.join("simple.iz");
    std::fs::write(&src_path, "forge main() -> int { give 0 }\n").unwrap();
    for (emit, name) in [
        (Some("ir"), "out.ll"),
        (Some("obj"), "out.o"),
        (Some("asm"), "out.s"),
        (Some("bin"), "out_bin"),
        (None, "out_default"),
    ] {
        let out_path = dir.join(name);
        let mut cmd = std::process::Command::new(bin);
        cmd.arg(&src_path)
            .arg("--error-format")
            .arg("json")
            .arg("-o")
            .arg(&out_path);
        if let Some(e) = emit {
            cmd.arg("--emit").arg(e);
        }
        let output = cmd.output().unwrap();
        assert!(
            output.status.success(),
            "izelc failed for emit={emit:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).trim().is_empty(),
            "expected empty stdout under --error-format json for emit={emit:?}, got: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(out_path.is_file());
    }

    // 2. std/json.iz json_key_matches decodes UTF-16 surrogate pairs (\uD83D\uDE00 == 😀)
    let json_path = dir.join("json_surrogate.iz");
    let json_prog = "draw std/io\ndraw std/json\nforge main() -> int {\n    let payload = \"{\\\"\\\\uD83D\\\\uDE00\\\":\\\"smile\\\"}\"\n    println_int(json_get_str_len(payload, \"😀\"))\n    println_int(json_get_str_len(payload, \"bad\"))\n    give 0\n}\n";
    std::fs::write(&json_path, json_prog).unwrap();
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let output = std::process::Command::new(bin)
        .current_dir(repo_root)
        .arg(&json_path)
        .arg("--run")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "std/json surrogate test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("5\n-1"), "expected 5 and -1, got: {stdout}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_v100_pillar1_raii_drop_hooks_and_pillar2_generics_f64_inference() {
    let src = r#"
draw std/io
draw std/str
draw std/collections

shape Guard {
    id: int
}

forge Guard_drop(g: Guard) -> void {
    print("Guard_drop called")
}

forge orphan_drop(x: int) -> int {
    give x
}

forge identity<T>(x: T) -> T {
    give x
}

forge main() -> int {
    let x = -4.25
    let abs_x = given x < 0.0 { 0.0 - x } else { x }
    let g = identity(42)
    let ~s = concat("hello ", "izel")
    s = to_upper(s)
    println(s)
    let moved = concat("move-", "ok")
    let moved2 = moved
    println(moved2)
    let guard = Guard { id: 7 }
    let _gid = guard.id
    let ~v = vec_new(2)
    v = vec_push_grow(v, 10)
    v = vec_push_grow(v, 20)
    v = vec_push_grow(v, 30)
    let ~i = 0
    while i < 3 {
        let tmp = concat("loop-", "item")
        given i == 1 {
            i += 1
            next
        }
        given i == 2 {
            break
        }
        i += 1
    }
    given g == 42 && vec_len(v) == 3 && abs_x > 4.2 {
        give 0
    }
    give 1
}
"#;
    let dir = std::env::temp_dir().join(format!(
        "izel_v100_p1p2_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p1p2.iz");
    std::fs::write(&file, src).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file)
        .arg("--run")
        .env(
            "IZEL_STD_PATH",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"),
        )
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "p1p2 failed: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("HELLO IZEL"),
        "expected HELLO IZEL in stdout: {stdout}"
    );
    assert!(
        stdout.contains("move-ok"),
        "expected move-ok in stdout: {stdout}"
    );
    assert!(
        stdout.contains("Guard_drop called"),
        "expected Guard_drop called in stdout: {stdout}"
    );

    // Cover nested ward drop-hook collection + invalid <Shape>_drop rejection + non-test https path.
    let src_ward = r#"
draw std/io
draw std/http

ward nested_drop {
    shape Inner {
        v: int
    }
    forge Inner_drop(x: Inner) -> void {
        println("Inner_drop called")
    }
}

shape BadDrop {
    v: int
}
forge BadDrop_drop(a: int, b: int) -> int {
    give a + b
}

shape WrongParamDrop {
    v: int
}
forge WrongParamDrop_drop(o: BadDrop) -> void {
    let _ = o.v
}

shape RetDrop {
    v: int
}
forge RetDrop_drop(r: RetDrop) -> int {
    give r.v
}

forge main() -> int {
    let b = BadDrop { v: 1 }
    let _ = BadDrop_drop(b.v, 2)
    let _ = https_request("GET", "https://127.0.0.1:1/closed", "", "", 50)
    println("WARD_AND_HTTPS_OK")
    give 0
}
"#;
    let dir_w = std::env::temp_dir().join(format!(
        "izel_v100_ward_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir_w).unwrap();
    let file_w = dir_w.join("ward_https.iz");
    std::fs::write(&file_w, src_ward).unwrap();
    let out_w = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(&file_w)
        .arg("--run")
        .env(
            "IZEL_STD_PATH",
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"),
        )
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir_w);
    let stdout_w = String::from_utf8_lossy(&out_w.stdout);
    let stderr_w = String::from_utf8_lossy(&out_w.stderr);
    assert!(
        out_w.status.success(),
        "ward/https failed: stdout={stdout_w} stderr={stderr_w}"
    );
    assert!(
        stdout_w.contains("WARD_AND_HTTPS_OK"),
        "stdout_w={stdout_w}"
    );
}

#[test]
fn test_v100_pillar5_three_zero_free_dogfood_apps() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.join("../..");
    let std_path = root.join("std");
    let cases = [
        ("examples/v1_https_rest_cli.iz", "REST OK: izel-cloud"),
        (
            "examples/v1_native_gui_calculator.iz",
            "GUI CALC OK: frames=2",
        ),
        ("examples/v1_json_http_server.iz", "JSON HTTP SERVER OK"),
    ];
    for (rel, expected) in cases {
        let src = std::fs::read_to_string(root.join(rel)).unwrap();
        assert!(
            !src.contains("free("),
            "{rel} must not contain manual free() calls"
        );
        // Verify automatic RAII lowering emits __izel_auto_free in LLVM IR
        let ir_out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .arg(root.join(rel))
            .arg("--emit")
            .arg("llvm-ir")
            .env("IZEL_STD_PATH", &std_path)
            .output()
            .unwrap();
        assert!(
            ir_out.status.success(),
            "{rel} --emit llvm-ir failed: {}",
            String::from_utf8_lossy(&ir_out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&ir_out.stdout).contains("@free("),
            "{rel} LLVM IR must contain automatic __izel_auto_free cleanup"
        );
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .arg(root.join(rel))
            .arg("--run")
            .env("IZEL_STD_PATH", &std_path)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "{rel} failed: stdout={stdout} stderr={stderr}"
        );
        assert!(
            stdout.contains(expected),
            "{rel} missing expected '{expected}' in stdout: {stdout}"
        );
    }

    // Exercise live loopback HTTP path of v1_https_rest_cli.iz via IZEL_DEMO_URL
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = std::io::Read::read(&mut stream, &mut req_buf);
            let body = r#"{"service":"izel-live","status":200}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = std::io::Write::write_all(&mut stream, resp.as_bytes());
        }
    });
    let live_out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
        .arg(root.join("examples/v1_https_rest_cli.iz"))
        .arg("--run")
        .env("IZEL_STD_PATH", &std_path)
        .env("IZEL_DEMO_URL", format!("http://127.0.0.1:{port}/status"))
        .output()
        .unwrap();
    let _ = srv.join();
    assert!(
        live_out.status.success(),
        "live v1_https_rest_cli failed: {}",
        String::from_utf8_lossy(&live_out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&live_out.stdout).contains("izel-live"),
        "live v1_https_rest_cli missing live response: {}",
        String::from_utf8_lossy(&live_out.stdout)
    );
}
