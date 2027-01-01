#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHECKSUM_FILE="${ROOT_DIR}/tools/bootstrap/bootstrap_sources.sha256"
STAGE_DIR="${ROOT_DIR}/target/selfhost-bootstrap"
DRY_RUN=true

if [[ $# -gt 1 ]]; then
    echo "usage: $0 [--execute]" >&2
    exit 2
fi
if [[ "${1:-}" == "--execute" ]]; then
    DRY_RUN=false
elif [[ -n "${1:-}" ]]; then
    echo "error: unknown flag '${1}' (expected --execute)" >&2
    exit 2
fi

if [[ "${DRY_RUN}" == false ]] && [[ -z "${LLVM_SYS_170_PREFIX:-}" ]] && [[ -x "${ROOT_DIR}/tools/ci/with_llvm_env.sh" ]]; then
    exec "${ROOT_DIR}/tools/ci/with_llvm_env.sh" "$0" "$@"
fi

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$@"
    else
        shasum -a 256 "$@"
    fi
}

sha256_check() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum -c "$1"
    else
        shasum -a 256 -c "$1"
    fi
}

echo "[bootstrap] verifying bootstrap source checksums"
(
    cd "${ROOT_DIR}"
    sha256_check "${CHECKSUM_FILE}"
)

CLANG_CANDIDATE="${IZEL_CC:-$(command -v clang-17 || command -v clang || true)}"
CLANG_BIN=""
if [[ -n "${CLANG_CANDIDATE}" ]]; then
    CLANG_BIN="$(command -v "${CLANG_CANDIDATE}" || true)"
fi

STAGE1_BIN="${ROOT_DIR}/target/release/izelc"
echo "[bootstrap] stage1 binary: ${STAGE1_BIN}"
echo "[bootstrap] stage2 target source: compiler/izelc.iz"

if [[ -n "${IZEL_CC:-}" && ( -z "${CLANG_BIN}" || ! -f "${CLANG_BIN}" || ! -x "${CLANG_BIN}" ) ]]; then
    echo "error: IZEL_CC='${IZEL_CC}' not found or not executable" >&2
    exit 1
fi

if [[ "${DRY_RUN}" == true ]]; then
    PREVIEW_CLANG="${CLANG_BIN:-clang}"
    echo "[bootstrap] dry-run mode: command preview only"
    echo "  cargo build --release -p izel_driver"
    echo "  ${STAGE1_BIN} sample_applications/001_sieve_of_eratosthenes.iz --run"
    echo "  ${STAGE1_BIN} compiler/izelc.iz -O 3 -o target/selfhost-bootstrap/izelc_stage2"
    echo "  target/selfhost-bootstrap/izelc_stage2"
    echo "  ${PREVIEW_CLANG} -O3 target/selfhost-bootstrap/stage2_emitted.ll -o target/selfhost-bootstrap/stage2_program && target/selfhost-bootstrap/stage2_program"
    echo "  target/selfhost-bootstrap/izelc_stage2 compiler/izelc.iz target/selfhost-bootstrap/stage3.ll target/selfhost-bootstrap/izelc_stage3"
    echo "  target/selfhost-bootstrap/izelc_stage3 compiler/izelc.iz target/selfhost-bootstrap/stage4.ll target/selfhost-bootstrap/izelc_stage4 && cmp target/selfhost-bootstrap/stage3.ll target/selfhost-bootstrap/stage4.ll"
    echo "  target/selfhost-bootstrap/izelc_stage4 compiler/izelc.iz target/selfhost-bootstrap/stage5.ll target/selfhost-bootstrap/izelc_stage5 && cmp target/selfhost-bootstrap/stage4.ll target/selfhost-bootstrap/stage5.ll"
    echo "  sha256sum (or shasum -a 256) compiler/izelc.iz > target/selfhost-bootstrap/stage2-input.sha256"
    exit 0
fi

if [[ -z "${CLANG_BIN}" || ! -f "${CLANG_BIN}" || ! -x "${CLANG_BIN}" ]]; then
    echo "error: clang-17 or clang not found in PATH (set IZEL_CC to override)" >&2
    exit 1
fi
if command -v realpath >/dev/null 2>&1; then
    CLANG_BIN="$(realpath "${CLANG_BIN}")"
elif command -v readlink >/dev/null 2>&1 && readlink -f "${CLANG_BIN}" >/dev/null 2>&1; then
    CLANG_BIN="$(readlink -f "${CLANG_BIN}")"
