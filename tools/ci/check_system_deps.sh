#!/usr/bin/env bash

set -euo pipefail

REPORT_ONLY=false
while [[ $# -gt 0 ]]; do
    case "$1" in
        --report-only)
            REPORT_ONLY=true
            shift
            ;;
        -h|--help)
            echo "Usage: $0 [--report-only]"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            echo "Usage: $0 [--report-only]" >&2
            exit 2
            ;;
    esac
done

failures=0

detect_llvm_prefix() {
    local candidates=()

    if [[ -n "${LLVM_SYS_170_PREFIX:-}" ]]; then
        candidates+=("${LLVM_SYS_170_PREFIX}")
    fi

    if command -v llvm-config >/dev/null 2>&1; then
        local llvm_bin
        llvm_bin="$(command -v llvm-config)"
        candidates+=("$(cd "$(dirname "${llvm_bin}")/.." && pwd)")
    fi

    if command -v llvm-config-17 >/dev/null 2>&1; then
        local llvm17_bin
        llvm17_bin="$(command -v llvm-config-17)"
        candidates+=("$(cd "$(dirname "${llvm17_bin}")/.." && pwd)")
    fi

    if command -v brew >/dev/null 2>&1; then
        local brew_prefix
        brew_prefix="$(brew --prefix llvm@17 2>/dev/null || true)"
        if [[ -n "${brew_prefix}" ]]; then
            candidates+=("${brew_prefix}")
        fi
    fi

    candidates+=(
        "/opt/homebrew/opt/llvm@17"
        "/usr/local/opt/llvm@17"
        "/usr/lib/llvm-17"
        "/usr/lib64/llvm17"
    )

    local candidate bin cfg ver
    for candidate in "${candidates[@]}"; do
        [[ -n "${candidate}" ]] || continue
        for bin in llvm-config llvm-config-17; do
            cfg="${candidate}/bin/${bin}"
            if [[ -x "${cfg}" ]]; then
                ver="$("${cfg}" --version 2>/dev/null || true)"
                if [[ "${ver}" == 17.* ]]; then
                    echo "${candidate}"
                    return 0
                fi
            fi
        done
    done

    return 1
}

