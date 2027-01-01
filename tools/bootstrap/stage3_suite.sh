#!/usr/bin/env bash
# Stage-3 Pure-Izel Self-Hosted Compiler Verification Suite (60/60 End-to-End Tests)
# Compiles and executes 60 standalone end-to-end programs (60/60) using ONLY izelc_stage3.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STAGE3_BIN="${1:-${ROOT_DIR}/target/selfhost-bootstrap/izelc_stage3}"
if [[ -n "${2:-}" ]]; then
    WORK_DIR="$2"
    mkdir -p "${WORK_DIR}"
else
    WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/izel_stage3_suite.XXXXXX")"
    trap 'rm -rf "${WORK_DIR}"' EXIT
fi

if [[ ! -x "${STAGE3_BIN}" ]]; then
    echo "error: Stage-3 binary not found or not executable: ${STAGE3_BIN}" >&2
    exit 1
fi

PASS=0
TOTAL=60

run_case() {
    local id="$1"
    local name="$2"
    local expected="$3"
    local src_file="$4"
    shift 4
    local ll_file="${WORK_DIR}/${id}.ll"
    local bin_file="${WORK_DIR}/${id}_bin"
    local compile_timeout="${STAGE3_COMPILE_TIMEOUT:-60}"
    local -a compile_cmd=("${STAGE3_BIN}" "${src_file}" "${ll_file}")
    if [[ "$#" -gt 0 ]]; then
        compile_cmd+=(-m "$@" -o "${bin_file}")
    else
        compile_cmd+=("${bin_file}")
    fi
    if command -v timeout >/dev/null 2>&1; then
        local c_status=0
        timeout "${compile_timeout}" "${compile_cmd[@]}" > "${WORK_DIR}/${id}_compile.log" 2>&1 || c_status=$?
        if [[ "${c_status}" -eq 124 ]]; then
            echo "[FAIL] ${id} (${name}): compilation timed out after ${compile_timeout}s (exit 124; see ${WORK_DIR}/${id}_compile.log)" >&2
            tail -n 40 "${WORK_DIR}/${id}_compile.log" >&2 || true
            exit 124
        elif [[ "${c_status}" -ne 0 ]]; then
            echo "[FAIL] ${id} (${name}): compilation failed with exit ${c_status} (see ${WORK_DIR}/${id}_compile.log)" >&2
            tail -n 40 "${WORK_DIR}/${id}_compile.log" >&2 || true
            exit "${c_status}"
        fi
    else
        local c_status=0
        "${compile_cmd[@]}" > "${WORK_DIR}/${id}_compile.log" 2>&1 || c_status=$?
        if [[ "${c_status}" -ne 0 ]]; then
            echo "[FAIL] ${id} (${name}): compilation failed with exit ${c_status} (see ${WORK_DIR}/${id}_compile.log)" >&2
            tail -n 40 "${WORK_DIR}/${id}_compile.log" >&2 || true
            exit "${c_status}"
        fi
    fi
    local raw_out actual run_err="${WORK_DIR}/${id}_run.err"
    local run_timeout="${STAGE3_TEST_TIMEOUT:-30}"
    if command -v timeout >/dev/null 2>&1; then
        local r_status=0
        raw_out="$(timeout "${run_timeout}" "${bin_file}" 2>"${run_err}")" || r_status=$?
        if [[ "${r_status}" -eq 124 ]]; then
            echo "[FAIL] ${id} (${name}): binary timed out after ${run_timeout}s (exit 124)" >&2
            tail -n 20 "${run_err}" >&2 || true
            exit 124
        elif [[ "${r_status}" -ne 0 ]]; then
            echo "[FAIL] ${id} (${name}): binary failed with exit ${r_status}" >&2
            tail -n 20 "${run_err}" >&2 || true
            exit "${r_status}"
        fi
    else
        local r_status=0
        raw_out="$("${bin_file}" 2>"${run_err}")" || r_status=$?
        if [[ "${r_status}" -ne 0 ]]; then
            echo "[FAIL] ${id} (${name}): binary failed with exit ${r_status}" >&2
            tail -n 20 "${run_err}" >&2 || true
            exit "${r_status}"
        fi
    fi
    if [[ "${expected}" == *$'\n'* ]]; then
        actual="$(printf '%s' "${raw_out}" | tr -d '\r' | sed -E 's/[[:blank:]]+/ /g; s/^ //; s/ $//')"
    else
        actual="$(printf '%s' "${raw_out}" | tr -d '\r' | sed -E 's/[[:blank:]]+/ /g; s/^ //; s/ $//' | tr '\n' ' ' | sed -E 's/[[:blank:]]+/ /g; s/^ //; s/ $//')"
    fi
    if [[ "${actual}" != "${expected}" ]]; then
        echo "[FAIL] ${id} (${name}): expected '${expected}', got '${actual}'" >&2
        tail -n 20 "${run_err}" >&2 || true
        exit 1
    fi
    echo "[PASS] ${id} — ${name}: ${actual}"
    PASS=$((PASS + 1))
}

# 01: Recursive Fibonacci + GCD
cat << 'EOF' > "${WORK_DIR}/t01.iz"
forge fib(n: int) -> int {
    given n <= 1 { give n }
    give fib(n - 1) + fib(n - 2)
}
forge gcd(a: int, b: int) -> int {
    while b != 0 { let ~t = a % b; a = b; b = t }
    give a
}
forge main() -> int {
    println_int(fib(25))
    println_int(gcd(1071, 462))
    give 0
}
EOF
run_case t01 "Recursive Fibonacci + GCD" "75025 21" "${WORK_DIR}/t01.iz"

# 02: Array Literals + In-Place Insertion Sort + Short-Circuit &&/||
cat << 'EOF' > "${WORK_DIR}/t02.iz"
forge sort(arr: int, n: int) -> int {
    for i in 1..n {
        let key = arr[i]
        let ~j = i - 1
        while j >= 0 && arr[j] > key {
            arr[j + 1] = arr[j]
            j -= 1
        }
        arr[j + 1] = key
    }
    give 0
}
forge main() -> int {
    let a = [42, 7, 19, 3, 25, 11]
    sort(a, 6)
    a[0] += 100
    println_int(a[0])
    println_int(a[5])
    give 0
}
EOF
run_case t02 "Arrays + Insertion Sort + Short-Circuit &&" "103 42" "${WORK_DIR}/t02.iz"

