#!/usr/bin/env python3
"""Unit tests for packaging/update_checksums.py."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import update_checksums as uc

PACKAGING_DIR = Path(__file__).resolve().parent


SAMPLE_SUMS = {
    "izel-macos-aarch64.tar.gz": "a" * 64,
    "izel-linux-x86_64.tar.gz": "b" * 64,
    "izel-linux-aarch64.tar.gz": "c" * 64,
    "izel-windows-x86_64.zip": "d" * 64,
}


class UpdateChecksumsTests(unittest.TestCase):
    def test_parse_sha256sums_valid_and_invalid(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "SHA256SUMS.txt"
            p.write_text(
                f"\n{SAMPLE_SUMS['izel-linux-x86_64.tar.gz']}  *izel-linux-x86_64.tar.gz\n"
                f"{SAMPLE_SUMS['izel-macos-aarch64.tar.gz']}  ./izel-macos-aarch64.tar.gz\n",
                encoding="utf-8",
            )
            self.assertEqual(
                uc.parse_sha256sums(p),
                {
                    "izel-linux-x86_64.tar.gz": "b" * 64,
                    "izel-macos-aarch64.tar.gz": "a" * 64,
                },
            )
            p.write_text("malformed\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                uc.parse_sha256sums(p)
            p.write_text("not-a-sha256  izel.tar.gz\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                uc.parse_sha256sums(p)

    def test_populate_homebrew_idempotent_and_errors(self) -> None:
        src = (PACKAGING_DIR / "homebrew/izel.rb").read_text(encoding="utf-8")
        out1 = uc.populate_homebrew(src, SAMPLE_SUMS)
        for key in ("izel-macos-aarch64.tar.gz", "izel-linux-x86_64.tar.gz", "izel-linux-aarch64.tar.gz"):
            self.assertIn(f'sha256 "{SAMPLE_SUMS[key]}"', out1)
        out2 = uc.populate_homebrew(out1, SAMPLE_SUMS)
        self.assertEqual(out1, out2)
        upper_src = out1.replace(
            f'sha256 "{SAMPLE_SUMS["izel-macos-aarch64.tar.gz"]}"',
            f'sha256 "{"A" * 64}"',
        )
        out_upper = uc.populate_homebrew(upper_src, SAMPLE_SUMS)
        self.assertEqual(out_upper, out1)
        partial_src = '  url "https://github.com/VoxDroid/izel/releases/download/v0.105.0/izel-macos-aarch64.tar.gz"\n'
        with self.assertRaises(ValueError):
            uc.populate_homebrew(partial_src, SAMPLE_SUMS)
        with self.assertRaises(ValueError):
            uc.populate_homebrew("class Izel < Formula\nend\n", SAMPLE_SUMS)
        with self.assertRaises(KeyError):
            uc.populate_homebrew(src, {})

    def test_populate_winget_idempotent_and_errors(self) -> None:
        src = (PACKAGING_DIR / "winget/VoxDroid.Izel.yaml").read_text(encoding="utf-8")
        out1 = uc.populate_winget(src, SAMPLE_SUMS)
        self.assertIn(f"InstallerSha256: {SAMPLE_SUMS['izel-windows-x86_64.zip'].upper()}", out1)
        out2 = uc.populate_winget(out1, SAMPLE_SUMS)
        self.assertEqual(out1, out2)
        with self.assertRaises(ValueError):
            uc.populate_winget("PackageIdentifier: VoxDroid.Izel\n", SAMPLE_SUMS)
        with self.assertRaises(KeyError):
            uc.populate_winget(src, {})

    def test_populate_scoop_and_cli_main(self) -> None:
        src = (PACKAGING_DIR / "scoop/izel.json").read_text(encoding="utf-8")
        out = uc.populate_scoop(src, SAMPLE_SUMS)
        self.assertEqual(json.loads(out)["architecture"]["64bit"]["hash"], "d" * 64)
        with self.assertRaises(KeyError):
            uc.populate_scoop(src, {})

        with tempfile.TemporaryDirectory() as td:
            sums_path = Path(td) / "SHA256SUMS.txt"
            out_dir = Path(td) / "out"
            sums_path.write_text(
                "\n".join(f"{digest}  {name}" for name, digest in SAMPLE_SUMS.items()) + "\n",
                encoding="utf-8",
            )
            argv = [
                "update_checksums.py",
                "--sums",
                str(sums_path),
                "--packaging-dir",
                str(PACKAGING_DIR),
                "--out-dir",
                str(out_dir),
            ]
            with mock.patch.object(sys, "argv", argv):
                self.assertEqual(uc.main(), 0)
            self.assertTrue((out_dir / "izel.rb").is_file())
            self.assertTrue((out_dir / "VoxDroid.Izel.yaml").is_file())
            self.assertTrue((out_dir / "izel.json").is_file())


    def test_cli_default_packaging_dir_from_tmp_cwd(self) -> None:
        import subprocess

        with tempfile.TemporaryDirectory() as td:
            sums_path = Path(td) / "SHA256SUMS.txt"
            out_dir = Path(td) / "out"
            sums_path.write_text(
                "\n".join(f"{digest}  {name}" for name, digest in SAMPLE_SUMS.items()) + "\n",
                encoding="utf-8",
            )
            res = subprocess.run(
                [
                    sys.executable,
                    str(PACKAGING_DIR / "update_checksums.py"),
                    "--sums",
                    str(sums_path),
                    "--out-dir",
                    str(out_dir),
                ],
                cwd=td,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 0, msg=res.stderr)
            self.assertTrue((out_dir / "izel.rb").is_file())
            self.assertTrue((out_dir / "VoxDroid.Izel.yaml").is_file())
            self.assertTrue((out_dir / "izel.json").is_file())


    def test_parse_sha256sums_duplicate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "SHA256SUMS.txt"
            p.write_text(f"{'a' * 64}  izel.tar.gz\n{'b' * 64}  izel.tar.gz\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                uc.parse_sha256sums(p)

    def test_v0940_strict_sha256_and_duplicate_assets(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "SHA256SUMS.txt"
            p.write_text(f"{'a' * 64}  extra_tok  izel.tar.gz\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                uc.parse_sha256sums(p)
        sums = {
            "izel-macos-aarch64.tar.gz": "a" * 64,
            "izel-linux-x86_64.tar.gz": "b" * 64,
            "izel-linux-aarch64.tar.gz": "c" * 64,
            "izel-windows-x86_64.zip": "d" * 64,
        }
        dup_hb = (
            '  url "https://github.com/VoxDroid/izel/releases/download/v0.105.0/izel-macos-aarch64.tar.gz"\n'
            '  url "https://github.com/VoxDroid/izel/releases/download/v0.105.0/izel-macos-aarch64.tar.gz"\n'
        )
        with self.assertRaises(ValueError):
            uc.populate_homebrew(dup_hb, sums)
        dup_wg = (
            "    InstallerUrl: https://github.com/VoxDroid/izel/releases/download/v0.105.0/izel-windows-x86_64.zip\n"
            "    InstallerUrl: https://github.com/VoxDroid/izel/releases/download/v0.105.0/izel-windows-x86_64.zip\n"
        )
        with self.assertRaises(ValueError):
            uc.populate_winget(dup_wg, sums)


if __name__ == "__main__":
    unittest.main()
