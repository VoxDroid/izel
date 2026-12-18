use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static SPEC_COUNTER: AtomicU64 = AtomicU64::new(0);

fn izelc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_izelc")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn write_temp_iz(clause: &str, src: &str) -> PathBuf {
    let n = SPEC_COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "izel_spec_{}_{}_{}.iz",
        clause,
        std::process::id(),
        n
    ));
    fs::write(&path, src).expect("write temp spec .iz");
    path
}

fn run_spec_pass(clause: &str, src: &str, extra_args: &[&str], expected_substrings: &[&str]) {
    let path = write_temp_iz(clause, src);
    let mut cmd = Command::new(izelc_bin());
    cmd.current_dir(repo_root()).arg(&path);
    for a in extra_args {
        cmd.arg(a);
    }
    cmd.arg("--run");
    let out = cmd.output().expect("execute izelc");
    let _ = fs::remove_file(&path);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "[{}] expected PASS but failed (code {:?}):\nstdout:\n{}\nstderr:\n{}",
        clause,
        out.status.code(),
        stdout,
        stderr
    );
    for needle in expected_substrings {
        assert!(
            stdout.contains(needle),
            "[{}] expected '{}' in stdout:\n{}",
            clause,
            needle,
            stdout
        );
    }
}

fn run_spec_compile_pass(
    clause: &str,
    src: &str,
    extra_args: &[&str],
    expected_substrings: &[&str],
) {
    let path = write_temp_iz(clause, src);
    let mut cmd = Command::new(izelc_bin());
    cmd.current_dir(repo_root()).arg(&path);
    for a in extra_args {
        cmd.arg(a);
    }
    let out = cmd.output().expect("execute izelc");
    let _ = fs::remove_file(&path);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{}\n{}", stdout, stderr);
    assert!(
        out.status.success(),
        "[{}] expected compile PASS but failed (code {:?}):\n{}",
        clause,
        out.status.code(),
        combined
    );
    for needle in expected_substrings {
        assert!(
            combined.contains(needle),
            "[{}] expected '{}' in compiler output:\n{}",
            clause,
            needle,
            combined
        );
    }
}

fn run_spec_compile_fail(
    clause: &str,
    src: &str,
    extra_args: &[&str],
    expected_error_substring: &str,
) {
    let path = write_temp_iz(clause, src);
    let mut cmd = Command::new(izelc_bin());
    cmd.current_dir(repo_root()).arg(&path);
    for a in extra_args {
        cmd.arg(a);
    }
    let out = cmd.output().expect("execute izelc");
    let _ = fs::remove_file(&path);

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{}\n{}", stdout, stderr);

    assert!(
        !out.status.success(),
        "[{}] expected compile failure, but succeeded:\nstdout:\n{}",
        clause,
        stdout
    );
    assert!(
        combined.contains(expected_error_substring),
        "[{}] expected diagnostic containing '{}', got:\n{}",
        clause,
        expected_error_substring,
        combined
    );
}

// ============================================================================
// Chapter 01 — Lexical Structure (docs/spec/01-lexical.md)
// ============================================================================

#[test]
fn spec_01_lexical_comments_literals_and_operators() {
    let src = r#"draw std/io

// Single-line comment
/~ Multi-line
   /~ nested ~/
   block comment ~/
forge main() -> int !io {
    let dec = 42;
    let neg = -12;
    let sum = dec + neg;
    let flag = true && !false;
    given flag {
        println_int(sum);
    }
    give 0;
}
"#;
    run_spec_pass("01_lexical", src, &[], &["30"]);
}

#[test]
fn spec_01_lexical_rejects_unterminated_string() {
    let src = r#"forge main() -> int {
    let s = "unterminated
    give 0;
}
"#;
    run_spec_compile_fail("01_lexical_fail", src, &[], "error[");
}

// ============================================================================
// Chapter 02 — Syntax & Control Flow (docs/spec/02-syntax.md)
// ============================================================================

#[test]
fn spec_02_syntax_given_else_while_and_recursion() {
    let src = r#"draw std/io

forge fact(n: int) -> int {
    given n <= 1 {
        give 1;
    } else {
        give n * fact(n - 1);
    }
}

forge main() -> int !io {
    let ~acc = 0;
    let ~i = 1;
    while i <= 5 {
        acc = acc + i;
        i = i + 1;
    }
    println_int(acc);
    println_int(fact(5));
    give 0;
}
"#;
    run_spec_pass("02_syntax", src, &[], &["15", "120"]);
}

// ============================================================================
// Chapter 03 — Types & Inference (docs/spec/03-types.md)
// ============================================================================

#[test]
fn spec_03_types_primitives_structs_and_inference() {
    let src = r#"draw std/io

shape Point {
    x: int,
    y: int,
}

forge manhattan(x: int, y: int) -> int {
    let dx = x;
    let dy = y;
    give dx + dy;
}

forge main() -> int !io {
    let p = Point { x: 14, y: 28 };
    let d = manhattan(p.x, p.y);
    let ok = d == 42;
    let label = "spec-types";
    given ok {
        println(label);
        println_int(d);
    }
    give 0;
}
"#;
    run_spec_pass("03_types", src, &[], &["spec-types", "42"]);
}