# 03: Nested Shapes + Chained .field Reads + Mutable .field Assignment
cat << 'EOF' > "${WORK_DIR}/t03.iz"
forge step(pos: int, vel: int) -> int {
    pos.x += vel.x
    pos.y += vel.y
    give 0
}
forge main() -> int {
    let p = Particle { pos: Vec2 { x: 10, y: 20 }, vel: Vec2 { x: 3, y: 7 } }
    for i in 0..4 {
        let cur_p = p.pos
        let cur_v = p.vel
        step(cur_p, cur_v)
    }
    println_int(p.pos.x)
    println_int(p.pos.y)
    give 0
}
EOF
run_case t03 "Nested Shapes + Chained Reads + Mutation" "22 48" "${WORK_DIR}/t03.iz"

# 04: for .. / for ..= Range Loops + break/continue
cat << 'EOF' > "${WORK_DIR}/t04.iz"
forge main() -> int {
    let ~s1 = 0
    for i in 0..10 {
        given i % 2 == 0 { continue }
        s1 += i
    }
    let ~s2 = 0
    for j in 1..=10 {
        given j > 5 { break }
        s2 += j
    }
    println_int(s1)
    println_int(s2)
    give 0
}
EOF
run_case t04 "for ../..= Loops + break/continue" "25 15" "${WORK_DIR}/t04.iz"

# 05: match Pattern Dispatch + Unary ! / ~ / -
cat << 'EOF' > "${WORK_DIR}/t05.iz"
forge dispatch(op: int, v: int) -> int {
    let ~r = 0
    match op {
        1 => { r = -v },
        2 => { r = !v },
        3 => { r = (~v) & 255 },
        _ => { r = v * 10 },
    }
    give r
}
forge main() -> int {
    println_int(dispatch(1, 42))
    println_int(dispatch(2, 0))
    println_int(dispatch(3, 15))
    println_int(dispatch(99, 7))
    give 0
}
EOF
run_case t05 "match Dispatch + Unary !/~/-" "-42 1 240 70" "${WORK_DIR}/t05.iz"

# 06: Bitwise & Shift PRNG (&, |, ^, <<, >>)
cat << 'EOF' > "${WORK_DIR}/t06.iz"
forge mix(seed: int, n: int) -> int {
    let ~x = seed
    for i in 0..n {
        x = x ^ (x << 13)
        x = x ^ (x >> 7)
        x = (x ^ (x << 17)) & 2147483647
    }
    give x | 1
}
forge main() -> int {
    println_int(mix(246353424, 8))
    give 0
}
EOF
run_case t06 "Bitwise & Shift PRNG" "229449569" "${WORK_DIR}/t06.iz"

# 07: Multi-File (-m ... -o) Native Linking + IEEE-754 f64
cat << 'EOF' > "${WORK_DIR}/t07_mod.iz"
forge hypot_f64(a: int, b: int) -> int {
    let fa = to_f64(a)
    let fb = to_f64(b)
    give f64_sqrt(f64_add(f64_mul(fa, fa), f64_mul(fb, fb)))
}
EOF
cat << 'EOF' > "${WORK_DIR}/t07_main.iz"
forge main() -> int {
    println_f64(hypot_f64(3, 4))
    give 0
}
EOF
run_case t07 "Multi-File (-m/-o) + IEEE-754 f64" "5.000000" "${WORK_DIR}/t07_main.iz" "${WORK_DIR}/t07_mod.iz"

# 08: String Comparison (str_eq) + Byte Scanning
cat << 'EOF' > "${WORK_DIR}/t08.iz"
forge main() -> int {
    let s = "izel-v0.5"
    println_int(str_len(s))
    println_int(str_eq(s, "izel-v0.5"))
    println_int(str_eq(s, "other"))
    give 0
}
EOF
run_case t08 "String Equality (str_eq) + str_len" "9 1 0" "${WORK_DIR}/t08.iz"

# 09: Zone Arena Allocation + mem_zero Stress Test
cat << 'EOF' > "${WORK_DIR}/t09.iz"
forge main() -> int {
    let arena = zone_new(65536)
    let buf = zone_alloc(arena, 4096)
    mem_zero(buf, 4096)
    let ~acc = 0
    for i in 0..500 {
        write_i32(buf, i, i * 2 + 1)
    }
    for j in 0..500 {
        acc += read_i32(buf, j)
    }
    zone_free(arena)
    println_int(acc)
    give 0
}
EOF
run_case t09 "Zone Arena + mem_zero Stress Test" "250000" "${WORK_DIR}/t09.iz"

