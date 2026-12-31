#!/usr/bin/env python3
"""Blood language competitor harness for Izel benchmarks.

Supports both Blood compilers if installed on the host:
  - anomalyco/blood (blood-lang.org, LLVM -O3, origin-inferred ownership + static capabilities)
  - jkindrix/blood (github.com/jkindrix/blood, LLVM 18, generational refs + algebraic effects)

When `blood` is not installed on the current host, cleanly records `not installed`
and attaches transparent published reference metadata without fabricating live timings.
"""

import os
import shutil
import subprocess
import tempfile
import time


BLOOD_WORKLOADS = {
    "fib32": (
        "2178309",
        """fn fib(n: i32) -> i32 {
    if n <= 1 { return n; }
    fib(n - 1) + fib(n - 2)
}

fn main() {
    println_int(fib(32));
}
""",
    ),
    "loop_5m": (
        "12499997500000",
        """fn main() {
    let mut acc: i64 = 0;
    let mut i: i64 = 0;
    while i < 5000000 {
        acc = acc + i;
        i = i + 1;
    }
    println_i64(acc);
}
""",
    ),
    "collatz_100k": (
        "10753840",
        """fn collatz_steps(mut n: i64) -> i64 {
    let mut steps: i64 = 0;
    while n > 1 {
        if (n & 1) == 0 {
            n = n >> 1;
        } else {
            n = 3 * n + 1;
        }
        steps = steps + 1;
    }
    steps
}

fn main() {
    let mut total: i64 = 0;
    let mut i: i64 = 1;
    while i <= 100000 {
        total = total + collatz_steps(i);
        i = i + 1;
    }
    println_i64(total);
}
""",
    ),
    "tribonacci_26": (
        "223317",
        """fn trib(n: i32) -> i32 {
    if n <= 1 { return 0; }
    if n == 2 { return 1; }
    trib(n - 1) + trib(n - 2) + trib(n - 3)
}

fn main() {
    println_int(trib(26));
}
""",
    ),
}

PUBLISHED_BLOOD_REFERENCE = {
    "anomalyco_blood": {
        "repo": "https://github.com/anomalyco/blood-benchmarks",
        "site": "https://blood-lang.org",
        "version_noted": "v0.0.17 - v0.0.28 (Dec 2026 pre-alpha)",
        "backend": "Self-hosted compiler + LLVM -O3 (--lto=thin)",
        "memory_and_effects": "Origin-inferred ownership + provide { std.mem.Arena } + static capabilities (needs/fails/provide)",
        "published_clbg_kernels_geomean_vs_clang23_o3": "0.98x",
        "published_binary_size_kib": 115,
        "published_rss_mib": 1.6,
        "published_incremental_leaf_check_ms": 77.84,
    },
    "jkindrix_blood": {
        "repo": "https://github.com/jkindrix/blood",
        "version_noted": "Pre-release research compiler (103K LOC self-hosted, 3-gen bootstrap)",
        "backend": "LLVM 18",
        "memory_and_effects": "Vale-inspired generational references + linear/affine types + Koka-style algebraic effects (setjmp/longjmp)",
    },
}


def detect_blood_compiler():
    blood_bin = os.environ.get("BLOOD_BIN") or shutil.which("blood")
    if not blood_bin:
        return None, None, None
    try:
        ver = subprocess.check_output(
            [blood_bin, "--version"], text=True, stderr=subprocess.STDOUT, timeout=10
        ).strip()
    except Exception:
        ver = "blood (unknown version)"
    flavor = "jkindrix" if "jkindrix" in ver.lower() else "anomalyco"
    return blood_bin, ver, flavor


def run_blood_challenger(results, run_timed):
    blood_bin, version, flavor = detect_blood_compiler()
    results["blood_reference"] = PUBLISHED_BLOOD_REFERENCE
    if not blood_bin:
        results["system"]["blood"] = "not installed"
        return

    results["system"]["blood"] = f"{version} ({flavor})"
    with tempfile.TemporaryDirectory(prefix="izel_blood_bench_") as tmp:
        for name, (expected, src) in BLOOD_WORKLOADS.items():
            if name not in results:
                continue
            src_path = os.path.join(tmp, f"{name}.blood")
            out_bin = os.path.join(tmp, f"{name}_blood")
            with open(src_path, "w", encoding="utf-8") as f:
                f.write(src)
            cmd = (
                [blood_bin, "build", "--release", "-o", out_bin, src_path]
                if flavor == "jkindrix"
                else [blood_bin, "build", "--release", "-O3", "-o", out_bin, src_path]
            )
            t0 = time.perf_counter()
            comp = subprocess.run(cmd, capture_output=True, text=True)
            compile_ms = round((time.perf_counter() - t0) * 1000.0, 2)
            if comp.returncode != 0 or not os.path.isfile(out_bin):
                results[name]["blood_o3"] = {
                    "status": "compile_failed",
                    "stderr": comp.stderr.strip()[:240],
                }
                continue
            try:
                entry = run_timed([out_bin], expected_stdout=expected)
                entry["compile_ms"] = compile_ms
                entry["binary_bytes"] = os.path.getsize(out_bin)
                results[name]["blood_o3"] = entry
            except Exception as exc:
                results[name]["blood_o3"] = {
                    "status": "run_failed",
                    "error": str(exc)[:240],
                }
