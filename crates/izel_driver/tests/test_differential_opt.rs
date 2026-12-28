use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static DIFF_COUNTER: AtomicU64 = AtomicU64::new(0);

fn izelc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_izelc")
}

fn extract_jit_section(stdout: &str) -> String {
    let start_marker = "--- JIT Execution ---";
    if let Some(s_idx) = stdout.find(start_marker) {
        return stdout[s_idx + start_marker.len()..].trim().to_string();
    }
    stdout.trim().to_string()
}

fn extract_jit_program_lines(jit_section: &str) -> Vec<&str> {
    jit_section
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("JIT Exit Code:")
                && !line.chars().all(|c| c == '-')
        })
        .collect()
}

fn assert_o0_o2_o3_match(name: &str, src: &str, expected_lines: &[&str]) {
    let n = DIFF_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let path: PathBuf =
        std::env::temp_dir().join(format!("izel_diff_opt_{}_{}_{}.iz", name, pid, n));
    fs::write(&path, src).expect("write temp .iz");

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run_opt = |opt: &str| {
        Command::new(izelc_bin())
            .current_dir(&repo_root)
            .arg(&path)
            .arg("-O")
            .arg(opt)
            .arg("--run")
            .output()
            .expect("run izelc")
    };

    let out_o0 = run_opt("0");
    let out_o2 = run_opt("2");
    let out_o3 = run_opt("3");
    let _ = fs::remove_file(&path);

    let stdout_o0 = String::from_utf8_lossy(&out_o0.stdout);
    let stderr_o0 = String::from_utf8_lossy(&out_o0.stderr);
    let stdout_o2 = String::from_utf8_lossy(&out_o2.stdout);
    let stderr_o2 = String::from_utf8_lossy(&out_o2.stderr);
    let stdout_o3 = String::from_utf8_lossy(&out_o3.stdout);
    let stderr_o3 = String::from_utf8_lossy(&out_o3.stderr);

    assert!(
        out_o0.status.success(),
        "[{}] -O0 failed (code {:?}):\nstdout:\n{}\nstderr:\n{}",
        name,
        out_o0.status.code(),
        stdout_o0,
        stderr_o0
    );
    assert!(
        out_o2.status.success(),
        "[{}] -O2 failed (code {:?}):\nstdout:\n{}\nstderr:\n{}",
        name,
        out_o2.status.code(),
        stdout_o2,
        stderr_o2
    );
    assert!(
        out_o3.status.success(),
        "[{}] -O3 failed (code {:?}):\nstdout:\n{}\nstderr:\n{}",
        name,
        out_o3.status.code(),
        stdout_o3,
        stderr_o3
    );

    let jit_o0 = extract_jit_section(&stdout_o0);
    let jit_o2 = extract_jit_section(&stdout_o2);
    let jit_o3 = extract_jit_section(&stdout_o3);

    assert_eq!(
        jit_o0, jit_o2,
        "[{}] differential mismatch between -O0 and -O2!\n--- -O0 ---\n{}\n--- -O2 ---\n{}",
        name, jit_o0, jit_o2
    );
    assert_eq!(
        jit_o0, jit_o3,
        "[{}] differential mismatch between -O0 and -O3!\n--- -O0 ---\n{}\n--- -O3 ---\n{}",
        name, jit_o0, jit_o3
    );

    assert!(
        jit_o0.contains("JIT Exit Code: 0"),
        "[{}] expected 'JIT Exit Code: 0' in JIT output:\n{}",
        name,
        jit_o0
    );
    let actual_lines = extract_jit_program_lines(&jit_o0);
    assert_eq!(
        actual_lines, expected_lines,
        "[{}] unexpected exact JIT output lines!\nactual: {:?}\nexpected: {:?}\nfull JIT output:\n{}",
        name, actual_lines, expected_lines, jit_o0
    );
}

#[test]
fn diff_opt_arithmetic_constant_folding_and_gvn() {
    let src = r#"
draw std/io;

forge compute(x: i32, y: i32) -> i32 {
    let a = (x + y) * 3 - (x + y) * 2;
    let b = (x + y) + 0;
    let c = (a * 1) + (b * 0) + (x * 4) / 2;
    let d = (c % 7) + (y % 5);
    give a + b + c + d;
}

forge main() -> i32 {
    let r1 = compute(11, 13);
    let r2 = compute(-9, 25);
    let r3 = compute(100, -37);
    println_int(r1);
    println_int(r2);
    println_int(r3);
    give 0;
}
"#;
    assert_o0_o2_o3_match("arith_gvn", src, &["101", "28", "391"]);
}