else
    CLANG_BIN="$(cd "$(dirname "${CLANG_BIN}")" && printf '%s/%s\n' "$(pwd -P)" "$(basename "${CLANG_BIN}")")"
fi

mkdir -p "${STAGE_DIR}"

CLANG_SHIM_DIR="$(mktemp -d "${TMPDIR:-/tmp}/izel-clang-shim.XXXXXX")"
trap 'rm -rf "${CLANG_SHIM_DIR}"' EXIT
ln -sf "${CLANG_BIN}" "${CLANG_SHIM_DIR}/clang"
export PATH="${CLANG_SHIM_DIR}:${PATH}"

echo "[bootstrap] building stage1 (Rust izelc --release)"
(
    cd "${ROOT_DIR}"
    cargo build --release -p izel_driver
)

if [[ ! -x "${STAGE1_BIN}" ]]; then
    echo "error: stage1 binary not found at ${STAGE1_BIN}" >&2
    exit 1
fi

BOOTSTRAP_STAGE_TIMEOUT="${BOOTSTRAP_STAGE_TIMEOUT:-180}"

run_stage() {
    local label="$1"
    local log_file="$2"
    shift 2
    local status=0
    if command -v timeout >/dev/null 2>&1; then
        timeout "${BOOTSTRAP_STAGE_TIMEOUT}" "$@" > "${log_file}" 2>&1 || status=$?
    else
        "$@" > "${log_file}" 2>&1 || status=$?
    fi
    if [[ "${status}" -eq 124 ]]; then
        echo "error: ${label} timed out after ${BOOTSTRAP_STAGE_TIMEOUT}s; last 20 lines of ${log_file}:" >&2
        tail -n 20 "${log_file}" >&2 || true
        return "${status}"
    elif [[ "${status}" -ne 0 ]]; then
        echo "error: ${label} failed (exit ${status}); last 20 lines of ${log_file}:" >&2
        tail -n 20 "${log_file}" >&2 || true
        return "${status}"
    fi
}

normalize_ws() {
    tr -d '\r' < "$1" | sed -E 's/[[:blank:]]+/ /g; s/^ //; s/ $//'
}

echo "[bootstrap] running stage1 JIT smoke check"
(
    cd "${ROOT_DIR}"
    run_stage "stage1 sieve smoke" "${STAGE_DIR}/stage1-smoke.log" "${STAGE1_BIN}" sample_applications/001_sieve_of_eratosthenes.iz --run
    awk '/^----------------------$/{f=1;next} f' "${STAGE_DIR}/stage1-smoke.log" > "${STAGE_DIR}/stage1-smoke-body.log"
    if [[ -s "${STAGE_DIR}/stage1-smoke-body.log" ]]; then
        STAGE1_SMOKE_OUT="$(normalize_ws "${STAGE_DIR}/stage1-smoke-body.log")"
    else
        STAGE1_SMOKE_OUT="$(normalize_ws "${STAGE_DIR}/stage1-smoke.log")"
    fi
    EXPECTED_SMOKE=$'001: Sieve of Eratosthenes (limit = 10000)\nprimes found: 1229\ntwin prime pairs: 205\nlargest prime gap: 36\nlargest prime <= 10000: 9973'
    if [[ "${STAGE1_SMOKE_OUT}" != "${EXPECTED_SMOKE}" ]]; then
        echo "error: stage1 sieve smoke check mismatch: got '${STAGE1_SMOKE_OUT}', expected '${EXPECTED_SMOKE}'" >&2
        exit 1
    fi
)

