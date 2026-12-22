#!/usr/bin/env bash

set -euo pipefail

if [[ "$#" -eq 0 ]]; then
    echo "usage: $0 <command> [args...]" >&2
    exit 1
fi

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

    local candidate cfg ver
    for candidate in "${candidates[@]}"; do
        cfg=""
        if [[ -n "${candidate}" && -x "${candidate}/bin/llvm-config" ]]; then
            cfg="${candidate}/bin/llvm-config"
        elif [[ -n "${candidate}" && -x "${candidate}/bin/llvm-config-17" ]]; then
            cfg="${candidate}/bin/llvm-config-17"
        fi
        if [[ -n "${cfg}" ]]; then
            ver="$("${cfg}" --version 2>/dev/null || true)"
            if [[ "${ver}" == 17.* ]]; then
                echo "${candidate}"
                return 0
            fi
        fi
    done

    return 1
}

if [[ -z "${LLVM_SYS_170_PREFIX:-}" ]]; then
    LLVM_SYS_170_PREFIX="$(detect_llvm_prefix || true)"
    if [[ -z "${LLVM_SYS_170_PREFIX}" ]]; then
        echo "Unable to locate LLVM 17. Set LLVM_SYS_170_PREFIX explicitly." >&2
        exit 1
    fi
fi

llvm_config_bin=""
if [[ -x "${LLVM_SYS_170_PREFIX}/bin/llvm-config" ]]; then
    llvm_config_bin="${LLVM_SYS_170_PREFIX}/bin/llvm-config"
elif [[ -x "${LLVM_SYS_170_PREFIX}/bin/llvm-config-17" ]]; then
    llvm_config_bin="${LLVM_SYS_170_PREFIX}/bin/llvm-config-17"
else
    echo "LLVM_SYS_170_PREFIX='${LLVM_SYS_170_PREFIX}' does not contain bin/llvm-config or bin/llvm-config-17" >&2
    exit 1
fi

llvm_ver="$("${llvm_config_bin}" --version 2>/dev/null || true)"
if [[ "$llvm_ver" != 17.* ]]; then
    echo "LLVM_SYS_170_PREFIX='${LLVM_SYS_170_PREFIX}' has LLVM version '${llvm_ver:-unknown}' (expected 17.x)" >&2
    exit 1
fi

case ":${PATH}:" in
    *":${LLVM_SYS_170_PREFIX}/bin:"*)
        ;;
    *)
        export PATH="${LLVM_SYS_170_PREFIX}/bin:${PATH}"
        ;;
esac

export LLVM_SYS_170_PREFIX
exec "$@"