#[test]
fn diff_opt_loops_and_licm_invariants() {
    let src = r#"
draw std/io;

forge nested_sum(limit: i32, factor: i32) -> i32 {
    let ~acc = 0;
    let ~i = 0;
    while i < limit {
        let inv = factor * 7 + 3;
        let ~j = 0;
        while j < 5 {
            acc = acc + inv + i * 2 - j;
            j = j + 1;
        }
        i = i + 1;
    }
    give acc;
}

forge main() -> i32 {
    println_int(nested_sum(12, 4));
    println_int(nested_sum(0, 99));
    give 0;
}
"#;
    assert_o0_o2_o3_match("loops_licm", src, &["2400", "0"]);
}

#[test]
fn diff_opt_branching_and_jump_threading() {
    let src = r#"
draw std/io;

forge classify(n: i32) -> i32 {
    let ~tag = 0;
    given n < 0 {
        tag = 1;
    } else {
        given n == 0 {
            tag = 2;
        } else {
            given n > 10 && n < 20 {
                tag = 3;
            } else {
                given n == 42 || n == 99 {
                    tag = 4;
                } else {
                    tag = 5;
                }
            }
        }
    }
    given tag == 3 {
        give tag * 10 + n;
    }
    give tag * 10;
}

forge main() -> i32 {
    println_int(classify(-5));
    println_int(classify(0));
    println_int(classify(15));
    println_int(classify(42));
    println_int(classify(100));
    give 0;
}
"#;
    assert_o0_o2_o3_match("jump_thread", src, &["10", "20", "45", "40", "50"]);
}

#[test]
fn diff_opt_recursion_tco_and_fibonacci() {
    let src = r#"
draw std/io;

forge gcd(a: i32, b: i32) -> i32 {
    given b == 0 {
        give a;
    }
    give gcd(b, a % b);
}

forge fib(n: i32) -> i32 {
    given n <= 1 {
        give n;
    }
    give fib(n - 1) + fib(n - 2);
}

forge main() -> i32 {
    println_int(gcd(1071, 462));
    println_int(fib(14));
    give 0;
}
"#;
    assert_o0_o2_o3_match("recursion_tco", src, &["21", "377"]);
}

#[test]
fn diff_opt_dead_stores_and_live_overwrites() {
    let src = r#"
draw std/io;

forge dse_probe(flag: bool) -> i32 {
    let ~x = 10;
    x = 20;
    let first = x;
    x = 30;
    given flag {
        x = 40;
    }
    let second = x;
    x = 50;
    x = 60;
    give first + second + x;
}

forge main() -> i32 {
    println_int(dse_probe(true));
    println_int(dse_probe(false));
    give 0;
}
"#;
    assert_o0_o2_o3_match("dse_live", src, &["120", "110"]);
}

#[test]
fn diff_opt_inline_and_sccp_constants() {
    let src = r#"
draw std/io;

forge helper_double(v: i32) -> i32 {
    give v * 2 + 1;
}

forge helper_chain(a: i32, b: i32) -> i32 {
    let k = helper_double(a);
    given k > 10 {
        give k + helper_double(b);
    }
    give k - b;
}

forge main() -> i32 {
    let c1 = helper_chain(6, 4);
    let c2 = helper_chain(2, 4);
    println_int(c1);
    println_int(c2);
    give 0;
}
"#;
    assert_o0_o2_o3_match("inline_sccp", src, &["22", "1"]);
}

#[test]
fn diff_opt_std_crypto_and_hash_workload() {
    let src = r#"
draw std/io;
draw std/crypto;

forge main() -> i32 {
    println_int(crc32_str("123456789") as int);
    println_int(adler32_str("Wikipedia") as int);
    println_int(fnv1a_64_str("izel") as int);
    given crypto_luhn_is_valid("79927398713") {
        println("LUHN_OK");
    }
    give 0;
}
"#;
    assert_o0_o2_o3_match(
        "std_crypto",
        src,
        &["-873187034", "300286872", "-587751885", "LUHN_OK"],
    );
}