#[test]
fn spec_03_types_rejects_type_mismatch() {
    let src = r#"forge bad() -> int {
    give "not_an_int";
}
forge main() -> int { give 0; }
"#;
    run_spec_compile_fail("03_types_fail", src, &[], "E301");
}

// ============================================================================
// Chapter 04 — Effects (docs/spec/04-effects.md)
// ============================================================================

#[test]
fn spec_04_effects_pure_vs_io_annotated() {
    let src = r#"draw std/io

forge pure_add(a: int, b: int) -> int {
    give a + b;
}

forge main() -> int !io {
    let r = pure_add(19, 23);
    println_int(r);
    give 0;
}
"#;
    run_spec_pass("04_effects", src, &["--check-effects"], &["42"]);
}

#[test]
fn spec_04_effects_rejects_io_in_pure_function() {
    let src = r#"forge io_step() !io {
}

forge main() !pure {
    io_step()
}
"#;
    run_spec_compile_fail("04_effects_fail", src, &["--check-effects"], "E0307");
}

// ============================================================================
// Chapter 05 — Memory Model & Mutability (docs/spec/05-memory.md)
// ============================================================================

#[test]
fn spec_05_memory_mutable_bindings_and_scoping() {
    let src = r#"draw std/io

forge main() -> int !io {
    let ~x = 10;
    x = x + 5;
    {
        let ~y = x * 2;
        y = y + 1;
        println_int(y);
    }
    println_int(x);
    give 0;
}
"#;
    run_spec_pass("05_memory", src, &[], &["31", "15"]);
}

// ============================================================================
// Chapter 06 — Witnesses (docs/spec/06-witnesses.md)
// ============================================================================

#[test]
fn spec_06_witnesses_zero_cost_and_retained_modes() {
    let src = r#"draw std/io

forge safe_div(a: int, b: NonZero<int>) -> int {
    give a / b;
}

forge main() -> int !io {
    let nz: NonZero<int> = raw 2;
    println_int(safe_div(84, nz));
    give 0;
}
"#;
    run_spec_pass("06_witnesses_default", src, &[], &["42"]);
    run_spec_pass("06_witnesses_keep", src, &["--keep-witnesses"], &["42"]);
}

// ============================================================================
// Chapter 07 — Contracts (docs/spec/07-contracts.md)
// ============================================================================

#[test]
fn spec_07_contracts_requires_and_ensures() {
    let src = r#"draw std/io

@requires(n >= 0)
@ensures(result >= 0)
forge square(n: int) -> int {
    give n * n;
}

forge main() -> int !io {
    println_int(square(7));
    give 0;
}
"#;
    run_spec_pass("07_contracts", src, &["--check-contracts"], &["49"]);
}

#[test]
fn spec_07_contracts_rejects_requires_violation() {
    let src = r#"@requires(n >= 0)
forge must_pos(n: int) -> int {
    give n;
}

forge main() -> int {
    give must_pos(-5);
}
"#;
    run_spec_compile_fail("07_contracts_fail", src, &["--check-contracts"], "E-REQ-0");
}

// ============================================================================
// Chapter 08 — Zone Arenas (docs/spec/08-zones.md)
// ============================================================================

#[test]
fn spec_08_zones_scoped_arena_block() {
    let src = r#"draw std/io

forge main() -> int !io {
    let ~total = 0;
    zone scratch {
        let a = 17;
        let b = 25;
        total = a + b;
    }
    println_int(total);
    give 0;
}
"#;
    run_spec_pass("08_zones", src, &[], &["42"]);
}

// ============================================================================
// Chapter 09 — Duality, Wards & Modules (docs/spec/09-duality.md)
// ============================================================================

#[test]
fn spec_09_duality_wards_and_std_modules() {
    let dual_src = r#"dual shape Codec<T> {
    forge tag(&self) -> int {
        give 42;
    }
}

forge main() -> int {
    give 0;
}
"#;
    run_spec_compile_pass(
        "09_duality_decl",
        dual_src,
        &[],
        &["Proving round-trip for pure dual shape 'Codec'"],
    );

    let ward_src = r#"draw std/io
draw std/crypto

ward math_util {
    forge double_plus(x: int) -> int {
        give x * 2 + 2;
    }
}

forge main() -> int !io {
    let ok = sha256_matches_hex("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    given ok {
        println_int(double_plus(20));
    }
    give 0;
}
"#;
    run_spec_pass("09_duality_ward", ward_src, &[], &["42"]);
}

// ============================================================================
// Appendix B & C — Keywords & Standard Library Parity
// ============================================================================

#[test]
fn spec_appendix_c_stdlib_core_modules_compile_and_run() {
    let src = r#"draw std/io
draw std/math
draw std/string
draw std/semver

forge main() -> int !io {
    let m = abs(-42);
    let ok = semver_is_valid("1.0.0-rc1");
    given ok {
        println_int(m);
    }
    give 0;
}
"#;
    run_spec_pass("appendix_c_stdlib", src, &[], &["42"]);
}
