#!/usr/bin/env bash
# Stage-3 Pure-Izel Self-Hosted Compiler Verification Suite (10/10 End-to-End Tests)
# Compiles and executes 10 standalone programs using ONLY izelc_stage3 (no Rust compiler).
set -euo pipefail

STAGE3_BIN="${1:-/tmp/izel_stage_verify4/izelc_stage3}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WORK_DIR="${2:-/tmp/izel_stage3_suite}"
mkdir -p "${WORK_DIR}"

if [[ ! -x "${STAGE3_BIN}" ]]; then
    echo "error: Stage-3 binary not found or not executable: ${STAGE3_BIN}" >&2
    exit 1
fi

PASS=0
TOTAL=10

run_case() {
    local id="$1"
    local name="$2"
    local expected="$3"
    local src_file="$4"
    shift 4
    local ll_file="${WORK_DIR}/${id}.ll"
    local bin_file="${WORK_DIR}/${id}_bin"
    if [[ "$#" -gt 0 ]]; then
        "${STAGE3_BIN}" "${src_file}" "${ll_file}" -m "$@" -o "${bin_file}" > "${WORK_DIR}/${id}_compile.log"
    else
        "${STAGE3_BIN}" "${src_file}" "${ll_file}" "${bin_file}" > "${WORK_DIR}/${id}_compile.log"
    fi
    local actual
    actual="$("${bin_file}" | tr '\n' ' ' | sed 's/ *$//')"
    if [[ "${actual}" != "${expected}" ]]; then
        echo "[FAIL] ${id} (${name}): expected '${expected}', got '${actual}'" >&2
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
run_case t07 "Multi-File (-m/-o) + IEEE-754 f64" "5.000000 0" "${WORK_DIR}/t07_main.iz" "${WORK_DIR}/t07_mod.iz"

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
"${STAGE3_BIN}" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/izelc_stage4" > "${WORK_DIR}/t10_a.log"
"${WORK_DIR}/izelc_stage4" "${ROOT_DIR}/compiler/izelc.iz" "${WORK_DIR}/stage5_b.ll" "${WORK_DIR}/izelc_stage5" > "${WORK_DIR}/t10_b.log"
cmp "${WORK_DIR}/stage4_a.ll" "${WORK_DIR}/stage5_b.ll"
echo "[PASS] t10 — Self-Compilation Bit-for-Bit Fixed Point (Stage-4 == Stage-5)"
PASS=$((PASS + 1))

echo "=== Stage-3 Self-Hosted Suite: ${PASS}/${TOTAL} PASSED ==="