echo "[bootstrap] compiling compiler/izelc.iz to standalone native AOT stage2 binary"
(
    cd "${ROOT_DIR}"
    run_stage "stage1->stage2 compile" "${STAGE_DIR}/stage1-compile.log" "${STAGE1_BIN}" compiler/izelc.iz -O 3 -o "${STAGE_DIR}/izelc_stage2"
    run_stage "stage2 self-test run" "${STAGE_DIR}/stage2-run.log" "${STAGE_DIR}/izelc_stage2"
    run_stage "stage2 program link" "${STAGE_DIR}/stage2-program-link.log" "${CLANG_BIN}" -O3 "${STAGE_DIR}/stage2_emitted.ll" -o "${STAGE_DIR}/stage2_program"
    run_stage "stage2 program run" "${STAGE_DIR}/stage2-program.log" "${STAGE_DIR}/stage2_program"
    STAGE2_PROG_OUT="$(normalize_ws "${STAGE_DIR}/stage2-program.log")"
    echo "[bootstrap] stage2 emitted LLVM IR -> native executable output: ${STAGE2_PROG_OUT}"
    if [[ "${STAGE2_PROG_OUT}" != "42" ]]; then
        echo "error: stage2 program output mismatch: got '${STAGE2_PROG_OUT}', expected '42'" >&2
        exit 1
    fi

    cat << 'IZEL_LOOP_EOF' > "${STAGE_DIR}/stage2_loop_test.iz"
forge main() -> int {
    let ~total = 0
    let ~evens = 0
    let ~i = 1
    while i <= 100 {
        total += i
        given i % 2 == 0 {
            evens += i
        }
        i += 1
    }
    println_int(total)
    println_int(evens)
    give 0
}
IZEL_LOOP_EOF
    run_stage "stage2 loop compile" "${STAGE_DIR}/stage2-loop-compile.log" "${STAGE_DIR}/izelc_stage2" "${STAGE_DIR}/stage2_loop_test.iz" "${STAGE_DIR}/stage2_loop_test.ll"
    run_stage "stage2 loop link" "${STAGE_DIR}/stage2-loop-link.log" "${CLANG_BIN}" -O3 "${STAGE_DIR}/stage2_loop_test.ll" -o "${STAGE_DIR}/stage2_loop_bin"
    run_stage "stage2 loop run" "${STAGE_DIR}/stage2-loop-run.log" "${STAGE_DIR}/stage2_loop_bin"
    LOOP_OUT="$(normalize_ws "${STAGE_DIR}/stage2-loop-run.log")"
    echo "[bootstrap] stage2 loop/branch native output: ${LOOP_OUT}"
    if [[ "${LOOP_OUT}" != $'5050\n2550' ]]; then
        echo "error: stage2 loop/branch output mismatch: got '${LOOP_OUT}', expected $'5050\n2550'" >&2
        exit 1
    fi

    cat << 'IZEL_REC_EOF' > "${STAGE_DIR}/stage2_rec_test.iz"
forge fib(n: int) -> int {
    given n <= 1 {
        give n
    }
    give fib(n - 1) + fib(n - 2)
}

forge gcd(a: int, b: int) -> int {
    while b != 0 {
        let ~t = a % b
        a = b
        b = t
    }
    give a
}

forge main() -> int {
    println_int(fib(30))
    println_int(gcd(1071, 462))
    println_int((3 + 4) * (10 - 4))
    give 0
}
IZEL_REC_EOF
    run_stage "stage2 rec compile" "${STAGE_DIR}/stage2-rec-compile.log" "${STAGE_DIR}/izelc_stage2" "${STAGE_DIR}/stage2_rec_test.iz" "${STAGE_DIR}/stage2_rec_test.ll"
    run_stage "stage2 rec link" "${STAGE_DIR}/stage2-rec-link.log" "${CLANG_BIN}" -O3 "${STAGE_DIR}/stage2_rec_test.ll" -o "${STAGE_DIR}/stage2_rec_bin"
    run_stage "stage2 rec run" "${STAGE_DIR}/stage2-rec-run.log" "${STAGE_DIR}/stage2_rec_bin"
    REC_OUT="$(normalize_ws "${STAGE_DIR}/stage2-rec-run.log")"
    echo "[bootstrap] stage2 multi-func recursion output: ${REC_OUT}"
    if [[ "${REC_OUT}" != $'832040\n21\n42' ]]; then
        echo "error: stage2 multi-func recursion output mismatch: got '${REC_OUT}', expected $'832040\n21\n42'" >&2
        exit 1
    fi
)

echo "[bootstrap] stage2 -> stage3 -> stage4 -> stage5 fixed-point self-hosting verification"
(
    cd "${ROOT_DIR}"
    run_stage "stage2->stage3 compile" "${STAGE_DIR}/stage2-to-stage3.log" "${STAGE_DIR}/izelc_stage2" compiler/izelc.iz "${STAGE_DIR}/stage3.ll" "${STAGE_DIR}/izelc_stage3"
    run_stage "stage3->stage4 compile" "${STAGE_DIR}/stage3-to-stage4.log" "${STAGE_DIR}/izelc_stage3" compiler/izelc.iz "${STAGE_DIR}/stage4.ll" "${STAGE_DIR}/izelc_stage4"
    cmp "${STAGE_DIR}/stage3.ll" "${STAGE_DIR}/stage4.ll"
    run_stage "stage4->stage5 compile" "${STAGE_DIR}/stage4-to-stage5.log" "${STAGE_DIR}/izelc_stage4" compiler/izelc.iz "${STAGE_DIR}/stage5.ll" "${STAGE_DIR}/izelc_stage5"
    cmp "${STAGE_DIR}/stage4.ll" "${STAGE_DIR}/stage5.ll"
    sha256_file "${STAGE_DIR}/stage3.ll" "${STAGE_DIR}/stage4.ll" "${STAGE_DIR}/stage5.ll" | tee "${STAGE_DIR}/stage3-stage5-fixed-point.sha256"
    echo "[bootstrap] Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point verified!"
)

