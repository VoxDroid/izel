#!/usr/bin/env python3
"""Populate SHA-256 checksums into Homebrew, Winget, and Scoop packaging manifests."""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path


def parse_sha256sums(path: Path) -> dict[str, str]:
    sums: dict[str, str] = {}
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line:
            continue
        m = re.fullmatch(r"([0-9A-Fa-f]{64})[ \t]+\*?(?:\./)?([^\s]+)", line)
        if not m:
            raise ValueError(f"Malformed SHA256SUMS line: {raw!r}")
        digest, filename = m.group(1).lower(), m.group(2)
        if filename in sums:
            raise ValueError(f"Duplicate SHA256SUMS entry for {filename}")
        sums[filename] = digest
    return sums


HOMEBREW_EXPECTED_ASSETS = frozenset({
    "izel-macos-aarch64.tar.gz",
    "izel-linux-x86_64.tar.gz",
    "izel-linux-aarch64.tar.gz",
})


def populate_homebrew(src: str, sums: dict[str, str]) -> str:
    out_lines: list[str] = []
    lines = src.splitlines()
    matched_assets: set[str] = set()
    i = 0
    while i < len(lines):
        line = lines[i]
        out_lines.append(line)
        m = re.match(r'^(\s*)url\s+"https://[^"]+/([^"/]+)"\s*$', line)
        if m:
            indent, asset = m.group(1), m.group(2)
            if asset not in sums:
                raise KeyError(f"Missing SHA-256 for Homebrew asset {asset}")
            if asset in matched_assets:
                raise ValueError(f"Duplicate Homebrew url entry for asset {asset}")
            if i + 1 < len(lines) and re.match(r'^\s*sha256\s+"[0-9A-Fa-f]{64}"\s*$', lines[i + 1]):
                i += 1
            out_lines.append(f'{indent}sha256 "{sums[asset]}"')
            matched_assets.add(asset)
        i += 1
    missing = sorted(HOMEBREW_EXPECTED_ASSETS - matched_assets)
    if missing:
        raise ValueError(f"Homebrew formula missing expected url entries: {missing}")
    return "\n".join(out_lines) + "\n"


def populate_winget(src: str, sums: dict[str, str]) -> str:
    asset = "izel-windows-x86_64.zip"
    if asset not in sums:
        raise KeyError(f"Missing SHA-256 for Winget asset {asset}")
    sha_upper = sums[asset].upper()
    out_lines: list[str] = []
    lines = src.splitlines()
    matched = 0
    i = 0
    while i < len(lines):
        line = lines[i]
        out_lines.append(line)
        m = re.match(r'^(\s*)InstallerUrl:\s+\S+/' + re.escape(asset) + r'\s*$', line)
        if m:
            indent = m.group(1)
            if i + 1 < len(lines) and re.match(r'^\s*InstallerSha256:\s+[0-9A-Fa-f]{64}\s*$', lines[i + 1]):
                i += 1
            out_lines.append(f"{indent}InstallerSha256: {sha_upper}")
            matched += 1
        i += 1
    if matched != 1:
        raise ValueError(f"Expected exactly 1 Winget InstallerUrl entry for {asset}, found {matched}")
    return "\n".join(out_lines) + "\n"


def populate_scoop(src: str, sums: dict[str, str]) -> str:
    asset = "izel-windows-x86_64.zip"
    if asset not in sums:
        raise KeyError(f"Missing SHA-256 for Scoop asset {asset}")
    data = json.loads(src)
    data["architecture"]["64bit"]["hash"] = sums[asset]
    return json.dumps(data, indent=2) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sums", required=True, type=Path, help="Path to SHA256SUMS.txt")
    parser.add_argument("--packaging-dir", default=Path(__file__).resolve().parent, type=Path)
    parser.add_argument("--out-dir", required=True, type=Path)
    args = parser.parse_args()

    sums = parse_sha256sums(args.sums)
    args.out_dir.mkdir(parents=True, exist_ok=True)

    hb_in = (args.packaging_dir / "homebrew" / "izel.rb").read_text(encoding="utf-8")
    (args.out_dir / "izel.rb").write_text(populate_homebrew(hb_in, sums), encoding="utf-8")

    wg_in = (args.packaging_dir / "winget" / "VoxDroid.Izel.yaml").read_text(encoding="utf-8")
    (args.out_dir / "VoxDroid.Izel.yaml").write_text(populate_winget(wg_in, sums), encoding="utf-8")

    sc_in = (args.packaging_dir / "scoop" / "izel.json").read_text(encoding="utf-8")
    (args.out_dir / "izel.json").write_text(populate_scoop(sc_in, sums), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