# 10: Self-Compilation Bit-for-Bit Fixed Point (Stage-3 -> Stage-4)
SELFHOST_TIMEOUT="${STAGE3_SELFHOST_TIMEOUT:-180}"
if command -v timeout >/dev/null 2>&1; then
    t10a_status=0
    timeout "${SELFHOST_TIMEOUT}" "${STAGE3_BIN}" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/izelc_stage4" > "${WORK_DIR}/t10_a.log" 2>&1 || t10a_status=$?
    if [[ "${t10a_status}" -eq 124 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage3 -> stage4 timed out after ${SELFHOST_TIMEOUT}s (exit 124; see ${WORK_DIR}/t10_a.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_a.log" >&2 || true
        exit 124
    elif [[ "${t10a_status}" -ne 0 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage3 -> stage4 failed with exit ${t10a_status} (see ${WORK_DIR}/t10_a.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_a.log" >&2 || true
        exit "${t10a_status}"
    fi
    t10b_status=0
    timeout "${SELFHOST_TIMEOUT}" "${WORK_DIR}/izelc_stage4" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage5_b.ll" "${WORK_DIR}/izelc_stage5" > "${WORK_DIR}/t10_b.log" 2>&1 || t10b_status=$?
    if [[ "${t10b_status}" -eq 124 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage4 -> stage5 timed out after ${SELFHOST_TIMEOUT}s (exit 124; see ${WORK_DIR}/t10_b.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_b.log" >&2 || true
        exit 124
    elif [[ "${t10b_status}" -ne 0 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage4 -> stage5 failed with exit ${t10b_status} (see ${WORK_DIR}/t10_b.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_b.log" >&2 || true
        exit "${t10b_status}"
    fi
else
    t10a_status=0
    "${STAGE3_BIN}" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/izelc_stage4" > "${WORK_DIR}/t10_a.log" 2>&1 || t10a_status=$?
    if [[ "${t10a_status}" -ne 0 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage3 -> stage4 failed with exit ${t10a_status} (see ${WORK_DIR}/t10_a.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_a.log" >&2 || true
        exit "${t10a_status}"
    fi
    t10b_status=0
    "${WORK_DIR}/izelc_stage4" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage5_b.ll" "${WORK_DIR}/izelc_stage5" > "${WORK_DIR}/t10_b.log" 2>&1 || t10b_status=$?
    if [[ "${t10b_status}" -ne 0 ]]; then
        echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage4 -> stage5 failed with exit ${t10b_status} (see ${WORK_DIR}/t10_b.log)" >&2
        tail -n 40 "${WORK_DIR}/t10_b.log" >&2 || true
        exit "${t10b_status}"
    fi
fi
if ! cmp -s "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/stage5_b.ll"; then
    echo "[FAIL] t10 (Self-Compilation Bit-for-Bit Fixed Point): stage4_a.ll and stage5_b.ll differ" >&2
    cmp "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/stage5_b.ll" >&2 || true
    diff -u "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/stage5_b.ll" | head -n 40 >&2 || true
    exit 1
fi
echo "[PASS] t10 — Self-Compilation Bit-for-Bit Fixed Point (Stage-4 == Stage-5)"
PASS=$((PASS + 1))


# 11: Operator Precedence (Shift, Bitwise, Logical &&/||, Left-Assoc Arithmetic)
cat << 'EOF' > "${WORK_DIR}/t11.iz"
forge main() -> int {
    println_int(1 << 2 + 1)
    println_int(1 | 2 ^ 3 & 6)
    println_int(1 || 0 && 0)
    println_int(10 - 3 - 2)
    println_int(100 / 10 / 2)
    println_int(-(3 + 4))
    give 0
}
EOF
run_case t11 "Operator Precedence (Shift/Bitwise/Logical/Arith)" "8 1 1 5 5 -7" "${WORK_DIR}/t11.iz"

# 12: Chained else given Ladders
cat << 'EOF' > "${WORK_DIR}/t12.iz"
forge classify(n: int) -> int {
    given n < 0 {
        give -1
    } else given n == 0 {
        give 0
    } else given n < 10 {
        give 1
    } else {
        give 2
    }
    give 99
}
forge main() -> int {
    println_int(classify(-5))
    println_int(classify(0))
    println_int(classify(7))
    println_int(classify(42))
    give 0
}
EOF
run_case t12 "Chained else given Ladders" "-1 0 1 2" "${WORK_DIR}/t12.iz"

# 13: Chained .field[idx] Mutation + let mut Compatibility
cat << 'EOF' > "${WORK_DIR}/t13.iz"
forge main() -> int {
    let mut b = Box { items: [10, 20, 30] }
    b.items[0] *= 3
    b.items[1] = 99
    b.items[2] += 12
    println_int(b.items[0])
    println_int(b.items[1])
    println_int(b.items[2])
    give 0
}
EOF
run_case t13 "Chained .field[idx] Mutation + let mut" "30 99 42" "${WORK_DIR}/t13.iz"

# 14: Nested for/match/break/continue + Short-Circuit Side-Effect Suppression
cat << 'EOF' > "${WORK_DIR}/t14.iz"
forge bump(box: int) -> int {
    box.count += 1
    give 1
}
forge main() -> int {
    let ~acc = 0
    for i in 0..4 {
        for j in 0..5 {
            given j == 2 { continue }
            given j == 4 { break }
            match i {
                0 => { acc += j },
                1 => { acc += j * 10 },
                _ => { acc += 1 },
            }
        }
    }
    let st = State { count: 0 }
    let a = 0 && bump(st)
    let b = 1 || bump(st)
    let c = 1 && bump(st)
    println_int(acc)
    println_int(a)
    println_int(b)
    println_int(c)
    println_int(st.count)
    give 0
}
EOF
run_case t14 "Nested Control Flow + Short-Circuit Side Effects" "50 0 1 1 1" "${WORK_DIR}/t14.iz"


# 15: 64-bit Decimal, Underscore-Separated, Hex (0x), and Binary (0b) Literals
cat << 'EOF' > "${WORK_DIR}/t15.iz"
forge main() -> int {
    let big = 9_223_372_036_854_775_807
    let ten_b = 10_000_000_000
    let neg_big = -10_000_000_000
    let prod = 1_000_000_000 * 1_000_000_000
    let h1 = 0xFF
    let h2 = 0x1_0000
    let b1 = 0b1010_0101
    println_int(big)
    println_int(ten_b + neg_big)
    println_int(prod)
    println_int(h1 + h2 + b1)
    give 0
}
EOF
run_case t15 "64-bit Decimal, Hex, Binary & Underscore Literals" "9223372036854775807 0 1000000000000000000 65956" "${WORK_DIR}/t15.iz"

# 16: Multi-File 64-bit Literal Global Isolation (@.i64.<pos + str_base>)
cat << 'EOF' > "${WORK_DIR}/t16_mod.iz"
forge mod_big() -> int {
    give 5_000_000_000_000
}
EOF
cat << 'EOF' > "${WORK_DIR}/t16_main.iz"
forge main() -> int {
    let a = 3_000_000_000_000
    println_int(a + mod_big())
    give 0
}
EOF
run_case t16 "Multi-File 64-bit Literal Global Isolation" "8000000000000" "${WORK_DIR}/t16_main.iz" "${WORK_DIR}/t16_mod.iz"

# 17: Lexical zone blocks, eprintln, and zero-cost Witness<T> erasure
cat << 'EOF' > "${WORK_DIR}/t17.iz"
draw std/io
shape VerifiedGate {}
@proof forge mint_gate() -> Witness<VerifiedGate> {
    Witness::<VerifiedGate>::new()
}
forge run_gate(x: int, _w: Witness<VerifiedGate>) -> int {
    let ~acc = x
    zone inner_scope {
        acc += 25
        given acc >= 100 {
            eprintln("gate-ok")
        }
    }
    give acc
}
forge main() -> int {
    let w = mint_gate()
    println_int(run_gate(75, w))
    give 0
}
EOF
run_case t17 "Zone Blocks + eprintln + Zero-Cost Witness Erasure" "100" "${WORK_DIR}/t17.iz"
if [[ "$(tr -d '\r\n' < "${WORK_DIR}/t17_run.err")" != "gate-ok" ]]; then
    echo "[FAIL] t17 stderr mismatch: expected 'gate-ok', got '$(cat "${WORK_DIR}/t17_run.err")'" >&2
    exit 1
fi

# 18: Direct Stage-3 compilation of hand-crafted sample_applications/100_stage3_selfhost_crc_fib_verify.iz
run_case t18 "Stage-3 Sample Corpus (100_stage3_selfhost_crc_fib_verify.iz)" "100: Stage-3 Self-Hosted Verification (Fib + GCD + Checksum + Witness) fib(20): 6765 gcd(1071, 462): 21 checksum(32): 515598 invariants passed (of 3): 3" "${ROOT_DIR}/sample_applications/100_stage3_selfhost_crc_fib_verify.iz"

# 19: IEP-007 flow forge + tide expression + structured concurrency zone block
cat << 'EOF' > "${WORK_DIR}/t19.iz"
draw std/io
flow forge compute_async(a: int, b: int) -> int {
    let ~acc = 0
    zone async_batch {
        acc = a + b
    }
    give acc
}
flow forge main() -> int {
    let r = tide compute_async(29, 13)
    println_int(r)
    give 0
}
EOF
run_case t19 "IEP-007 flow forge + tide + structured zone" "42" "${WORK_DIR}/t19.iz"

# 20: Inline print() + print_int() without trailing newlines
cat << 'EOF' > "${WORK_DIR}/t20.iz"
forge main() -> int {
    print("sum=")
    print_int(19 + 23)
    println(" ok")
    give 0
}
EOF
run_case t20 "Stage-3 print() + print_int() inline formatting" "sum=42 ok" "${WORK_DIR}/t20.iz" 


# 21: Stage-3 str_concat(), print_f64(), i64_abs(), i64_min(), i64_max()
cat << 'EOF' > "${WORK_DIR}/t21.iz"
forge main() -> int {
    let s = str_concat("izel-", "v0.8.0")
    print(s)
    print(" len=")
    print_int(str_len(s))
    print(" f=")
    let x = f64_div(to_f64(7), to_f64(2))
    print_f64(x)
    print(" abs=")
    print_int(i64_abs(-42))
    print(" min=")
    print_int(i64_min(9, -3))
    print(" max=")
    println_int(i64_max(9, -3))
    give 0
}
EOF
run_case t21 "Stage-3 str_concat + print_f64 + i64_abs/min/max" "izel-v0.8.0 len=11 f=3.500000 abs=42 min=-3 max=9" "${WORK_DIR}/t21.iz"

# 22: Stage-3 str_starts_with(), str_ends_with(), i64_clamp()
cat << 'EOF' > "${WORK_DIR}/t22.iz"
forge main() -> int {
    print_int(str_starts_with("izel-v0.9.0", "izel-"))
    print(" ")
    print_int(str_starts_with("izel", "izel-long"))
    print(" ")
    print_int(str_ends_with("izel-v0.9.0", "0.9.0"))
    print(" ")
    print_int(str_ends_with("izel-v0.9.0", "nope"))
    print(" ")
    print_int(i64_clamp(-5, 0, 10))
    print(" ")
    print_int(i64_clamp(42, 0, 10))
    print(" ")
    println_int(i64_clamp(7, 0, 10))
    give 0
}
EOF
run_case t22 "Stage-3 str_starts_with + str_ends_with + i64_clamp" "1 0 1 0 0 10 7" "${WORK_DIR}/t22.iz"

# 23: Stage-3 i64_pow(), i64_gcd(), f64_abs()
cat << 'EOF' > "${WORK_DIR}/t23.iz"
forge main() -> int {
    print_int(i64_pow(2, 10))
    print(" ")
    print_int(i64_pow(5, 0))
    print(" ")
    print_int(i64_gcd(48, 18))
    print(" ")
    print_f64(f64_abs(f64_sub(to_f64(1), to_f64(5))))
    give 0
}
EOF
run_case t23 "Stage-3 i64_pow + i64_gcd + f64_abs" "1024 1 6 4.000000" "${WORK_DIR}/t23.iz"

# 24: Stage-3 i64_popcount(), i64_clz(), i64_ctz(), i64_lcm()
cat << 'EOF' > "${WORK_DIR}/t24.iz"
forge main() -> int {
    print_int(i64_popcount(255))
    print(" ")
    print_int(i64_clz(1))
    print(" ")
    print_int(i64_ctz(40))
    print(" ")
    print_int(i64_lcm(12, 18))
    print(" ")
    println_int(i64_lcm(0, 7))
    give 0
}
EOF
run_case t24 "Stage-3 i64_popcount + i64_clz + i64_ctz + i64_lcm" "8 63 3 36 0" "${WORK_DIR}/t24.iz"

# 25: Stage-3 str_contains(), str_index_of(), str_utf8_len()
cat << 'EOF' > "${WORK_DIR}/t25.iz"
forge main() -> int {
    print_int(str_contains("izel-v0.15.0", "0.15"))
    print(" ")
    print_int(str_contains("izel-v0.15.0", "nope"))
    print(" ")
    print_int(str_index_of("izel-v0.15.0", "v0"))
    print(" ")
    print_int(str_index_of("izel-v0.15.0", "zzz"))
    print(" ")
    println_int(str_utf8_len("izel"))
    give 0
}
EOF
run_case t25 "Stage-3 str_contains + str_index_of + str_utf8_len" "1 0 5 -1 4" "${WORK_DIR}/t25.iz"

# 26: Stage-3 vec_new(), vec_push(), vec_get(), vec_len(), vec_pop(), vec_free()
cat << 'EOF' > "${WORK_DIR}/t26.iz"
forge main() -> int {
    let v = vec_new(4)
    vec_push(v, 11)
    vec_push(v, 22)
    vec_push(v, 33)
    print_int(vec_len(v))
    print(" ")
    print_int(vec_get(v, 1))
    print(" ")
    print_int(vec_pop(v))
    print(" ")
    println_int(vec_len(v))
    vec_free(v)
    give 0
}
EOF
run_case t26 "Stage-3 runtime Vec (new/push/get/len/pop/free)" "3 22 33 2" "${WORK_DIR}/t26.iz"

# 27: Stage-3 i64_rotl/rotr/bswap + zero-alloc tagged sum-type dispatch
cat << 'EOF' > "${WORK_DIR}/t27.iz"
forge decode_tag(v: int) -> int {
    let t = tag_of(v)
    let p = tag_payload(v)
    given t == 1 { give p * 2 }
    given t == 2 { give p + 100 }
    give -1
}

forge main() -> int {
    let a = tag_pack(1, 21)
    let b = tag_pack(2, -7)
    print_int(decode_tag(a))
    print(" ")
    print_int(decode_tag(b))
    print(" ")
    print_int(i64_rotl(1, 4))
    print(" ")
    print_int(i64_rotr(16, 4))
    print(" ")
    println_int(i64_bswap(i64_bswap(123456789)))
    give 0
}
EOF
run_case t27 "Stage-3 tagged sum-type pack/match + i64_rotl/rotr/bswap" "42 93 16 1 123456789" "${WORK_DIR}/t27.iz"


# 28: Stage-3 fnv1a_32_str(), djb2_str(), hash_combine()
cat << 'EOF' > "${WORK_DIR}/t28.iz"
forge main() -> int {
    print_int(fnv1a_32_str("izel"))
    print(" ")
    print_int(djb2_str("izel"))
    print(" ")
    println_int(hash_combine(123, 456))
    give 0
}
EOF
run_case t28 "Stage-3 fnv1a_32_str + djb2_str + hash_combine" "2429893139 2090383289 2654444068" "${WORK_DIR}/t28.iz"

# 29: Stage-3 path_basename_offset() + path_ext_offset() (incl. trailing sep, root, ..)
cat << 'EOF' > "${WORK_DIR}/t29.iz"
forge main() -> int {
    print_int(path_basename_offset("/usr/local/bin/izelc"))
    print(" ")
    print_int(path_basename_offset("/a/b/"))
    print(" ")
    print_int(path_basename_offset("/"))
    print(" ")
    print_int(path_basename_offset("main.iz"))
    print(" ")
    print_int(path_ext_offset("/a/b/file.tar.gz"))
    print(" ")
    print_int(path_ext_offset("/a/b.txt/"))
    print(" ")
    print_int(path_ext_offset("/a/b/.gitignore"))
    print(" ")
    print_int(path_ext_offset(".."))
    print(" ")
    println_int(path_ext_offset("Makefile"))
    give 0
}
EOF
run_case t29 "Stage-3 path_basename_offset + path_ext_offset" "15 3 0 0 13 4 -1 -1 -1" "${WORK_DIR}/t29.iz"

# 30: Stage-3 env_has() (incl. empty and '=' guard)
cat << 'EOF' > "${WORK_DIR}/t30.iz"
forge main() -> int {
    print_int(env_has("PATH"))
    print(" ")
    print_int(env_has(""))
    print(" ")
    print_int(env_has("A=B"))
    print(" ")
    println_int(env_has("IZEL_DEFINITELY_UNSET_STAGE3_VAR_999"))
    give 0
}
EOF
run_case t30 "Stage-3 env_has" "1 0 0 0" "${WORK_DIR}/t30.iz"

# 31: Stage-3 time_mono_ns() monotonic clock
cat << 'EOF' > "${WORK_DIR}/t31.iz"
forge main() -> int {
    let t0 = time_mono_ns()
    let t1 = time_mono_ns()
    let ok0 = 0
    given t0 > 0 { ok0 = 1 }
    let ok1 = 0
    given t1 >= t0 { ok1 = 1 }
    print_int(ok0)
    print(" ")
    println_int(ok1)
    give 0
}
EOF
run_case t31 "Stage-3 time_mono_ns" "1 1" "${WORK_DIR}/t31.iz"

# 32: Stage-3 rand_xorshift64() deterministic xorshift64* (including 0-seed guard)
cat << 'EOF' > "${WORK_DIR}/t32.iz"
forge main() -> int {
    let a = rand_xorshift64(42)
    let b = rand_xorshift64(42)
    let c = rand_xorshift64(0)
    let same = 0
    given a == b { same = 1 }
    let nz = 0
    given c != 0 { nz = 1 }
    let diff = 0
    given a != c { diff = 1 }
    print_int(same)
    print(" ")
    print_int(nz)
    print(" ")
    println_int(diff)
    give 0
}
EOF
run_case t32 "Stage-3 rand_xorshift64" "1 1 1" "${WORK_DIR}/t32.iz"

# 33: Stage-3 json_is_valid() RFC 8259 validator
cat << 'EOF' > "${WORK_DIR}/t33.iz"
forge main() -> int {
    print_int(json_is_valid("{\"a\":1,\"b\":[true,false,null,\"hi\\n\\u0041\"]}"))
    print(" ")
    print_int(json_is_valid(" -12.34e+5 "))
    print(" ")
    print_int(json_is_valid("{\"bad\":}"))
    print(" ")
    print_int(json_is_valid("[1,2,]"))
    print(" ")
    println_int(json_is_valid("true false"))
    give 0
}
EOF
run_case t33 "Stage-3 json_is_valid" "1 1 0 0 0" "${WORK_DIR}/t33.iz"

# 34: Stage-3 bytes_hex_val() ASCII hex nibble decoder
cat << 'EOF' > "${WORK_DIR}/t34.iz"
forge main() -> int {
    print_int(bytes_hex_val(48))
    print(" ")
    print_int(bytes_hex_val(57))
    print(" ")
    print_int(bytes_hex_val(65))
    print(" ")
    print_int(bytes_hex_val(102))
    print(" ")
    println_int(bytes_hex_val(103))
    give 0
}
EOF
run_case t34 "Stage-3 bytes_hex_val" "0 9 10 15 -1" "${WORK_DIR}/t34.iz"

# 35: Stage-3 bytes_eq_const_time() constant-time byte comparison
cat << 'EOF' > "${WORK_DIR}/t35.iz"
forge main() -> int {
    print_int(bytes_eq_const_time("izel-v0.18", "izel-v0.18"))
    print(" ")
    print_int(bytes_eq_const_time("izel-v0.18", "izel-v0.17"))
    print(" ")
    print_int(bytes_eq_const_time("izel", "izel!"))
    print(" ")
    println_int(bytes_eq_const_time("", ""))
    give 0
}
EOF
run_case t35 "Stage-3 bytes_eq_const_time" "1 0 0 1" "${WORK_DIR}/t35.iz"

# 36: Stage-3 csv_field_count() RFC 4180 record field counter
cat << 'EOF' > "${WORK_DIR}/t36.iz"
forge main() -> int {
    print_int(csv_field_count(""))
    print(" ")
    print_int(csv_field_count("a,b,c"))
    print(" ")
    print_int(csv_field_count("1,\"Ada, \"\"Lovelace\"\"\",98,"))
    print(" ")
    print_int(csv_field_count("a,\"unterminated"))
    print(" ")
    println_int(csv_field_count("a,b\"c"))
    give 0
}
EOF
run_case t36 "Stage-3 csv_field_count" "0 3 4 -1 -1" "${WORK_DIR}/t36.iz"

# 37: Stage-3 b64_is_valid() RFC 4648 Base64 validator (incl. canonical pad-bit checks)
cat << 'EOF' > "${WORK_DIR}/t37.iz"
forge main() -> int {
    print_int(b64_is_valid(""))
    print(" ")
    print_int(b64_is_valid("SXplbA=="))
    print(" ")
    print_int(b64_is_valid("SGk="))
    print(" ")
    print_int(b64_is_valid("SGj="))
    print(" ")
    print_int(b64_is_valid("SXplbB=="))
    print(" ")
    println_int(b64_is_valid("abc"))
    give 0
}
EOF
run_case t37 "Stage-3 b64_is_valid" "1 1 1 0 0 0" "${WORK_DIR}/t37.iz"

# 38: Stage-3 b64_decoded_len() decoded byte length calculator
cat << 'EOF' > "${WORK_DIR}/t38.iz"
forge main() -> int {
    print_int(b64_decoded_len(""))
    print(" ")
    print_int(b64_decoded_len("SXplbA=="))
    print(" ")
    print_int(b64_decoded_len("SGk="))
    print(" ")
    print_int(b64_decoded_len("Y2F0"))
    print(" ")
    println_int(b64_decoded_len("SGj="))
    give 0
}
EOF
run_case t38 "Stage-3 b64_decoded_len" "0 4 2 3 -1" "${WORK_DIR}/t38.iz"

# 39: Stage-3 url_pct_is_valid() RFC 3986 percent-encoding validator
cat << 'EOF' > "${WORK_DIR}/t39.iz"
forge main() -> int {
    print_int(url_pct_is_valid("hello%20world%2F"))
    print(" ")
    print_int(url_pct_is_valid(""))
    print(" ")
    print_int(url_pct_is_valid("bad%2"))
    print(" ")
    print_int(url_pct_is_valid("bad%2G"))
    print(" ")
    println_int(url_pct_is_valid("%"))
    give 0
}
EOF
run_case t39 "Stage-3 url_pct_is_valid" "1 1 0 0 0" "${WORK_DIR}/t39.iz"


# 40: Stage-3 semver_is_valid() SemVer 2.0.0 validator
cat << 'EOF' > "${WORK_DIR}/t40.iz"
forge main() -> int {
    print_int(semver_is_valid("1.2.3"))
    print(" ")
    print_int(semver_is_valid("2.10.4-alpha.1+build.001"))
    print(" ")
    print_int(semver_is_valid("01.2.3"))
    print(" ")
    print_int(semver_is_valid("1.2.3-01"))
    print(" ")
    println_int(semver_is_valid("2147483648.0.0"))
    give 0
}
EOF
run_case t40 "Stage-3 semver_is_valid" "1 1 0 0 0" "${WORK_DIR}/t40.iz"

# 41: Stage-3 uuid_is_valid() RFC 9562 canonical UUID validator
cat << 'EOF' > "${WORK_DIR}/t41.iz"
forge main() -> int {
    print_int(uuid_is_valid("550e8400-e29b-41d4-a716-446655440000"))
    print(" ")
    print_int(uuid_is_valid("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"))
    print(" ")
    print_int(uuid_is_valid("550e8400e29b41d4a716446655440000"))
    print(" ")
    print_int(uuid_is_valid("550e8400-e29b-41d4-a716-44665544000g"))
    print(" ")
    println_int(uuid_is_valid(""))
    give 0
}
EOF
run_case t41 "Stage-3 uuid_is_valid" "1 1 0 0 0" "${WORK_DIR}/t41.iz"

# 42: Stage-3 uuid_version() UUID version nibble extractor
cat << 'EOF' > "${WORK_DIR}/t42.iz"
forge main() -> int {
    print_int(uuid_version("550e8400-e29b-41d4-a716-446655440000"))
    print(" ")
    print_int(uuid_version("018f6b1c-9c3a-7b2e-8a10-123456789abc"))
    print(" ")
    print_int(uuid_version("00000000-0000-0000-0000-000000000000"))
    print(" ")
    println_int(uuid_version("not-a-uuid"))
    give 0
}
EOF
run_case t42 "Stage-3 uuid_version" "4 7 0 -1" "${WORK_DIR}/t42.iz"

# 43: Stage-3 toml_is_valid() TOML v1.0.0 subset validator
cat << 'EOF' > "${WORK_DIR}/t43.iz"
forge main() -> int {
    print_int(toml_is_valid("[package]\nname = \"izel\"\nver = 21\nok = true\n"))
    print(" ")
    print_int(toml_is_valid("[[bin]]\na.b = 'lit'\ntags = [\n  \"x\", # comment\n  \"y\",\n]\n"))
    print(" ")
    print_int(toml_is_valid("a = 1\r\nb = 2\r\n"))
    print(" ")
    print_int(toml_is_valid("a = 1\rb = 2"))
    print(" ")
    print_int(toml_is_valid("x = 3.14\n"))
    print(" ")
    print_int(toml_is_valid("[unclosed\nk = 1\n"))
    print(" ")
    print_int(toml_is_valid("k =\n"))
    print(" ")
    println_int(toml_is_valid("not_a_pair"))
    give 0
}
EOF
run_case t43 "Stage-3 toml_is_valid" "1 1 1 0 0 0 0 0" "${WORK_DIR}/t43.iz"

# 44: Stage-3 glob_match() linear-space wildcard & character class matcher
cat << 'EOF' > "${WORK_DIR}/t44.iz"
forge main() -> int {
    print_int(glob_match("*.iz", "main.iz"))
    print(" ")
    print_int(glob_match("src/a?c/[0-9].iz", "src/abc/7.iz"))
    print(" ")
    print_int(glob_match("[!0-9]*", "izel"))
    print(" ")
    print_int(glob_match("[!0-9]*", "9izel"))
    print(" ")
    print_int(glob_match("a\\*b", "a*b"))
    print(" ")
    println_int(glob_match("[unclosed", "a"))
    give 0
}
EOF
run_case t44 "Stage-3 glob_match" "1 1 1 0 1 0" "${WORK_DIR}/t44.iz"

# 45: Stage-3 glob_has_meta() unescaped glob metacharacter detector
cat << 'EOF' > "${WORK_DIR}/t45.iz"
forge main() -> int {
    print_int(glob_has_meta("*.iz"))
    print(" ")
    print_int(glob_has_meta("a?b"))
    print(" ")
    print_int(glob_has_meta("[a-z]"))
    print(" ")
    print_int(glob_has_meta("plain.iz"))
    print(" ")
    println_int(glob_has_meta("a\\*b\\?c"))
    give 0
}
EOF
run_case t45 "Stage-3 glob_has_meta" "1 1 1 0 0" "${WORK_DIR}/t45.iz"

# 46: Stage-3 datetime_is_valid() ISO-8601 / RFC 3339 validator
cat << 'EOF' > "${WORK_DIR}/t46.iz"
forge main() -> int {
    print_int(datetime_is_valid("2026-12-18"))
    print(" ")
    print_int(datetime_is_valid("2026-12-18T10:30:45Z"))
    print(" ")
    print_int(datetime_is_valid("2024-02-29T23:59:59.123+08:00"))
    print(" ")
    print_int(datetime_is_valid("2026-02-29"))
    print(" ")
    print_int(datetime_is_valid("2026-12-18T24:00:00Z"))
    print(" ")
    println_int(datetime_is_valid("2026-12-18T10:30:45+25:00"))
    give 0
}
EOF
run_case t46 "Stage-3 datetime_is_valid" "1 1 1 0 0 0" "${WORK_DIR}/t46.iz"

# 47: Stage-3 ip_is_valid_v4() strict dotted-quad IPv4 validator
cat << 'EOF' > "${WORK_DIR}/t47.iz"
forge main() -> int {
    print_int(ip_is_valid_v4("0.0.0.0"))
    print(" ")
    print_int(ip_is_valid_v4("192.168.1.42"))
    print(" ")
    print_int(ip_is_valid_v4("256.0.0.1"))
    print(" ")
    print_int(ip_is_valid_v4("01.2.3.4"))
    print(" ")
    println_int(ip_is_valid_v4("1.2.3"))
    give 0
}
EOF
run_case t47 "Stage-3 ip_is_valid_v4" "1 1 0 0 0" "${WORK_DIR}/t47.iz"

# 48: Stage-3 ip_is_valid_v6() RFC 4291 IPv6 validator
cat << 'EOF' > "${WORK_DIR}/t48.iz"
forge main() -> int {
    print_int(ip_is_valid_v6("::1"))
    print(" ")
    print_int(ip_is_valid_v6("2001:db8::1"))
    print(" ")
    print_int(ip_is_valid_v6("::ffff:192.0.2.128"))
    print(" ")
    print_int(ip_is_valid_v6(":::"))
    print(" ")
    print_int(ip_is_valid_v6("2001::db8::1"))
    print(" ")
    println_int(ip_is_valid_v6("1:2:3:4:5:6:7:8::"))
    give 0
}
EOF
run_case t48 "Stage-3 ip_is_valid_v6" "1 1 1 0 0 0" "${WORK_DIR}/t48.iz"

# 49: Stage-3 regex_is_match() anchors, classes, escapes, and quantifiers
cat << 'EOF' > "${WORK_DIR}/t49.iz"
forge main() -> int {
    print_int(regex_is_match("^[a-z]+-[0-9]+$", "izel-230"))
    print(" ")
    print_int(regex_is_match("\\d+\\.\\d+", "ver 0.23 ok"))
    print(" ")
    print_int(regex_is_match("^foo.*bar$", "fooxxxbar"))
    print(" ")
    print_int(regex_is_match("^\\w+$", "abc_123"))
    print(" ")
    print_int(regex_is_match("^[0-9]+$", "12a4"))
    print(" ")
    println_int(regex_is_match("colou?r", "color"))
    give 0
}
EOF
run_case t49 "Stage-3 regex_is_match" "1 1 1 1 0 1" "${WORK_DIR}/t49.iz"

# 50: Stage-3 crc32_str() IEEE 802.3 CRC-32 checksum
cat << 'EOF' > "${WORK_DIR}/t50.iz"
forge main() -> int {
    print_int(crc32_str(""))
    print(" ")
    print_int(crc32_str("123456789"))
    print(" ")
    println_int(crc32_str("izel"))
    give 0
}
EOF
run_case t50 "Stage-3 crc32_str" "0 3421780262 1652701314" "${WORK_DIR}/t50.iz"

# 51: Stage-3 crypto_ct_eq() constant-time string equality
cat << 'EOF' > "${WORK_DIR}/t51.iz"
forge main() -> int {
    print_int(crypto_ct_eq("deadbeef", "deadbeef"))
    print(" ")
    print_int(crypto_ct_eq("deadbeef", "deadbeee"))
    print(" ")
    print_int(crypto_ct_eq("short", "shorter"))
    print(" ")
    println_int(crypto_ct_eq("", ""))
    give 0
}
EOF
run_case t51 "Stage-3 crypto_ct_eq" "1 0 0 1" "${WORK_DIR}/t51.iz"

# 52: Stage-3 crypto_luhn_is_valid() Luhn check-digit validator
cat << 'EOF' > "${WORK_DIR}/t52.iz"
forge main() -> int {
    print_int(crypto_luhn_is_valid("79927398713"))
    print(" ")
    print_int(crypto_luhn_is_valid("79927398714"))
    print(" ")
    print_int(crypto_luhn_is_valid("49927398716"))
    print(" ")
    println_int(crypto_luhn_is_valid("1"))
    give 0
}
EOF
run_case t52 "Stage-3 crypto_luhn_is_valid" "1 0 1 0" "${WORK_DIR}/t52.iz"


# 53: Stage-3 adler32_str() RFC 1950 Adler-32 checksum
cat << 'EOF' > "${WORK_DIR}/t53.iz"
forge main() -> int {
    print_int(adler32_str(""))
    print(" ")
    print_int(adler32_str("Wikipedia"))
    print(" ")
    println_int(adler32_str("izel"))
    give 0
}
EOF
run_case t53 "Stage-3 adler32_str" "1 300286872 72090037" "${WORK_DIR}/t53.iz"

# 54: Stage-3 fnv1a_64_str() 64-bit FNV-1a hash
cat << 'EOF' > "${WORK_DIR}/t54.iz"
forge main() -> int {
    print_int(fnv1a_64_str(""))
    print(" ")
    print_int(fnv1a_64_str("foobar"))
    print(" ")
    println_int(fnv1a_64_str("izel"))
    give 0
}
EOF
run_case t54 "Stage-3 fnv1a_64_str" "-3750763034362895579 -8821353812377114648 -6685352003969245645" "${WORK_DIR}/t54.iz"

# 55: Stage-3 proc_pid() POSIX process ID
cat << 'EOF' > "${WORK_DIR}/t55.iz"
forge main() -> int {
    let p1 = proc_pid()
    let p2 = proc_pid()
    let ok = (p1 > 0) && (p1 == p2)
    println_int(ok)
    give 0
}
EOF
run_case t55 "Stage-3 proc_pid" "1" "${WORK_DIR}/t55.iz"

# 56: Stage-3 proc_is_ok() exit status predicate
cat << 'EOF' > "${WORK_DIR}/t56.iz"
forge main() -> int {
    print_int(proc_is_ok(0))
    print(" ")
    print_int(proc_is_ok(1))
    print(" ")
    println_int(proc_is_ok(127))
    give 0
}
EOF
run_case t56 "Stage-3 proc_is_ok" "1 0 0" "${WORK_DIR}/t56.iz"


# 57: Stage-3 net_is_valid_port() port range predicate
cat << 'EOF' > "${WORK_DIR}/t57.iz"
forge main() -> int {
    print_int(net_is_valid_port(0))
    print(" ")
    print_int(net_is_valid_port(80))
    print(" ")
    print_int(net_is_valid_port(65535))
    print(" ")
    println_int(net_is_valid_port(65536))
    give 0
}
EOF
run_case t57 "Stage-3 net_is_valid_port" "0 1 1 0" "${WORK_DIR}/t57.iz"

# 58: Stage-3 fs_is_ok() filesystem status predicate
cat << 'EOF' > "${WORK_DIR}/t58.iz"
forge main() -> int {
    print_int(fs_is_ok(0))
    print(" ")
    print_int(fs_is_ok(-1))
    print(" ")
    println_int(fs_is_ok(2))
    give 0
}
EOF
run_case t58 "Stage-3 fs_is_ok" "1 0 0" "${WORK_DIR}/t58.iz"

# 59: Stage-3 sync_clamp_timeout() bounded timeout clamp (0..=60000)
cat << 'EOF' > "${WORK_DIR}/t59.iz"
forge main() -> int {
    print_int(sync_clamp_timeout(-5))
    print(" ")
    print_int(sync_clamp_timeout(250))
    print(" ")
    println_int(sync_clamp_timeout(999999))
    give 0
}
EOF
run_case t59 "Stage-3 sync_clamp_timeout" "0 250 60000" "${WORK_DIR}/t59.iz"

# 60: Stage-3 thread_clamp_iters() bounded worker iteration clamp (0..=1000000)
cat << 'EOF' > "${WORK_DIR}/t60.iz"
forge main() -> int {
    print_int(thread_clamp_iters(-10))
    print(" ")
    print_int(thread_clamp_iters(500))
    print(" ")
    println_int(thread_clamp_iters(5000000))
    give 0
}
EOF
run_case t60 "Stage-3 thread_clamp_iters" "0 500 1000000" "${WORK_DIR}/t60.iz"

echo "=== Stage-3 Self-Hosted Suite: ${PASS}/${TOTAL} PASSED ==="
