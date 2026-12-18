use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_file(label: &str, content: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "izel-bench-test-{}-{}-{}.iz",
        label,
        std::process::id(),
        nonce
    ));
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn bench_runner_executes_benchmarks_with_text_and_json_output() {
    let src = r#"
@bench
forge bench_sum_loop() -> i32 {
    let ~sum = 0;
    let ~i = 0;
    while i < 200 {
        sum = sum + i;
        i = i + 1;
    }
    give sum;
}

@bench
forge bench_arith() -> i32 {
    give 21 * 2;
}

forge main() -> i32 {
    give 0;
}
"#;
    let file = temp_file("basic", src);
    let izelc = env!("CARGO_BIN_EXE_izelc");

    // 1. Human-readable mode
    let out = Command::new(izelc)
        .args([
            file.to_str().unwrap(),
            "-O",
            "2",
            "--bench",
            "--bench-warmup",
            "3",
            "--bench-iters",
            "15",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "bench text mode failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("running 2 benchmark(s)"),
        "stdout: {}",
        stdout
    );
    assert!(
        stdout.contains("bench bench_sum_loop ... median"),
        "stdout: {}",
        stdout
    );
    assert!(
        stdout.contains("bench bench_arith ... median"),
        "stdout: {}",
        stdout
    );
    assert!(
        stdout.contains("bench result: ok. 2 measured; 0 failed"),
        "stdout: {}",
        stdout
    );

    // 2. JSON + filter mode
    let out_json = Command::new(izelc)
        .args([
            file.to_str().unwrap(),
            "-O",
            "2",
            "--bench",
            "--bench-filter",
            "sum",
            "--bench-warmup",
            "2",
            "--bench-iters",
            "20",
            "--bench-json",
        ])
        .output()
        .unwrap();
    assert!(
        out_json.status.success(),
        "bench json mode failed: {}",
        String::from_utf8_lossy(&out_json.stderr)
    );
    let json_stdout = String::from_utf8_lossy(&out_json.stdout);
    let json_line = json_stdout.trim();
    assert!(
        json_line.starts_with('{') && json_line.ends_with('}') && !json_line.contains('\n'),
        "expected pure single-line JSON on stdout without compiler log pollution, got: {}",
        json_stdout
    );

    let out_zero = Command::new(izelc)
        .args([file.to_str().unwrap(), "--bench", "--bench-iters", "0"])
        .output()
        .unwrap();
    assert!(
        !out_zero.status.success(),
        "expected --bench-iters 0 to fail"
    );

    let extract_u64 = |key: &str| -> u64 {
        let needle = format!("\"{}\":", key);
        let idx = json_line
            .find(&needle)
            .unwrap_or_else(|| panic!("missing {} in {}", key, json_line));
        let rest = &json_line[idx + needle.len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits
            .parse::<u64>()
            .unwrap_or_else(|_| panic!("invalid u64 for {} in {}", key, json_line))
    };

    assert!(json_line.contains("\"measured\":1"), "json: {}", json_line);
    assert!(json_line.contains("\"failed\":0"), "json: {}", json_line);
    assert!(
        json_line.contains("\"name\":\"bench_sum_loop\""),
        "json: {}",
        json_line
    );
    assert!(json_line.contains("\"warmup\":2"), "json: {}", json_line);
    assert!(
        json_line.contains("\"iterations\":20"),
        "json: {}",
        json_line
    );
    assert!(json_line.contains("\"error\":null"), "json: {}", json_line);

    let min_ns = extract_u64("min_ns");
    let median_ns = extract_u64("median_ns");
    let p95_ns = extract_u64("p95_ns");
    let max_ns = extract_u64("max_ns");
    assert!(min_ns <= median_ns, "min={} median={}", min_ns, median_ns);
    assert!(median_ns <= p95_ns, "median={} p95={}", median_ns, p95_ns);
    assert!(p95_ns <= max_ns, "p95={} max={}", p95_ns, max_ns);

    let _ = fs::remove_file(&file);
}

#[test]
fn bench_runner_rejects_invalid_signatures_and_conflicting_flags() {
    let src = r#"
@bench
forge bad_bench(x: i32) -> i32 {
    give x;
}

forge main() -> i32 { give 0; }
"#;
    let file = temp_file("invalid", src);
    let izelc = env!("CARGO_BIN_EXE_izelc");

    // 1. Parameterized @bench fails with non-zero exit
    let bad = Command::new(izelc)
        .args([file.to_str().unwrap(), "--bench", "--bench-iters", "5"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let stdout = String::from_utf8_lossy(&bad.stdout);
    assert!(
        stdout.contains("0 non-variadic parameters"),
        "expected param error, got: {}",
        stdout
    );

    // 2. --bench-json without --bench fails
    let bad_flag = Command::new(izelc)
        .args([file.to_str().unwrap(), "--bench-json"])
        .output()
        .unwrap();
    assert!(!bad_flag.status.success());

    // 3. --bench with --test fails
    let conflict = Command::new(izelc)
        .args([file.to_str().unwrap(), "--bench", "--test"])
        .output()
        .unwrap();
    assert!(!conflict.status.success());

    let _ = fs::remove_file(&file);
}