command_available() {
    local cmd="$1"
    if [[ "${cmd}" == */* ]]; then
        [[ -x "${cmd}" ]]
        return
    fi
    command -v "${cmd}" >/dev/null 2>&1
}

version_ge() {
    local got="$1"
    local want="$2"
    if [[ "$(printf '%s\n%s\n' "$want" "$got" | sort -V | head -n1)" == "$want" ]]; then
        return 0
    fi
    return 1
}

extract_first_version() {
    local text="$1"
    (grep -Eo '[0-9]+(\.[0-9]+){1,2}' <<<"$text" || true) | head -n1
}

check_tool_version() {
    local label="$1"
    local cmd="$2"
    local min="$3"

    if ! command_available "$cmd"; then
        echo "[missing] ${label} (${cmd}) >= ${min}"
        failures=$((failures + 1))
        return
    fi

    local raw
    raw="$("$cmd" --version 2>/dev/null || "$cmd" -version 2>/dev/null || true)"
    local got
    got="$(extract_first_version "$raw")"

    if [[ -z "$got" ]]; then
        echo "[fail] ${label}: could not parse version from '$raw'"
        failures=$((failures + 1))
        return
    fi

    local major_pin="${4:-}"
    if [[ -n "$major_pin" && "${got%%.*}" != "$major_pin" ]]; then
        echo "[mismatch] ${label} ${got} (expected major ${major_pin}.x)"
        failures=$((failures + 1))
    elif version_ge "$got" "$min"; then
        echo "[ok] ${label} ${got} (>= ${min})"
    else
        echo "[low] ${label} ${got} (< ${min})"
        failures=$((failures + 1))
    fi
}

check_zlib() {
    local min="1.2"
    local got=""

    if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists zlib; then
        got="$(pkg-config --modversion zlib 2>/dev/null || true)"
    fi

    if [[ -z "$got" ]] && command -v zlib-flate >/dev/null 2>&1; then
        got="$(zlib-flate -version 2>&1 | grep -Eo '[0-9]+(\.[0-9]+){1,2}' | head -n1 || true)"
    fi

    if [[ -z "$got" ]]; then
        echo "[warn] zlib: version not detected (expected >= ${min}); install dev package if LLVM build fails"
        return
    fi

    if version_ge "$got" "$min"; then
        echo "[ok] zlib ${got} (>= ${min})"
    else
        echo "[low] zlib ${got} (< ${min})"
        failures=$((failures + 1))
    fi
}

llvm_prefix="$(detect_llvm_prefix || true)"
llvm_config_cmd="llvm-config"
lld_cmd="ld.lld"
clang_cmd="clang"

if [[ -n "${llvm_prefix}" ]]; then
    export LLVM_SYS_170_PREFIX="${llvm_prefix}"
    export PATH="${llvm_prefix}/bin:${PATH}"
    found_llvm17=false
    for bin in llvm-config-17 llvm-config; do
        if [[ -x "${llvm_prefix}/bin/${bin}" ]]; then
            ver="$("${llvm_prefix}/bin/${bin}" --version 2>/dev/null || true)"
            if [[ "${ver}" == 17.* ]]; then
                llvm_config_cmd="${llvm_prefix}/bin/${bin}"
                found_llvm17=true
                break
            elif [[ "${llvm_config_cmd}" == "llvm-config" ]]; then
                llvm_config_cmd="${llvm_prefix}/bin/${bin}"
            fi
        fi
    done
    if [[ "${found_llvm17}" == "false" ]] && command -v llvm-config-17 >/dev/null 2>&1; then
        llvm_config_cmd="llvm-config-17"
    fi
    found_lld17=false
    for bin in ld.lld-17 ld.lld lld; do
        if [[ -x "${llvm_prefix}/bin/${bin}" ]]; then
            ver="$("${llvm_prefix}/bin/${bin}" --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n1 || true)"
            if [[ "${ver}" == 17.* ]]; then
                lld_cmd="${llvm_prefix}/bin/${bin}"
                found_lld17=true
                break
            elif [[ "${lld_cmd}" == "ld.lld" ]]; then
                lld_cmd="${llvm_prefix}/bin/${bin}"
            fi
        fi
    done
    if [[ "${found_lld17}" == "false" ]] && command -v ld.lld-17 >/dev/null 2>&1; then
        lld_cmd="ld.lld-17"
    fi
    found_clang17=false
    for bin in clang-17 clang; do
        if [[ -x "${llvm_prefix}/bin/${bin}" ]]; then
            ver="$("${llvm_prefix}/bin/${bin}" --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n1 || true)"
            if [[ "${ver}" == 17.* ]]; then
                clang_cmd="${llvm_prefix}/bin/${bin}"
                found_clang17=true
                break
            elif [[ "${clang_cmd}" == "clang" ]]; then
                clang_cmd="${llvm_prefix}/bin/${bin}"
            fi
        fi
    done
    if [[ "${found_clang17}" == "false" ]] && command -v clang-17 >/dev/null 2>&1; then
        clang_cmd="clang-17"
    fi
else
    if command -v llvm-config-17 >/dev/null 2>&1; then
        llvm_config_cmd="llvm-config-17"
    fi
    if command -v ld.lld-17 >/dev/null 2>&1; then
        lld_cmd="ld.lld-17"
    fi
    if command -v clang-17 >/dev/null 2>&1; then
        clang_cmd="clang-17"
    fi
fi

echo "== Izel System Dependency Check =="
check_tool_version "LLVM" "${llvm_config_cmd}" "17.0" "17"
check_tool_version "lld" "${lld_cmd}" "17.0" "17"
check_tool_version "clang" "${clang_cmd}" "17.0" "17"
check_tool_version "cmake" "cmake" "3.20"
check_zlib

if [[ "$REPORT_ONLY" == true ]]; then
    echo "Report-only mode: skipping failure exit status."
    exit 0
fi

if [[ "$failures" -gt 0 ]]; then
    echo "Dependency check failed with ${failures} issue(s)."
    exit 1
fi

echo "All required system dependencies look good."