echo "[bootstrap] stage3 multi-file (-m) + IEEE-754 f64 codegen verification"
(
    cd "${ROOT_DIR}"
    cat << 'IZEL_F64_MOD_EOF' > "${STAGE_DIR}/stage3_math_mod.iz"
forge hypot_f64(a: int, b: int) -> int {
    let fa = to_f64(a)
    let fb = to_f64(b)
    give f64_sqrt(f64_add(f64_mul(fa, fa), f64_mul(fb, fb)))
}

forge ratio_f64(num: int, den: int) -> int {
    give f64_div(to_f64(num), to_f64(den))
}
IZEL_F64_MOD_EOF
    cat << 'IZEL_F64_MAIN_EOF' > "${STAGE_DIR}/stage3_f64_main.iz"
forge main() -> int {
    println("Stage-3 multi-file f64:")
    println_f64(hypot_f64(3, 4))
    println_f64(f64_sub(ratio_f64(355, 113), to_f64(3)))
    give 0
}
IZEL_F64_MAIN_EOF
    run_stage "stage3 f64 compile" "${STAGE_DIR}/stage3-f64-compile.log" "${STAGE_DIR}/izelc_stage3" "${STAGE_DIR}/stage3_f64_main.iz" "${STAGE_DIR}/stage3_f64.ll" -m "${STAGE_DIR}/stage3_math_mod.iz"
    run_stage "stage3 f64 link" "${STAGE_DIR}/stage3-f64-link.log" "${CLANG_BIN}" -O3 "${STAGE_DIR}/stage3_f64.ll" -o "${STAGE_DIR}/stage3_f64_bin"
    run_stage "stage3 f64 run" "${STAGE_DIR}/stage3-f64-run.log" "${STAGE_DIR}/stage3_f64_bin"
    F64_OUT="$(normalize_ws "${STAGE_DIR}/stage3-f64-run.log")"
    echo "[bootstrap] stage3 multi-file f64 output: ${F64_OUT}"
    if [[ "${F64_OUT}" != $'Stage-3 multi-file f64:\n5.000000\n0.141593' ]]; then
        echo "error: stage3 multi-file f64 output mismatch: got '${F64_OUT}', expected $'Stage-3 multi-file f64:\n5.000000\n0.141593'" >&2
        exit 1
    fi
)

echo "[bootstrap] stage3 bitwise (&, |, ^, <<, >>) + break/continue + -m/-o direct native linking verification"
(
    cd "${ROOT_DIR}"
    cat << 'IZEL_BIT_MOD_EOF' > "${STAGE_DIR}/stage3_bit_mod.iz"
forge xorshift_mix(seed: int, rounds: int) -> int {
    let ~x = seed
    let ~i = 0
    while i < 100 {
        i += 1
        given i > rounds {
            break
        }
        given i % 3 == 0 {
            continue
        }
        x = x ^ (x << 13)
        x = x ^ (x >> 7)
        x = (x ^ (x << 17)) & 2147483647
    }
    give x | 1
}
IZEL_BIT_MOD_EOF
    cat << 'IZEL_BIT_MAIN_EOF' > "${STAGE_DIR}/stage3_bit_main.iz"
forge main() -> int {
    let ~sum = 0
    let ~i = 0
    while i < 20 {
        i += 1
        given i % 2 == 0 {
            continue
        }
        given i > 10 {
            break
        }
        sum += i
    }
    println_int(sum)
    println_int(xorshift_mix(2463534242, 10))
    give 0
}
IZEL_BIT_MAIN_EOF
    run_stage "stage3 bit compile" "${STAGE_DIR}/stage3-bit-compile.log" "${STAGE_DIR}/izelc_stage3" "${STAGE_DIR}/stage3_bit_main.iz" "${STAGE_DIR}/stage3_bit.ll" -m "${STAGE_DIR}/stage3_bit_mod.iz" -o "${STAGE_DIR}/stage3_bit_bin"
    run_stage "stage3 bit run" "${STAGE_DIR}/stage3-bit-run.log" "${STAGE_DIR}/stage3_bit_bin"
    BIT_OUT="$(normalize_ws "${STAGE_DIR}/stage3-bit-run.log")"
    echo "[bootstrap] stage3 bitwise+break/continue+-m/-o output: ${BIT_OUT}"
    if [[ "${BIT_OUT}" != $'25\n1393863755' ]]; then
        echo "error: stage3 bitwise output mismatch: got '${BIT_OUT}', expected $'25\n1393863755'" >&2
        exit 1
    fi
)

