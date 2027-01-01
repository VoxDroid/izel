#!/usr/bin/env python3
"""Blood language competitor harness for Izel benchmarks.

Supports both Blood compilers if installed on the host:
  - anomalyco/blood (blood-lang.org, LLVM -O3, origin-inferred ownership + static capabilities)
  - jkindrix/blood (github.com/jkindrix/blood, LLVM 18, generational refs + algebraic effects)

When `blood` is not installed on the current host, cleanly records `not installed`
and attaches transparent published reference metadata + computed footprint ratios
without fabricating live timings.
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
        "27237500",
        """fn main() {
    let mut acc: i32 = 0;
    let mut i: i32 = 0;
    while i < 5000000 {
        let step: i32 = (i * 3) + 7;
        acc = acc + step;
        if acc >= 1000000007 {
            acc = acc - 1000000007;
        }
        i = i + 1;
    }
    println_int(acc);
}
""",
    ),
    "xorshift_10m": (
        "64802528",
        """fn main() {
    let mut x: i32 = 246353424;
    let mut acc: i32 = 0;
    let mut i: i32 = 0;
    while i < 10000000 {
        x = x ^ (x << 13);
        x = x ^ ((x >> 17) & 32767);
        x = x ^ (x << 5);
        acc = (acc ^ x) & 1073741823;
        i = i + 1;
    }
    println_int(acc);
}
""",
    ),
    "collatz_100k": (
        "10753840",
        """fn collatz_len(n: i32) -> i32 {
    if n <= 1 { return 0; }
    if (n & 1) == 0 {
        return 1 + collatz_len(n >> 1);
    }
    1 + collatz_len(3 * n + 1)
}

fn main() {
    let mut total: i32 = 0;
    let mut i: i32 = 1;
    while i <= 100000 {
        total = total + collatz_len(i);
        i = i + 1;
    }
    println_int(total);
}
""",
    ),
    "tribonacci_26": (
        "2555757",
        """fn trib(n: i32) -> i32 {
    if n <= 0 { return 0; }
    if n <= 2 { return 1; }
    trib(n - 1) + trib(n - 2) + trib(n - 3)
}

fn main() {
    println_int(trib(26));
}
""",
    ),
    "fp_sqrt_10m": (
        "21081852648",
        """fn main() {
    let mut acc: f64 = 0.0;
    let mut i: i32 = 1;
    while i <= 10000000 {
        acc = acc + sqrt(i as f64);
        i = i + 1;
    }
    println_i64(acc as i64);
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


def measure_peak_rss_kib(cmd):
    """Measure isolated child peak RSS in KiB via GNU time or POSIX wait4() fallback."""
    gnu_time = shutil.which("/usr/bin/time") or shutil.which("gtime")
    if gnu_time:
        try:
            res = subprocess.run(
                [gnu_time, "-f", "%M", *cmd],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
                text=True,
                timeout=30,
            )
            if res.returncode == 0:
                for line in reversed(res.stderr.strip().splitlines()):
                    if line.strip().isdigit():
                        return int(line.strip())
        except Exception:
            pass
    if hasattr(os, "fork") and hasattr(os, "wait4"):
        try:
            pid = os.fork()
            if pid == 0:
                devnull = os.open(os.devnull, os.O_RDWR)
                os.dup2(devnull, 1)
                os.dup2(devnull, 2)
                os.close(devnull)
                os.execvp(cmd[0], cmd)
                os._exit(127)
            _, status, rusage = os.wait4(pid, 0)
            if os.WIFEXITED(status) and os.WEXITSTATUS(status) == 0:
                rss = int(rusage.ru_maxrss)
                return (rss // 1024) if os.uname().sysname == "Darwin" else rss
        except Exception:
            pass
    return None


def detect_blood_compiler():
    blood_bin = os.environ.get("BLOOD_BIN") or shutil.which("blood")
    if not blood_bin:
        return None, None, None, []
    try:
        ver = subprocess.check_output(
            [blood_bin, "--version"], text=True, stderr=subprocess.STDOUT, timeout=10
        ).strip()
    except Exception:
        ver = "blood (unknown version)"
    flavor = "jkindrix" if "jkindrix" in ver.lower() else "anomalyco"
    extra_flags = []
    try:
        help_txt = subprocess.check_output(
            [blood_bin, "build", "--help"],
            text=True,
            stderr=subprocess.STDOUT,
            timeout=10,
        )
        if "--lto" in help_txt:
            extra_flags.append("--lto=thin")
    except Exception:
        pass
    return blood_bin, ver, flavor, extra_flags


def attach_published_blood_ratios(results):
    fp = results.get("binary_footprint_fib32") or {}
    iz_strip_bytes = fp.get("izel_aot_o3_strip_bytes")
    iz_rss_kib = fp.get("izel_aot_o3_strip_peak_rss_kib")
    iz_compile_ms = fp.get("izel_aot_o3_strip_compile_ms")
    ref = PUBLISHED_BLOOD_REFERENCE["anomalyco_blood"]
    comp = {
        "blood_published_binary_size_kib": ref["published_binary_size_kib"],
        "blood_published_rss_mib": ref["published_rss_mib"],
        "blood_published_incremental_leaf_check_ms": ref["published_incremental_leaf_check_ms"],
        "blood_published_clbg_geomean_vs_clang23_o3": ref["published_clbg_kernels_geomean_vs_clang23_o3"],
    }
    if iz_strip_bytes:
        comp["izel_binary_size_kib"] = round(iz_strip_bytes / 1024.0, 2)
        comp["izel_lighter_than_blood_ratio"] = round(
            (ref["published_binary_size_kib"] * 1024.0) / iz_strip_bytes, 2
        )
    if iz_rss_kib:
        iz_rss_mib = round(iz_rss_kib / 1024.0, 2)
        comp["izel_peak_rss_mib"] = iz_rss_mib
        comp["izel_vs_blood_rss_ratio"] = round(ref["published_rss_mib"] / iz_rss_mib, 2) if iz_rss_mib > 0 else None
    if iz_compile_ms:
        comp["izel_aot_compile_ms"] = iz_compile_ms
        comp["izel_compile_vs_blood_leaf_check_ratio"] = round(
            ref["published_incremental_leaf_check_ms"] / iz_compile_ms, 2
        )
        comp["compile_metric_note"] = (
            "Izel measures full cold AOT compile+link to native binary; "
            "Blood published reference is incremental leaf type-check only."
        )
    results["blood_comparison_published_ref"] = comp


def run_blood_challenger(results, run_timed):
    blood_bin, version, flavor, extra_flags = detect_blood_compiler()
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
                else [blood_bin, "build", "--release", "-O3", *extra_flags, "-o", out_bin, src_path]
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
                rss_kib = measure_peak_rss_kib([out_bin])
                if rss_kib is not None:
                    entry["peak_rss_kib"] = rss_kib
                results[name]["blood_o3"] = entry
            except Exception as exc:
                results[name]["blood_o3"] = {
                    "status": "run_failed",
                    "error": str(exc)[:240],
                }