#[test]
fn diff_opt_std_regex_and_semver_workload() {
    let src = r#"
draw std/io;
draw std/regex;
draw std/semver;

forge main() -> i32 {
    given regex_is_match("v[0-9]+\\.[0-9]+\\.[0-9]+", "release v0.24.0 ready") {
        println("REGEX_OK");
    }
    println_int(regex_count("[0-9]+", "a12b345c6"));
    println_int(semver_compare("0.24.0", "0.23.0"));
    println_int(semver_compare("1.0.0", "1.0.0"));
    give 0;
}
"#;
    assert_o0_o2_o3_match("std_regex_semver", src, &["REGEX_OK", "3", "1", "0"]);
}

#[test]
fn diff_opt_std_json_and_csv_workload() {
    let src = r#"
draw std/io;
draw std/json;
draw std/csv;

forge main() -> i32 {
    given json_is_valid("{\"lang\":\"izel\",\"ver\":24,\"ok\":true}") {
        println("JSON_OK");
    }
    println_int(csv_field_count("alpha,beta,\"gamma,delta\",epsilon", 0));
    give 0;
}
"#;
    assert_o0_o2_o3_match("std_json_csv", src, &["JSON_OK", "4"]);
}

#[test]
fn diff_opt_std_args_and_process_workload() {
    let src = r#"
draw std/io;
draw std/args;
draw std/process;

forge main() -> i32 {
    given args_count() >= 1 {
        println("ARGS_OK");
    }
    given proc_is_ok(0) && proc_is_error(1) {
        println("PROC_STATUS_OK");
    }
    let rc = proc_run("true");
    println_int(rc);
    give 0;
}
"#;
    assert_o0_o2_o3_match("std_args_proc", src, &["ARGS_OK", "PROC_STATUS_OK", "0"]);
}

#[test]
fn diff_opt_zone_arena_and_mutability() {
    let src = r#"
draw std/io;

forge main() -> i32 {
    let ~acc = 0;
    let ~round = 1;
    while round <= 4 {
        zone scratch {
            let a = round * 10;
            let b = round + 2;
            acc = acc + a + b;
        }
        round = round + 1;
    }
    println_int(acc);
    give 0;
}
"#;
    assert_o0_o2_o3_match("zone_arena", src, &["118"]);
}

#[test]
fn diff_opt_contracts_and_pure_helpers() {
    let src = r#"
draw std/io;

@requires(n >= 0)
@ensures(result >= 0)
forge tri(n: i32) -> i32 {
    let ~s = 0;
    let ~i = 1;
    while i <= n {
        s = s + i;
        i = i + 1;
    }
    give s;
}

forge main() -> i32 {
    println_int(tri(10));
    println_int(tri(20));
    give 0;
}
"#;
    assert_o0_o2_o3_match("contracts_pure", src, &["55", "210"]);
}

#[test]
fn diff_opt_deep_arithmetic_and_short_circuit_logic() {
    let src = r#"
draw std/io;

forge mix(a: i32, b: i32, c: i32) -> i32 {
    let ~v = (a * 3 + b * 5 - c * 2) / 2;
    given (a > 0 && b > 0) || (c < 0 && v != 0) {
        v = v + (a % 7) * (b % 5);
    } else {
        v = v - 13;
    }
    give v;
}

forge main() -> i32 {
    println_int(mix(12, 9, 4));
    println_int(mix(-3, 8, -2));
    println_int(mix(-5, -5, 3));
    give 0;
}
"#;
    assert_o0_o2_o3_match("deep_arith_logic", src, &["56", "8", "-36"]);
}

#[test]
fn diff_opt_mutual_recursion_and_early_returns() {
    let src = r#"
draw std/io;

forge is_even_rec(n: i32) -> i32 {
    given n == 0 {
        give 1;
    }
    give is_odd_rec(n - 1);
}

forge is_odd_rec(n: i32) -> i32 {
    given n == 0 {
        give 0;
    }
    give is_even_rec(n - 1);
}

forge main() -> i32 {
    println_int(is_even_rec(18));
    println_int(is_odd_rec(17));
    println_int(is_even_rec(15));
    give 0;
}
"#;
    assert_o0_o2_o3_match("mutual_rec", src, &["1", "1", "0"]);
}
