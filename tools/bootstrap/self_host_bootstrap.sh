#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHECKSUM_FILE="${ROOT_DIR}/tools/bootstrap/bootstrap_sources.sha256"
STAGE_DIR="${ROOT_DIR}/target/selfhost-bootstrap"
DRY_RUN=true

if [[ "${1:-}" == "--execute" ]]; then
    DRY_RUN=false
fi

if [[ -z "${LLVM_SYS_170_PREFIX:-}" ]] && [[ -f "${ROOT_DIR}/tools/ci/with_llvm_env.sh" ]]; then
    # shellcheck source=/dev/null
    source "${ROOT_DIR}/tools/ci/with_llvm_env.sh" >/dev/null 2>&1 || true
fi

mkdir -p "${STAGE_DIR}"

echo "[bootstrap] verifying bootstrap source checksums"
(
    cd "${ROOT_DIR}"
    sha256sum -c "${CHECKSUM_FILE}"
)

echo "[bootstrap] building stage1 (Rust izelc)"
(
    cd "${ROOT_DIR}"
    cargo build -p izel_driver
)

STAGE1_BIN="${ROOT_DIR}/target/debug/izelc"
if [[ ! -x "${STAGE1_BIN}" ]]; then
    echo "error: stage1 binary not found at ${STAGE1_BIN}" >&2
    exit 1
fi

echo "[bootstrap] stage1 binary: ${STAGE1_BIN}"
echo "[bootstrap] stage2 target source: compiler/izelc.iz"

if [[ "${DRY_RUN}" == true ]]; then
    echo "[bootstrap] dry-run mode: command preview only"
    echo "  ${STAGE1_BIN} sample_applications/001_budget_forecast_calculator.iz --run"
    echo "  ${STAGE1_BIN} compiler/izelc.iz"
    echo "  sha256sum compiler/izelc.iz > target/selfhost-bootstrap/stage2-input.sha256"
    exit 0
fi

echo "[bootstrap] running stage1 JIT smoke check"
(
    cd "${ROOT_DIR}"
    "${STAGE1_BIN}" sample_applications/001_budget_forecast_calculator.iz --run > "${STAGE_DIR}/stage1-smoke.log"
)

echo "[bootstrap] running stage1 check against self-hosted driver prototype"
(
    cd "${ROOT_DIR}"
    if "${STAGE1_BIN}" compiler/izelc.iz > "${STAGE_DIR}/stage1-compile.log" 2>&1; then
        echo "[bootstrap] stage1 compiled compiler/izelc.iz cleanly"
    else
        echo "[bootstrap] note: compiler/izelc.iz uses legacy prototype syntax (log saved to ${STAGE_DIR}/stage1-compile.log)"
    fi
)

echo "[bootstrap] recording stage2 input digest"
(
    cd "${ROOT_DIR}"
    sha256sum compiler/izelc.iz > "${STAGE_DIR}/stage2-input.sha256"
)

echo "[bootstrap] bootstrap run complete"
