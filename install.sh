#!/usr/bin/env bash
# Izel Programming Language one-line installer (Linux x86_64/aarch64, macOS aarch64)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/VoxDroid/izel/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/VoxDroid/izel/main/install.sh | bash -s -- --version v1.0.0

set -euo pipefail

REPO="${IZEL_REPO:-VoxDroid/izel}"
if [[ ! "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || [[ "${REPO%%/*}" == "." || "${REPO%%/*}" == ".." || "${REPO#*/}" == "." || "${REPO#*/}" == ".." ]]; then
    echo "[error] invalid IZEL_REPO value '$REPO' (expected owner/repo)" >&2
    exit 2
fi
INSTALL_DIR="${IZEL_INSTALL_DIR:-$HOME/.izel}"
VERSION=""
DRY_RUN=false
UNINSTALL=false

usage() {
    cat <<'EOF'
Izel Installer
Usage: install.sh [--version <vX.Y.Z>] [--dir <path>] [--dry-run] [--uninstall] [--help]

Options:
  --version <tag>  Install a specific release tag (default: latest GitHub release)
  --dir <path>     Install root directory (default: ~/.izel; binaries go to <dir>/bin)
  --dry-run        Print resolved platform, URL, and target paths without downloading
  --uninstall      Remove the installed Izel directory (<dir>) safely
  -h, --help       Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version)
            if [[ $# -lt 2 || -z "${2:-}" || "${2:-}" == -* ]]; then
                echo "[error] --version requires a value" >&2
                usage >&2
                exit 2
            fi
            VERSION="$2"
            shift 2
            ;;
        --dir)
            if [[ $# -lt 2 || -z "${2:-}" || "${2:-}" == -* ]]; then
                echo "[error] --dir requires a value" >&2
                usage >&2
                exit 2
            fi
            INSTALL_DIR="$2"
            shift 2
            ;;
        --dry-run)
            DRY_RUN=true
            shift
            ;;
        --uninstall)
            UNINSTALL=true
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "[error] Unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ "$UNINSTALL" == "true" ]]; then
    if [[ -z "$INSTALL_DIR" || "$INSTALL_DIR" == "/" || "$INSTALL_DIR" == "$HOME" ]]; then
        echo "[error] refusing to uninstall unsafe directory '$INSTALL_DIR'" >&2
        exit 2
    fi
    if [[ "$DRY_RUN" == "true" ]]; then
        echo "[dry-run] Would remove $INSTALL_DIR"
        exit 0
    fi
    if [[ -d "$INSTALL_DIR" ]]; then
        rm -rf "$INSTALL_DIR"
        echo "Removed Izel installation at $INSTALL_DIR"
    else
        echo "Izel installation directory not found at $INSTALL_DIR"
    fi
    exit 0
fi

detect_target() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"
    case "${os}:${arch}" in
        Linux:x86_64|Linux:amd64)   echo "linux-x86_64" ;;
        Linux:aarch64|Linux:arm64)  echo "linux-aarch64" ;;
        Darwin:arm64|Darwin:aarch64) echo "macos-aarch64" ;;
        *)
            echo "[error] Unsupported platform: ${os} ${arch}" >&2
            echo "Supported prebuilt targets: linux-x86_64, linux-aarch64, macos-aarch64, windows-x86_64 (use install.ps1)." >&2
            exit 1
            ;;
    esac
}