echo "[bootstrap] stage3 nested shapes + chained .field reads + mutable .field assignment verification"
(
    cd "${ROOT_DIR}"
    cat << 'IZEL_SHAPE_EOF' > "${STAGE_DIR}/stage3_shapes.iz"
forge step_vec(pos: int, vel: int) -> int {
    pos.x += vel.x
    pos.y += vel.y
    give pos.x + pos.y
}

forge main() -> int {
    let p = Particle {
        pos: Vec2 { x: 10, y: 20 },
        vel: Vec2 { x: 3, y: 7 }
    }
    let ~i = 0
    while i < 4 {
        let cur_pos = p.pos
        let cur_vel = p.vel
        step_vec(cur_pos, cur_vel)
        i += 1
    }
    println_int(p.pos.x)
    println_int(p.pos.y)
    println_int(p.pos.x * p.pos.y)
    give 0
}
IZEL_SHAPE_EOF
    run_stage "stage3 shapes compile" "${STAGE_DIR}/stage3-shapes-compile.log" "${STAGE_DIR}/izelc_stage3" "${STAGE_DIR}/stage3_shapes.iz" "${STAGE_DIR}/stage3_shapes.ll" "${STAGE_DIR}/stage3_shapes_bin"
    run_stage "stage3 shapes run" "${STAGE_DIR}/stage3-shapes-run.log" "${STAGE_DIR}/stage3_shapes_bin"
    SHAPES_OUT="$(normalize_ws "${STAGE_DIR}/stage3-shapes-run.log")"
    echo "[bootstrap] stage3 nested shapes output: ${SHAPES_OUT}"
    if [[ "${SHAPES_OUT}" != $'22\n48\n1056' ]]; then
        echo "error: stage3 nested shapes output mismatch: got '${SHAPES_OUT}', expected $'22\n48\n1056'" >&2
        exit 1
    fi
)

echo "[bootstrap] stage3 array literals + indexing/mutation + short-circuit &&/|| verification"
(
    cd "${ROOT_DIR}"
    cat << 'IZEL_ARR_EOF' > "${STAGE_DIR}/stage3_arrays.iz"
forge insertion_sort(arr: int, n: int) -> int {
    let ~i = 1
    while i < n {
        let key = arr[i]
        let ~j = i - 1
        while j >= 0 && arr[j] > key {
            arr[j + 1] = arr[j]
            j -= 1
        }
        arr[j + 1] = key
        i += 1
    }
    give 0
}

forge main() -> int {
    let arr = [42, 7, 19, 3, 25, 11]
    insertion_sort(arr, 6)
    arr[0] += 100
    let ~ok = 0
    given arr[0] == 103 && (arr[5] == 42 || arr[5] == 999) {
        ok = 1
    }
    println_int(arr[0])
    println_int(arr[5])
    println_int(ok)
    give 0
}
IZEL_ARR_EOF
    run_stage "stage3 arrays compile" "${STAGE_DIR}/stage3-arrays-compile.log" "${STAGE_DIR}/izelc_stage3" "${STAGE_DIR}/stage3_arrays.iz" "${STAGE_DIR}/stage3_arrays.ll" "${STAGE_DIR}/stage3_arrays_bin"
    run_stage "stage3 arrays run" "${STAGE_DIR}/stage3-arrays-run.log" "${STAGE_DIR}/stage3_arrays_bin"
    ARR_OUT="$(normalize_ws "${STAGE_DIR}/stage3-arrays-run.log")"
    echo "[bootstrap] stage3 arrays+short-circuit output: ${ARR_OUT}"
    if [[ "${ARR_OUT}" != $'103\n42\n1' ]]; then
        echo "error: stage3 arrays output mismatch: got '${ARR_OUT}', expected $'103\n42\n1'" >&2
        exit 1
    fi
)

echo "[bootstrap] recording stage2 input digest"
(
    cd "${ROOT_DIR}"
    sha256_file compiler/izelc.iz > "${STAGE_DIR}/stage2-input.sha256"
)

echo "[bootstrap] bootstrap run complete"