resolve_latest_version() {
    local api_url="https://api.github.com/repos/${REPO}/releases/latest"
    local tag
    local api_json
    api_json="$(curl -fsSL --retry 3 --retry-delay 2 -H 'Accept: application/vnd.github+json' "$api_url")"
    if command -v jq >/dev/null 2>&1; then
        tag="$(printf '%s' "$api_json" | jq -r '.tag_name // empty')"
    elif command -v python3 >/dev/null 2>&1; then
        tag="$(printf '%s' "$api_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("tag_name",""))')"
    else
        tag="$(printf '%s' "$api_json" | awk '/"tag_name"[[:space:]]*:/ { sub(/.*"tag_name"[[:space:]]*:[[:space:]]*"/, ""); sub(/".*/, ""); print; exit }')"
    fi
    if [[ -z "$tag" || ! "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]]; then
        echo "[error] Could not resolve valid release tag from ${api_url}" >&2
        exit 1
    fi
    echo "$tag"
}

if [[ -z "${INSTALL_DIR//[[:space:]]/}" ]]; then
    echo "[error] Install directory cannot be empty" >&2
    exit 2
fi
if [[ -n "$VERSION" && "$VERSION" != "latest" ]]; then
    if [[ ! "$VERSION" =~ ^[vV]?[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]]; then
        echo "[error] Invalid --version value: '${VERSION}'. Expected e.g. v1.0.0 or latest." >&2
        exit 2
    fi
    VERSION="v${VERSION#[vV]}"
fi

TARGET="$(detect_target)"
if [[ -z "$VERSION" || "$VERSION" == "latest" ]]; then
    if [[ "$DRY_RUN" == true ]]; then
        VERSION="latest"
    else
        VERSION="$(resolve_latest_version)"
    fi
fi

ARCHIVE_NAME="izel-${TARGET}.tar.gz"
if [[ "$VERSION" == "latest" ]]; then
    DOWNLOAD_URL="https://github.com/${REPO}/releases/latest/download/${ARCHIVE_NAME}"
    SUMS_URL="https://github.com/${REPO}/releases/latest/download/SHA256SUMS.txt"
else
    DOWNLOAD_URL="https://github.com/${REPO}/releases/download/${VERSION}/${ARCHIVE_NAME}"
    SUMS_URL="https://github.com/${REPO}/releases/download/${VERSION}/SHA256SUMS.txt"
fi

echo "== Izel Installer =="
echo "  Repository : ${REPO}"
echo "  Version    : ${VERSION}"
echo "  Target     : ${TARGET}"
echo "  Archive    : ${DOWNLOAD_URL}"
echo "  Install to : ${INSTALL_DIR}/bin"

if [[ "$DRY_RUN" == true ]]; then
    echo "[dry-run] Skipping download and extraction."
    exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading ${ARCHIVE_NAME}..."
curl -fsSL --retry 3 --retry-delay 2 "$DOWNLOAD_URL" -o "${TMP_DIR}/${ARCHIVE_NAME}"

# Verify SHA-256 checksum (fail-closed unless IZEL_ALLOW_UNVERIFIED=1)
if [[ "${IZEL_ALLOW_UNVERIFIED:-0}" == "1" ]]; then
    echo "  SHA-256    : skipped (IZEL_ALLOW_UNVERIFIED=1)" >&2
else
    if ! curl -fsSL --retry 3 --retry-delay 2 "$SUMS_URL" -o "${TMP_DIR}/SHA256SUMS.txt"; then
        echo "[error] Failed to download SHA256SUMS.txt from ${SUMS_URL}" >&2
        exit 1
    fi
    expected="$(awk -v target="${ARCHIVE_NAME}" '{ gsub(/\r$/, ""); if (NF != 2) next; f=$2; sub(/^\*/, "", f); if (f == target || f == "./" target) { count++; val=tolower($1) } } END { if (count == 1) print val; else if (count > 1) print "DUPLICATE" }' "${TMP_DIR}/SHA256SUMS.txt" || true)"
    if [[ "$expected" == "DUPLICATE" ]]; then
        echo "[error] Duplicate SHA-256 checksum entries found for ${ARCHIVE_NAME} in SHA256SUMS.txt" >&2
        exit 1
    fi
    if [[ -z "$expected" ]]; then
        echo "[error] No SHA-256 checksum entry found for ${ARCHIVE_NAME} in SHA256SUMS.txt" >&2
        exit 1
    fi
    if [[ ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
        echo "[error] Invalid SHA-256 digest format for ${ARCHIVE_NAME} in SHA256SUMS.txt" >&2
        exit 1
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "${TMP_DIR}/${ARCHIVE_NAME}" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
        actual="$(shasum -a 256 "${TMP_DIR}/${ARCHIVE_NAME}" | awk '{print $1}')"
    else
        echo "[error] Neither sha256sum nor shasum is installed; cannot verify archive integrity" >&2
        exit 1
    fi
    actual="$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')"
    if [[ "$actual" != "$expected" ]]; then
        echo "[error] SHA-256 mismatch for ${ARCHIVE_NAME}: expected ${expected}, got ${actual}" >&2
        exit 1
    fi
    echo "  SHA-256    : verified (${expected:0:16}...)"
fi

mkdir -p "${INSTALL_DIR}/bin"
tar -xzf "${TMP_DIR}/${ARCHIVE_NAME}" -C "${TMP_DIR}"

STAGE_DIR="${TMP_DIR}/izel-${TARGET}"
if [[ ! -d "$STAGE_DIR" ]]; then
    STAGE_DIR="$TMP_DIR"
fi

if [[ -d "${STAGE_DIR}/std" ]]; then
    rm -rf "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/std.old"
    if ! cp -R "${STAGE_DIR}/std" "${INSTALL_DIR}/std.new"; then
        rm -rf "${INSTALL_DIR}/std.new"
        echo "Error: failed to stage stdlib directory." >&2
        exit 1
    fi
fi

if [[ -d "${STAGE_DIR}/lib" ]]; then
    rm -rf "${INSTALL_DIR}/lib.new" "${INSTALL_DIR}/lib.old"
    if ! cp -R "${STAGE_DIR}/lib" "${INSTALL_DIR}/lib.new"; then
        rm -rf "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/lib.new"
        echo "Error: failed to stage runtime lib directory." >&2
        exit 1
    fi
fi

STAGED_OPT_BINS=""
for opt_bin in ld.lld ld64.lld; do
    if [[ -f "${STAGE_DIR}/bin/${opt_bin}" ]]; then
        if ! install -m 755 "${STAGE_DIR}/bin/${opt_bin}" "${INSTALL_DIR}/bin/${opt_bin}.new"; then
            rm -rf "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/lib.new" "${INSTALL_DIR}/bin/ld.lld.new" "${INSTALL_DIR}/bin/ld64.lld.new"
            echo "Error: failed to stage bundled linker '${opt_bin}'." >&2
            exit 1
        fi
        STAGED_OPT_BINS="${STAGED_OPT_BINS} ${opt_bin}"
    fi
done

for bin_name in izelc izel; do
    bin_src=""
    if [[ -f "${STAGE_DIR}/bin/${bin_name}" ]]; then
        bin_src="${STAGE_DIR}/bin/${bin_name}"
    elif [[ -f "${STAGE_DIR}/${bin_name}" ]]; then
        bin_src="${STAGE_DIR}/${bin_name}"
    else
        rm -rf "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/lib.new" "${INSTALL_DIR}/bin/izelc.new" "${INSTALL_DIR}/bin/izel.new" "${INSTALL_DIR}/bin/ld.lld.new" "${INSTALL_DIR}/bin/ld64.lld.new"
        echo "Error: expected binary '${bin_name}' not found in extracted archive." >&2
        exit 1
    fi
    if ! install -m 755 "${bin_src}" "${INSTALL_DIR}/bin/${bin_name}.new"; then
        rm -rf "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/lib.new" "${INSTALL_DIR}/bin/izelc.new" "${INSTALL_DIR}/bin/izel.new" "${INSTALL_DIR}/bin/ld.lld.new" "${INSTALL_DIR}/bin/ld64.lld.new"
        echo "Error: failed to stage binary '${bin_name}'." >&2
        exit 1
    fi
done

INSTALLED_BINS=""
SWAPPED_BINS=""
ALL_BINS="izelc izel${STAGED_OPT_BINS}"
rollback_binaries() {
    for rb in ${ALL_BINS}; do
        if [[ " ${SWAPPED_BINS} " == *" ${rb} "* ]]; then
            if [[ -f "${INSTALL_DIR}/bin/${rb}.old" ]]; then
                mv -f "${INSTALL_DIR}/bin/${rb}.old" "${INSTALL_DIR}/bin/${rb}" || echo "[warn] rollback failed restoring ${INSTALL_DIR}/bin/${rb}" >&2
            elif [[ " ${INSTALLED_BINS} " == *" ${rb} "* ]]; then
                rm -f "${INSTALL_DIR}/bin/${rb}" || echo "[warn] rollback failed removing ${INSTALL_DIR}/bin/${rb}" >&2
            fi
        else
            rm -f "${INSTALL_DIR}/bin/${rb}.old" || echo "[warn] rollback failed removing ${INSTALL_DIR}/bin/${rb}.old" >&2
        fi
        rm -f "${INSTALL_DIR}/bin/${rb}.new" || echo "[warn] rollback failed removing ${INSTALL_DIR}/bin/${rb}.new" >&2
    done
    if [[ -d "${INSTALL_DIR}/lib.old" && ! -d "${INSTALL_DIR}/lib" ]]; then
        mv "${INSTALL_DIR}/lib.old" "${INSTALL_DIR}/lib" || echo "[warn] rollback failed restoring ${INSTALL_DIR}/lib" >&2
    fi
    rm -rf "${INSTALL_DIR}/lib.new"
}

for bin_name in ${ALL_BINS}; do
    rm -f "${INSTALL_DIR}/bin/${bin_name}.old"
    if [[ -f "${INSTALL_DIR}/bin/${bin_name}" ]]; then
        if ! cp -p "${INSTALL_DIR}/bin/${bin_name}" "${INSTALL_DIR}/bin/${bin_name}.old"; then
            rollback_binaries
            rm -rf "${INSTALL_DIR}/std.new"
            echo "Error: failed to back up existing binary '${bin_name}'." >&2
            exit 1
        fi
    fi
    if ! mv -f "${INSTALL_DIR}/bin/${bin_name}.new" "${INSTALL_DIR}/bin/${bin_name}"; then
        rollback_binaries
        rm -rf "${INSTALL_DIR}/std.new"
        echo "Error: failed to atomically install binary '${bin_name}'." >&2
        exit 1
    fi
    SWAPPED_BINS="${SWAPPED_BINS} ${bin_name}"
    INSTALLED_BINS="${INSTALLED_BINS} ${bin_name}"
done

if [[ -d "${INSTALL_DIR}/lib.new" ]]; then
    if [[ -d "${INSTALL_DIR}/lib" ]]; then
        if ! mv "${INSTALL_DIR}/lib" "${INSTALL_DIR}/lib.old"; then
            rollback_binaries
            rm -rf "${INSTALL_DIR}/std.new"
            echo "Error: failed to move existing runtime lib directory." >&2
            exit 1
        fi
    fi
    if ! mv "${INSTALL_DIR}/lib.new" "${INSTALL_DIR}/lib"; then
        if [[ -d "${INSTALL_DIR}/lib.old" ]]; then
            mv "${INSTALL_DIR}/lib.old" "${INSTALL_DIR}/lib" || echo "[warn] rollback failed restoring ${INSTALL_DIR}/lib" >&2
        fi
        rollback_binaries
        rm -rf "${INSTALL_DIR}/std.new"
        echo "Error: failed to atomically install runtime lib directory." >&2
        exit 1
    fi
    rm -rf "${INSTALL_DIR}/lib.old"
fi

if [[ -d "${INSTALL_DIR}/std.new" ]]; then
    if [[ -d "${INSTALL_DIR}/std" ]]; then
        if ! mv "${INSTALL_DIR}/std" "${INSTALL_DIR}/std.old"; then
            rollback_binaries
            rm -rf "${INSTALL_DIR}/std.new"
            echo "Error: failed to move existing stdlib directory." >&2
            exit 1
        fi
    fi
    if mv "${INSTALL_DIR}/std.new" "${INSTALL_DIR}/std"; then
        rm -rf "${INSTALL_DIR}/std.old"
    else
        if [[ -d "${INSTALL_DIR}/std.old" ]]; then
            mv "${INSTALL_DIR}/std.old" "${INSTALL_DIR}/std" || echo "[warn] rollback failed restoring ${INSTALL_DIR}/std" >&2
        fi
        rollback_binaries
        rm -rf "${INSTALL_DIR}/std.new"
        echo "Error: failed to atomically swap stdlib directory." >&2
        exit 1
    fi
fi
rm -f "${INSTALL_DIR}/bin/izelc.old" "${INSTALL_DIR}/bin/izel.old" "${INSTALL_DIR}/bin/ld.lld.old" "${INSTALL_DIR}/bin/ld64.lld.old"

echo ""
echo "Installed Izel ${VERSION} to ${INSTALL_DIR}/bin"
if [[ ":${PATH}:" != *":${INSTALL_DIR}/bin:"* ]]; then
    echo "Add Izel to your PATH by appending this to your shell profile (~/.bashrc or ~/.zshrc):"
    echo "  export PATH=\"${INSTALL_DIR}/bin:\$PATH\""
fi
echo "Verify with: izelc --version && izel --version"
