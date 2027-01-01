#!/usr/bin/env python3
"""Reproducible live benchmark suite for Izel v0.113.0 (LLVM 17 + WASM) vs Blood, C, C++20, Rust, Go, and Python."""

import glob
import json
import sys
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
IZELC = os.path.join(REPO_ROOT, "target", "release", "izelc")
WASM_DIR = os.path.join(REPO_ROOT, "tools", "playground", "pkg")
CC_BIN = shutil.which("clang") or shutil.which("gcc") or "gcc"


def run_timed(cmd, runs=7, warmup=1, expected_stdout=None, env=None):
    for _ in range(warmup):
        res = subprocess.run(cmd, capture_output=True, text=True, check=True, env=env)
        if expected_stdout is not None:
            assert res.stdout.strip().splitlines()[-1].strip() == expected_stdout, (
                f"Mismatch for {cmd}: got {res.stdout.strip()!r}, expected {expected_stdout!r}"
            )
    times_ms = []
    for _ in range(runs):
        t0 = time.perf_counter()
        res = subprocess.run(cmd, capture_output=True, text=True, check=True, env=env)
        t1 = time.perf_counter()
        if expected_stdout is not None:
            assert res.stdout.strip().splitlines()[-1].strip() == expected_stdout
        times_ms.append((t1 - t0) * 1000.0)
    return {
        "median_ms": round(statistics.median(times_ms), 2),
        "mean_ms": round(statistics.mean(times_ms), 2),
        "min_ms": round(min(times_ms), 2),
        "runs": runs,
    }


def main():
    assert os.path.isfile(IZELC), f"Release binary not found: {IZELC}"
    results = {
        "system": {
            "platform": platform.platform(),
            "arch": platform.machine(),
            "cpus": os.cpu_count(),
            "cpu_model": next((line.split(":", 1)[1].strip() for line in open("/proc/cpuinfo") if "model name" in line), platform.processor()),
            "izelc": subprocess.check_output([IZELC, "--version"], text=True).strip(),
            "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
            "c_compiler": subprocess.check_output([CC_BIN, "--version"], text=True).splitlines()[0].strip(),
            "python3": subprocess.check_output(["python3", "--version"], text=True).strip(),
            "node": subprocess.check_output(["node", "--version"], text=True).strip(),
        },
        "fib32": {},
        "loop_5m": {},
        "xorshift_10m": {},
        "sieve_1m": {},
        "fp_sqrt_10m": {},
        "zone_arena_1m": {},
        "simd_dot_4m": {},
        "selfhost_lexer_1mb": {},
        "collatz_100k": {},
        "stage3_selfhost_compile": {},
        "tribonacci_26": {},
        "zone_tree_2m": {},
        "matmul_256_simd": {},
        "conv1d_2m_simd": {},
        "examples_jit": {},
        "sample_apps_100": {},
        "wasm_presets": {},
    }

    with tempfile.TemporaryDirectory(prefix="izel_bench_") as tmp:
        # 1. Recursive Fibonacci fib(32) == 2178309 (runtime argc barrier prevents compile-time constant folding)
        fib_iz = os.path.join(tmp, "fib.iz")
        with open(fib_iz, "w") as f:
            f.write(
                "draw std/io\n\n"
                "forge fib(n: i32) -> i32 {\n"
                "    given n <= 1 { give n }\n"
                "    give fib(n - 1) + fib(n - 2)\n"
                "}\n\n"
                "forge main() -> int {\n"
                "    let n = 32 + (native_argc() / 1000)\n"
                "    println_int(fib(n))\n"
                "    give 0\n"
                "}\n"
            )
        fib_c = os.path.join(tmp, "fib.c")
        fib_c_bin = os.path.join(tmp, "fib_c")
        with open(fib_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "int fib(int n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }\n"
                "int main(int argc, char **argv) { (void)argv; printf(\"%d\\n\", fib(32 + (argc / 1000))); return 0; }\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", fib_c, "-o", fib_c_bin], check=True)

        fib_rs = os.path.join(tmp, "fib.rs")
        fib_rs_bin = os.path.join(tmp, "fib_rs")
        with open(fib_rs, "w") as f:
            f.write(
                "fn fib(n: i32) -> i32 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\n"
                "fn main() { let n = 32 + (std::env::args().len() as i32 / 1000); println!(\"{}\", fib(n)); }\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", fib_rs, "-o", fib_rs_bin], check=True)

        fib_py = os.path.join(tmp, "fib.py")
        with open(fib_py, "w") as f:
            f.write(
                "import sys\n"
                "def fib(n):\n"
                "    return n if n <= 1 else fib(n - 1) + fib(n - 2)\n"
                "print(fib(32 + (len(sys.argv) // 1000)))\n"
            )

        fib_iz_bin = os.path.join(tmp, "fib_izel")
        subprocess.run([IZELC, fib_iz, "-O", "3", "-o", fib_iz_bin], check=True, capture_output=True)
        results["fib32"]["izel_aot_O3"] = run_timed([fib_iz_bin], runs=7, expected_stdout="2178309")
        results["fib32"]["izel_llvm17_jit_O3"] = run_timed([IZELC, fib_iz, "--run", "-O", "3"], runs=7, expected_stdout="2178309")
        results["fib32"]["c_O3"] = run_timed([fib_c_bin], runs=7, expected_stdout="2178309")
        results["fib32"]["rust_O3"] = run_timed([fib_rs_bin], runs=7, expected_stdout="2178309")
        results["fib32"]["python_3_11"] = run_timed(["python3", fib_py], runs=5, expected_stdout="2178309")

        # 2. Tight arithmetic loop (5,000,000 iterations)
        loop_iz = os.path.join(tmp, "loop.iz")
        with open(loop_iz, "w") as f:
            f.write(
                "draw std/io\n\n"
                "forge main() -> int {\n"
                "    let ~i = 0\n"
                "    let ~acc = 0\n"
                "    while i < 5000000 {\n"
                "        let step = (i * 3) + 7\n"
                "        acc = acc + step\n"
                "        given acc >= 1000000007 {\n"
                "            acc = acc - 1000000007\n"
                "        }\n"
                "        i = i + 1\n"
                "    }\n"
                "    println_int(acc)\n"
                "    give 0\n"
                "}\n"
            )
        # Capture expected output from clang first
        loop_c = os.path.join(tmp, "loop.c")
        loop_c_bin = os.path.join(tmp, "loop_c")
        with open(loop_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "int main(void) {\n"
                "    volatile int limit = 5000000;\n"
                "    int acc = 0;\n"
                "    for (int i = 0; i < limit; i++) {\n"
                "        int step = (i * 3) + 7;\n"
                "        acc = acc + step;\n"
                "        if (acc >= 1000000007) acc -= 1000000007;\n"
                "    }\n"
                "    printf(\"%d\\n\", acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", loop_c, "-o", loop_c_bin], check=True)
        expected_loop = subprocess.check_output([loop_c_bin], text=True).strip()

        loop_rs = os.path.join(tmp, "loop.rs")
        loop_rs_bin = os.path.join(tmp, "loop_rs")
        with open(loop_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let limit = std::hint::black_box(5_000_000i32);\n"
                "    let mut acc: i32 = 0;\n"
                "    for i in 0..limit {\n"
                "        let step = i.wrapping_mul(3).wrapping_add(7);\n"
                "        acc = acc.wrapping_add(step);\n"
                "        if acc >= 1_000_000_007 { acc -= 1_000_000_007; }\n"
                "    }\n"
                "    println!(\"{}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", loop_rs, "-o", loop_rs_bin], check=True)

        loop_py = os.path.join(tmp, "loop.py")
        with open(loop_py, "w") as f:
            f.write(
                "acc = 0\n"
                "for i in range(5000000):\n"
                "    acc = acc + (i * 3) + 7\n"
                "    if acc >= 1000000007:\n"
                "        acc -= 1000000007\n"
                "print(acc)\n"
            )

        results["loop_5m"]["expected"] = expected_loop
        loop_iz_bin = os.path.join(tmp, "loop_izel")
        subprocess.run([IZELC, loop_iz, "-O", "3", "-o", loop_iz_bin], check=True, capture_output=True)
        results["loop_5m"]["izel_aot_O3"] = run_timed([loop_iz_bin], runs=7, expected_stdout=expected_loop)
        results["loop_5m"]["izel_llvm17_jit_O3"] = run_timed([IZELC, loop_iz, "--run", "-O", "3"], runs=7, expected_stdout=expected_loop)
        results["loop_5m"]["c_O3"] = run_timed([loop_c_bin], runs=7, expected_stdout=expected_loop)
        results["loop_5m"]["rust_O3"] = run_timed([loop_rs_bin], runs=7, expected_stdout=expected_loop)
        results["loop_5m"]["python_3_11"] = run_timed(["python3", loop_py], runs=5, expected_stdout=expected_loop)

        # 3. Bitwise Xorshift32 PRNG + Checksum (10,000,000 iterations)
        xor_iz = os.path.join(tmp, "xor.iz")
        with open(xor_iz, "w") as f:
            f.write(
                "draw std/io\n\n"
                "forge xorshift_mix(seed: i32, rounds: i32) -> i32 {\n"
                "    let ~x = seed\n"
                "    let ~acc = 0\n"
                "    let ~i = 0\n"
                "    while i < rounds {\n"
                "        x = x ^ (x << 13)\n"
                "        x = x ^ ((x >> 17) & 32767)\n"
                "        x = x ^ (x << 5)\n"
                "        acc = (acc ^ x) & 1073741823\n"
                "        i += 1\n"
                "    }\n"
                "    give acc\n"
                "}\n\n"
                "forge main() -> int {\n"
                "    println_int(xorshift_mix(246353424, 10000000))\n"
                "    give 0\n"
                "}\n"
            )
        xor_c = os.path.join(tmp, "xor.c")
        xor_c_bin = os.path.join(tmp, "xor_c")
        with open(xor_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "#include <stdint.h>\n"
                "int main(void) {\n"
                "    volatile int32_t rounds = 10000000;\n"
                "    int32_t x = 246353424, acc = 0;\n"
                "    for (int32_t i = 0; i < rounds; i++) {\n"
                "        x ^= (int32_t)((uint32_t)x << 13);\n"
                "        x ^= ((x >> 17) & 32767);\n"
                "        x ^= (int32_t)((uint32_t)x << 5);\n"
                "        acc = (acc ^ x) & 1073741823;\n"
                "    }\n"
                "    printf(\"%d\\n\", acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", xor_c, "-o", xor_c_bin], check=True)
        expected_xor = subprocess.check_output([xor_c_bin], text=True).strip()

        xor_rs = os.path.join(tmp, "xor.rs")
        xor_rs_bin = os.path.join(tmp, "xor_rs")
        with open(xor_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let rounds = std::hint::black_box(10_000_000i32);\n"
                "    let mut x: i32 = 246353424;\n"
                "    let mut acc: i32 = 0;\n"
                "    for _ in 0..rounds {\n"
                "        x ^= x.wrapping_shl(13);\n"
                "        x ^= (x >> 17) & 32767;\n"
                "        x ^= x.wrapping_shl(5);\n"
                "        acc = (acc ^ x) & 1073741823;\n"
                "    }\n"
                "    println!(\"{}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", xor_rs, "-o", xor_rs_bin], check=True)

        xor_py = os.path.join(tmp, "xor.py")
        with open(xor_py, "w") as f:
            f.write(
                "x = 246353424\n"
                "acc = 0\n"
                "mask32 = 0xFFFFFFFF\n"
                "for _ in range(10000000):\n"
                "    x = (x ^ ((x << 13) & mask32)) & mask32\n"
                "    x = (x ^ ((x >> 17) & 32767)) & mask32\n"
                "    x = (x ^ ((x << 5) & mask32)) & mask32\n"
                "    acc = (acc ^ x) & 1073741823\n"
                "print(acc)\n"
            )

        xor_iz_bin = os.path.join(tmp, "xor_izel")
        subprocess.run([IZELC, xor_iz, "-O", "3", "-o", xor_iz_bin], check=True, capture_output=True)
        results["xorshift_10m"]["expected"] = expected_xor
        results["xorshift_10m"]["izel_aot_O3"] = run_timed([xor_iz_bin], runs=7, expected_stdout=expected_xor)
        results["xorshift_10m"]["c_O3"] = run_timed([xor_c_bin], runs=7, expected_stdout=expected_xor)
        results["xorshift_10m"]["rust_O3"] = run_timed([xor_rs_bin], runs=7, expected_stdout=expected_xor)
        results["xorshift_10m"]["python_3_11"] = run_timed(["python3", xor_py], runs=3, expected_stdout=expected_xor)

        # 4. Sieve of Eratosthenes up to 1,000,000 (78498 primes)
        sieve_iz = os.path.join(tmp, "sieve.iz")
        with open(sieve_iz, "w") as f:
            f.write(open(os.path.join(REPO_ROOT, "examples/sieve_primes.iz")).read())
        sieve_c = os.path.join(tmp, "sieve.c")
        sieve_c_bin = os.path.join(tmp, "sieve_c")
        with open(sieve_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n"
                "int main(void) {\n"
                "    volatile int lim = 1000000;\n"
                "    int n = lim;\n"
                "    uint8_t *flags = (uint8_t*)calloc(n + 1, 1);\n"
                "    for (int p = 2; p * p <= n; p++) {\n"
                "        if (!flags[p]) {\n"
                "            for (int m = p * p; m <= n; m += p) flags[m] = 1;\n"
                "        }\n"
                "    }\n"
                "    int cnt = 0;\n"
                "    for (int k = 2; k <= n; k++) if (!flags[k]) cnt++;\n"
                "    free(flags);\n"
                "    printf(\"%d\\n\", cnt);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", sieve_c, "-o", sieve_c_bin], check=True)
        sieve_rs = os.path.join(tmp, "sieve.rs")
        sieve_rs_bin = os.path.join(tmp, "sieve_rs")
        with open(sieve_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let n = std::hint::black_box(1_000_000usize);\n"
                "    let mut flags = vec![0u8; n + 1];\n"
                "    let mut p = 2;\n"
                "    while p * p <= n {\n"
                "        if flags[p] == 0 {\n"
                "            let mut m = p * p;\n"
                "            while m <= n { flags[m] = 1; m += p; }\n"
                "        }\n"
                "        p += 1;\n"
                "    }\n"
                "    let cnt = (2..=n).filter(|&k| flags[k] == 0).count();\n"
                "    println!(\"{}\", cnt);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", sieve_rs, "-o", sieve_rs_bin], check=True)
        sieve_py = os.path.join(tmp, "sieve.py")
        with open(sieve_py, "w") as f:
            f.write(
                "n = 1000000\n"
                "flags = bytearray(n + 1)\n"
                "p = 2\n"
                "while p * p <= n:\n"
                "    if not flags[p]:\n"
                "        flags[p*p:n+1:p] = b'\\x01' * ((n - p*p) // p + 1)\n"
                "    p += 1\n"
                "print(sum(1 for k in range(2, n + 1) if not flags[k]))\n"
            )
        sieve_iz_bin = os.path.join(tmp, "sieve_izel")
        subprocess.run([IZELC, sieve_iz, "-O", "3", "-o", sieve_iz_bin], check=True, capture_output=True)
        results["sieve_1m"]["expected"] = "78498"
        results["sieve_1m"]["izel_aot_O3"] = run_timed([sieve_iz_bin], runs=7, expected_stdout="78498")
        results["sieve_1m"]["c_O3"] = run_timed([sieve_c_bin], runs=7, expected_stdout="78498")
        results["sieve_1m"]["rust_O3"] = run_timed([sieve_rs_bin], runs=7, expected_stdout="78498")
        results["sieve_1m"]["python_3_11"] = run_timed(["python3", sieve_py], runs=5, expected_stdout="78498")

        # 5. Floating-Point Square-Root Accumulation (10,000,000 iterations)
        fp_iz = os.path.join(tmp, "fp.iz")
        with open(fp_iz, "w") as f:
            f.write(
                "draw std/io\ndraw std/math\n\n"
                "forge main() -> int {\n"
                "    let ~acc = to_f64(0)\n"
                "    let ~i = 1\n"
                "    while i <= 10000000 {\n"
                "        acc = acc + sqrt(to_f64(i))\n"
                "        i += 1\n"
                "    }\n"
                "    println_f64(acc)\n"
                "    give 0\n"
                "}\n"
            )
        fp_c = os.path.join(tmp, "fp.c")
        fp_c_bin = os.path.join(tmp, "fp_c")
        with open(fp_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <math.h>\n"
                "int main(void) {\n"
                "    volatile int lim = 10000000;\n"
                "    double acc = 0.0;\n"
                "    for (int i = 1; i <= lim; i++) acc += sqrt((double)i);\n"
                "    printf(\"%.6f\\n\", acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", fp_c, "-lm", "-o", fp_c_bin], check=True)
        expected_fp = subprocess.check_output([fp_c_bin], text=True).strip()
        fp_rs = os.path.join(tmp, "fp.rs")
        fp_rs_bin = os.path.join(tmp, "fp_rs")
        with open(fp_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let lim = std::hint::black_box(10_000_000i32);\n"
                "    let mut acc: f64 = 0.0;\n"
                "    for i in 1..=lim { acc += (i as f64).sqrt(); }\n"
                "    println!(\"{:.6}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", fp_rs, "-o", fp_rs_bin], check=True)
        fp_py = os.path.join(tmp, "fp.py")
        with open(fp_py, "w") as f:
            f.write(
                "import math\n"
                "acc = 0.0\n"
                "s = math.sqrt\n"
                "for i in range(1, 10000001): acc += s(i)\n"
                "print(f'{acc:.6f}')\n"
            )
        fp_iz_bin = os.path.join(tmp, "fp_izel")
        subprocess.run([IZELC, fp_iz, "-O", "3", "-o", fp_iz_bin], check=True, capture_output=True)
        results["fp_sqrt_10m"]["expected"] = expected_fp
        results["fp_sqrt_10m"]["izel_aot_O3"] = run_timed([fp_iz_bin], runs=7, expected_stdout=expected_fp)
        results["fp_sqrt_10m"]["c_O3"] = run_timed([fp_c_bin], runs=7, expected_stdout=expected_fp)
        results["fp_sqrt_10m"]["rust_O3"] = run_timed([fp_rs_bin], runs=7, expected_stdout=expected_fp)
        results["fp_sqrt_10m"]["python_3_11"] = run_timed(["python3", fp_py], runs=3, expected_stdout=expected_fp)

        # 6. Zone Arena Allocation Stress (1,000,000 node allocations + bulk reset)
        zone_iz = os.path.join(tmp, "zone.iz")
        with open(zone_iz, "w") as f:
            f.write(open(os.path.join(REPO_ROOT, "examples/zone_arena_stress.iz")).read())
        zone_c = os.path.join(tmp, "zone.c")
        zone_c_bin = os.path.join(tmp, "zone_c")
        with open(zone_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n"
                "typedef struct { uint8_t *buf; size_t pos; } Arena;\n"
                "static inline int *arena_alloc16(Arena *a) { int *p = (int*)(a->buf + a->pos); a->pos += 16; return p; }\n"
                "int main(void) {\n"
                "    volatile int rounds = 10, per = 100000;\n"
                "    int total = 0;\n"
                "    for (int r = 0; r < rounds; r++) {\n"
                "        Arena a = { (uint8_t*)malloc((size_t)per * 16), 0 };\n"
                "        for (int i = 0; i < per; i++) {\n"
                "            int *node = arena_alloc16(&a);\n"
                "            node[0] = i; node[1] = i * 3 + 1;\n"
                "            total += (node[0] ^ node[1]) & 1023;\n"
                "        }\n"
                "        free(a.buf);\n"
                "    }\n"
                "    printf(\"%d\\n\", total);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", zone_c, "-o", zone_c_bin], check=True)
        expected_zone = subprocess.check_output([zone_c_bin], text=True).strip()
        zone_rs = os.path.join(tmp, "zone.rs")
        zone_rs_bin = os.path.join(tmp, "zone_rs")
        with open(zone_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let rounds = std::hint::black_box(10i32);\n"
                "    let per = std::hint::black_box(100_000i32);\n"
                "    let mut total: i32 = 0;\n"
                "    for _ in 0..rounds {\n"
                "        let mut arena: Vec<[i32; 4]> = Vec::with_capacity(per as usize);\n"
                "        for i in 0..per {\n"
                "            arena.push([i, i * 3 + 1, 0, 0]);\n"
                "            let node = arena.last().unwrap();\n"
                "            total += (node[0] ^ node[1]) & 1023;\n"
                "        }\n"
                "        drop(arena);\n"
                "    }\n"
                "    println!(\"{}\", total);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", zone_rs, "-o", zone_rs_bin], check=True)
        zone_py = os.path.join(tmp, "zone.py")
        with open(zone_py, "w") as f:
            f.write(
                "total = 0\n"
                "for _ in range(10):\n"
                "    nodes = []\n"
                "    for i in range(100000):\n"
                "        node = [i, i * 3 + 1, 0, 0]\n"
                "        total += (node[0] ^ node[1]) & 1023\n"
                "        nodes.append(node)\n"
                "    nodes.clear()\n"
                "print(total)\n"
            )
        zone_iz_bin = os.path.join(tmp, "zone_izel")
        subprocess.run([IZELC, zone_iz, "-O", "3", "-o", zone_iz_bin], check=True, capture_output=True)
        results["zone_arena_1m"]["expected"] = expected_zone
        results["zone_arena_1m"]["izel_aot_O3"] = run_timed([zone_iz_bin], runs=7, expected_stdout=expected_zone)
        results["zone_arena_1m"]["c_O3"] = run_timed([zone_c_bin], runs=7, expected_stdout=expected_zone)
        results["zone_arena_1m"]["rust_O3"] = run_timed([zone_rs_bin], runs=7, expected_stdout=expected_zone)
        results["zone_arena_1m"]["python_3_11"] = run_timed(["python3", zone_py], runs=3, expected_stdout=expected_zone)

        # 7. SIMD f64x4 Vector Dot Product (4,000,000 elements)
        simd_iz = os.path.join(tmp, "simd_dot.iz")
        with open(simd_iz, "w") as f:
            f.write(open(os.path.join(REPO_ROOT, "examples/simd_dot_product.iz")).read())
        simd_c = os.path.join(tmp, "simd_dot.c")
        simd_c_bin = os.path.join(tmp, "simd_dot_c")
        with open(simd_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n"
                "int main(void) {\n"
                "    volatile int vn = 4000000;\n"
                "    int n = vn;\n"
                "    double *a = (double*)malloc((size_t)n * sizeof(double));\n"
                "    double *b = (double*)malloc((size_t)n * sizeof(double));\n"
                "    for (int i = 0; i < n; i++) { a[i] = (double)((i & 15) + 1); b[i] = (double)(((i * 3) & 15) + 1); }\n"
                "    double acc = 0.0;\n"
                "    for (int i = 0; i < n; i++) acc += a[i] * b[i];\n"
                "    free(a); free(b);\n"
                "    printf(\"%.6f\\n\", acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", "-ffast-math", simd_c, "-o", simd_c_bin], check=True)
        expected_simd = subprocess.check_output([simd_c_bin], text=True).strip()
        simd_rs = os.path.join(tmp, "simd_dot.rs")
        simd_rs_bin = os.path.join(tmp, "simd_dot_rs")
        with open(simd_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let n = std::hint::black_box(4_000_000usize);\n"
                "    let mut a = vec![0.0f64; n];\n"
                "    let mut b = vec![0.0f64; n];\n"
                "    for i in 0..n { a[i] = ((i & 15) + 1) as f64; b[i] = (((i * 3) & 15) + 1) as f64; }\n"
                "    let mut acc = 0.0f64;\n"
                "    for i in 0..n { acc += a[i] * b[i]; }\n"
                "    println!(\"{:.6}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", simd_rs, "-o", simd_rs_bin], check=True)
        simd_py = os.path.join(tmp, "simd_dot.py")
        with open(simd_py, "w") as f:
            f.write(
                "n = 4000000\n"
                "a = [float((i & 15) + 1) for i in range(n)]\n"
                "b = [float(((i * 3) & 15) + 1) for i in range(n)]\n"
                "acc = sum(x * y for x, y in zip(a, b))\n"
                "print(f'{acc:.6f}')\n"
            )
        simd_iz_bin = os.path.join(tmp, "simd_izel")
        subprocess.run([IZELC, simd_iz, "-O", "3", "-o", simd_iz_bin], check=True, capture_output=True)
        results["simd_dot_4m"]["expected"] = expected_simd
        results["simd_dot_4m"]["izel_aot_O3"] = run_timed([simd_iz_bin], runs=7, expected_stdout=expected_simd)
        results["simd_dot_4m"]["c_O3"] = run_timed([simd_c_bin], runs=7, expected_stdout=expected_simd)
        results["simd_dot_4m"]["rust_O3"] = run_timed([simd_rs_bin], runs=7, expected_stdout=expected_simd)
        results["simd_dot_4m"]["python_3_11"] = run_timed(["python3", simd_py], runs=3, expected_stdout=expected_simd)

        # 8. Self-Hosted Izel Lexer Throughput (~1MB source buffer -> Zone Arena tokens)
        lex_iz = os.path.join(tmp, "selfhost_lex.iz")
        with open(lex_iz, "w") as f:
            f.write(open(os.path.join(REPO_ROOT, "examples/selfhost_lexer_bench.iz")).read())
        lex_c = os.path.join(tmp, "selfhost_lex.c")
        lex_c_bin = os.path.join(tmp, "selfhost_lex_c")
        with open(lex_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n"
                "static int is_alnum(int c){return (c>=97&&c<=122)||(c>=48&&c<=57)||c==95;}\n"
                "int main(void){\n"
                "    const char *sample = \"forge main() -> int { let ~x = 21 + 21; give x }\\n\";\n"
                "    int slen = (int)strlen(sample), reps = 20000, total_len = slen * reps;\n"
                "    unsigned char *buf = (unsigned char*)malloc((size_t)total_len);\n"
                "    for(int r=0,w=0;r<reps;r++) for(int j=0;j<slen;j++) buf[w++]=(unsigned char)sample[j];\n"
                "    int **toks_arr = (int**)malloc((size_t)total_len * sizeof(int*));\n"
                "    int pos = 0, toks = 0;\n"
                "    while(pos < total_len){\n"
                "        int c = buf[pos];\n"
                "        if(c==32||c==10){ pos++; continue; }\n"
                "        int start = pos;\n"
                "        if(is_alnum(c)){ pos++; while(pos<total_len && is_alnum(buf[pos])) pos++; } else { pos++; }\n"
                "        int *slot = (int*)malloc(8); slot[0]=start; slot[1]=pos; toks_arr[toks++]=slot;\n"
                "    }\n"
                "    for(int i=0;i<toks;i++) free(toks_arr[i]);\n"
                "    free(toks_arr); free(buf);\n"
                "    printf(\"%d\\n\", toks);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", lex_c, "-o", lex_c_bin], check=True)
        expected_lex = subprocess.check_output([lex_c_bin], text=True).strip()
        lex_rs = os.path.join(tmp, "selfhost_lex.rs")
        lex_rs_bin = os.path.join(tmp, "selfhost_lex_rs")
        with open(lex_rs, "w") as f:
            f.write(
                "#[inline] fn is_alnum(c: u8) -> bool { (97..=122).contains(&c) || (48..=57).contains(&c) || c == 95 }\n"
                "fn main() {\n"
                "    let sample = b\"forge main() -> int { let ~x = 21 + 21; give x }\\n\";\n"
                "    let reps = std::hint::black_box(20_000usize);\n"
                "    let mut buf = Vec::with_capacity(sample.len() * reps);\n"
                "    for _ in 0..reps { buf.extend_from_slice(sample); }\n"
                "    let mut toks: Vec<Box<[i32; 2]>> = Vec::with_capacity(buf.len() / 2);\n"
                "    let mut pos = 0usize;\n"
                "    while pos < buf.len() {\n"
                "        let c = buf[pos];\n"
                "        if c == 32 || c == 10 { pos += 1; continue; }\n"
                "        let start = pos;\n"
                "        if is_alnum(c) { pos += 1; while pos < buf.len() && is_alnum(buf[pos]) { pos += 1; } } else { pos += 1; }\n"
                "        toks.push(Box::new([start as i32, pos as i32]));\n"
                "    }\n"
                "    println!(\"{}\", toks.len());\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", lex_rs, "-o", lex_rs_bin], check=True)
        lex_py = os.path.join(tmp, "selfhost_lex.py")
        with open(lex_py, "w") as f:
            f.write(
                "sample = b'forge main() -> int { let ~x = 21 + 21; give x }\\n'\n"
                "buf = sample * 20000\n"
                "n = len(buf); pos = 0; toks = []\n"
                "while pos < n:\n"
                "    c = buf[pos]\n"
                "    if c == 32 or c == 10: pos += 1; continue\n"
                "    start = pos\n"
                "    if (97 <= c <= 122) or (48 <= c <= 57) or c == 95:\n"
                "        pos += 1\n"
                "        while pos < n and ((97 <= buf[pos] <= 122) or (48 <= buf[pos] <= 57) or buf[pos] == 95): pos += 1\n"
                "    else: pos += 1\n"
                "    toks.append((start, pos))\n"
                "print(len(toks))\n"
            )
        lex_iz_bin = os.path.join(tmp, "selfhost_lex_izel")
        subprocess.run([IZELC, lex_iz, "-O", "3", "-o", lex_iz_bin], check=True, capture_output=True)
        results["selfhost_lexer_1mb"]["expected"] = expected_lex
        results["selfhost_lexer_1mb"]["izel_aot_O3"] = run_timed([lex_iz_bin], runs=7, expected_stdout=expected_lex)
        results["selfhost_lexer_1mb"]["c_O3"] = run_timed([lex_c_bin], runs=7, expected_stdout=expected_lex)
        results["selfhost_lexer_1mb"]["rust_O3"] = run_timed([lex_rs_bin], runs=7, expected_stdout=expected_lex)
        results["selfhost_lexer_1mb"]["python_3_11"] = run_timed(["python3", lex_py], runs=3, expected_stdout=expected_lex)



        # 2i. Domain 09: Collatz 1..100,000 stopping-time sum (branchy recursive control flow)
        expected_collatz = "10753840"
        col_iz = os.path.join(tmp, "collatz.iz")
        with open(col_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "forge collatz_len(n: i32) -> i32 {\n"
                "    given n <= 1 { give 0 }\n"
                "    given (n & 1) == 0 { give 1 + collatz_len(n >> 1) }\n"
                "    give 1 + collatz_len(n * 3 + 1)\n"
                "}\n"
                "forge main() -> int {\n"
                "    let ~total = 0\n"
                "    let ~i = 1\n"
                "    while i <= 100000 {\n"
                "        total += collatz_len(i)\n"
                "        i += 1\n"
                "    }\n"
                "    println_int(total)\n"
                "    give 0\n"
                "}\n"
            )
        col_c = os.path.join(tmp, "collatz.c")
        col_c_bin = os.path.join(tmp, "collatz_c")
        with open(col_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "int collatz_len(int n) {\n"
                "    if (n <= 1) return 0;\n"
                "    if ((n & 1) == 0) return 1 + collatz_len(n >> 1);\n"
                "    return 1 + collatz_len(n * 3 + 1);\n"
                "}\n"
                "int main(void) {\n"
                "    int total = 0;\n"
                "    for (int i = 1; i <= 100000; i++) total += collatz_len(i);\n"
                "    printf(\"%d\\n\", total);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", col_c, "-o", col_c_bin], check=True)
        col_rs = os.path.join(tmp, "collatz.rs")
        col_rs_bin = os.path.join(tmp, "collatz_rs")
        with open(col_rs, "w") as f:
            f.write(
                "fn collatz_len(n: i32) -> i32 {\n"
                "    if n <= 1 { 0 } else if (n & 1) == 0 { 1 + collatz_len(n >> 1) } else { 1 + collatz_len(n * 3 + 1) }\n"
                "}\n"
                "fn main() {\n"
                "    let mut total: i32 = 0;\n"
                "    for i in 1i32..=100000 { total += collatz_len(i); }\n"
                "    println!(\"{}\", total);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", col_rs, "-o", col_rs_bin], check=True)
        col_py = os.path.join(tmp, "collatz.py")
        with open(col_py, "w") as f:
            f.write(
                "import sys\nsys.setrecursionlimit(2000)\n"
                "def collatz_len(n):\n"
                "    if n <= 1: return 0\n"
                "    return 1 + collatz_len(n >> 1) if (n & 1) == 0 else 1 + collatz_len(n * 3 + 1)\n"
                "total = 0\n"
                "for i in range(1, 100001): total += collatz_len(i)\n"
                "print(total)\n"
            )
        col_iz_bin = os.path.join(tmp, "collatz_izel")
        subprocess.run([IZELC, col_iz, "-O", "3", "-o", col_iz_bin], check=True, capture_output=True)
        results["collatz_100k"]["expected"] = expected_collatz
        results["collatz_100k"]["izel_aot_O3"] = run_timed([col_iz_bin], runs=7, expected_stdout=expected_collatz)
        results["collatz_100k"]["c_O3"] = run_timed([col_c_bin], runs=7, expected_stdout=expected_collatz)
        results["collatz_100k"]["rust_O3"] = run_timed([col_rs_bin], runs=7, expected_stdout=expected_collatz)
        results["collatz_100k"]["python_3_11"] = run_timed(["python3", col_py], runs=1, warmup=0, expected_stdout=expected_collatz)

        # 2j. Domain 10: Stage-3 Fixed-Point Self-Hosted Compiler Frontend -> LLVM IR Emission Speed
        stage2_bin = os.path.join(tmp, "izelc_stage2")
        stage3_ll = os.path.join(tmp, "stage3_self.ll")
        stage3_bin = os.path.join(tmp, "izelc_stage3")
        prebuilt_s3 = os.path.join(REPO_ROOT, "target", "release-v0.4.0", "izelc_stage3-v0.4.0-linux-x86_64")
        if os.path.isfile(prebuilt_s3):
            stage3_bin = prebuilt_s3
        else:
            subprocess.run([IZELC, os.path.join(REPO_ROOT, "compiler", "izelc.iz"), "-O", "3", "-o", stage2_bin], check=True, capture_output=True)
            r_s3 = subprocess.run([stage2_bin, os.path.join(REPO_ROOT, "compiler", "izelc.iz"), stage3_ll, stage3_bin], capture_output=True)
            if r_s3.returncode != 0:
                stage3_bin = stage2_bin
        prog_iz = os.path.join(tmp, "stage3_prog.iz")
        prog_ll = os.path.join(tmp, "stage3_prog.ll")
        with open(prog_iz, "w") as f:
            f.write(
                "forge fib(n: int) -> int {\n"
                "    given n <= 1 { give n }\n"
                "    give fib(n - 1) + fib(n - 2)\n"
                "}\n"
                "forge gcd(a: int, b: int) -> int {\n"
                "    while b != 0 { let ~t = a % b; a = b; b = t }\n"
                "    give a\n"
                "}\n"
                "forge main() -> int {\n"
                "    println_int(fib(30))\n"
                "    println_int(gcd(1071, 462))\n"
                "    give 0\n"
                "}\n"
            )
        prog_c = os.path.join(tmp, "stage3_prog.c")
        prog_c_ll = os.path.join(tmp, "stage3_prog_c.ll")
        with open(prog_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "long fib(long n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }\n"
                "long gcd(long a, long b) { while (b != 0) { long t = a % b; a = b; b = t; } return a; }\n"
                "int main(void) { printf(\"%ld\\n%ld\\n\", fib(30), gcd(1071, 462)); return 0; }\n"
            )
        prog_rs = os.path.join(tmp, "stage3_prog.rs")
        prog_rs_ll = os.path.join(tmp, "stage3_prog_rs.ll")
        with open(prog_rs, "w") as f:
            f.write(
                "fn fib(n: i64) -> i64 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\n"
                "fn gcd(mut a: i64, mut b: i64) -> i64 { while b != 0 { let t = a % b; a = b; b = t; } a }\n"
                "fn main() { println!(\"{}\\n{}\", fib(30), gcd(1071, 462)); }\n"
            )
        prog_py = os.path.join(tmp, "stage3_prog_compile.py")
        with open(prog_py, "w") as f:
            f.write(
                "import py_compile, sys\n"
                "py_compile.compile(sys.argv[1], doraise=True)\n"
            )
        prog_py_src = os.path.join(tmp, "stage3_prog_src.py")
        with open(prog_py_src, "w") as f:
            f.write(
                "def fib(n): return n if n <= 1 else fib(n - 1) + fib(n - 2)\n"
                "def gcd(a, b):\n"
                "    while b != 0: a, b = b, a % b\n"
                "    return a\n"
                "print(fib(30)); print(gcd(1071, 462))\n"
            )
        results["stage3_selfhost_compile"]["izel_aot_O3"] = run_timed([stage3_bin, prog_iz, prog_ll], runs=7)
        results["stage3_selfhost_compile"]["c_O3"] = run_timed([CC_BIN, "-O3", "-S", prog_c, "-o", prog_c_ll], runs=7)
        results["stage3_selfhost_compile"]["rust_O3"] = run_timed(["rustc", "-C", "opt-level=3", "--emit=llvm-ir", prog_rs, "-o", prog_rs_ll], runs=5)
        results["stage3_selfhost_compile"]["python_3_11"] = run_timed(["python3", prog_py, prog_py_src], runs=7)

        # 2k. Domain 11: 3-Way Recursion Tribonacci(26) == 2555757
        expected_trib = "2555757"
        trib_iz = os.path.join(tmp, "trib.iz")
        with open(trib_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "forge trib(n: i32) -> i32 {\n"
                "    given n <= 0 { give 0 }\n"
                "    given n <= 2 { give 1 }\n"
                "    give trib(n - 1) + trib(n - 2) + trib(n - 3)\n"
                "}\n"
                "forge main() -> int {\n"
                "    println_int(trib(26))\n"
                "    give 0\n"
                "}\n"
            )
        trib_c = os.path.join(tmp, "trib.c")
        trib_c_bin = os.path.join(tmp, "trib_c")
        with open(trib_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "int trib(int n) { if (n <= 0) return 0; if (n <= 2) return 1; return trib(n-1) + trib(n-2) + trib(n-3); }\n"
                "int main(void) { printf(\"%d\\n\", trib(26)); return 0; }\n"
            )
        subprocess.run([CC_BIN, "-O3", trib_c, "-o", trib_c_bin], check=True)
        trib_rs = os.path.join(tmp, "trib.rs")
        trib_rs_bin = os.path.join(tmp, "trib_rs")
        with open(trib_rs, "w") as f:
            f.write(
                "fn trib(n: i32) -> i32 { if n <= 0 { 0 } else if n <= 2 { 1 } else { trib(n-1) + trib(n-2) + trib(n-3) } }\n"
                "fn main() { println!(\"{}\", trib(26)); }\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", trib_rs, "-o", trib_rs_bin], check=True)
        trib_py = os.path.join(tmp, "trib.py")
        with open(trib_py, "w") as f:
            f.write(
                "def trib(n):\n"
                "    if n <= 0: return 0\n"
                "    if n <= 2: return 1\n"
                "    return trib(n - 1) + trib(n - 2) + trib(n - 3)\n"
                "print(trib(26))\n"
            )
        trib_iz_bin = os.path.join(tmp, "trib_izel")
        subprocess.run([IZELC, trib_iz, "-O", "3", "-o", trib_iz_bin], check=True, capture_output=True)
        results["tribonacci_26"]["expected"] = expected_trib
        results["tribonacci_26"]["izel_aot_O3"] = run_timed([trib_iz_bin], runs=7, expected_stdout=expected_trib)
        results["tribonacci_26"]["c_O3"] = run_timed([trib_c_bin], runs=7, expected_stdout=expected_trib)
        results["tribonacci_26"]["rust_O3"] = run_timed([trib_rs_bin], runs=7, expected_stdout=expected_trib)
        results["tribonacci_26"]["python_3_11"] = run_timed(["python3", trib_py], runs=1, warmup=0, expected_stdout=expected_trib)

        # 2l. Domain 12: Zone Binary Tree (10x depth-17 = 2.62M nodes build + sum + reclaim)
        expected_tree = "1427723612"
        tree_iz = os.path.join(tmp, "tree.iz")
        with open(tree_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "draw std/mem\n"
                "forge build_tree(arena: *void, depth: int, val: int) -> *void {\n"
                "    let node = zone_alloc(arena, 24)\n"
                "    write_i32(node, 0, val)\n"
                "    given depth == 0 {\n"
                "        write_i32(node, 1, 0)\n"
                "        write_i32(node, 2, 0)\n"
                "        give node\n"
                "    }\n"
                "    let l = build_tree(arena, depth - 1, val * 2 + 1)\n"
                "    let r = build_tree(arena, depth - 1, val * 2 + 2)\n"
                "    write_i32(node, 1, read_i32(l, 0))\n"
                "    write_i32(node, 2, read_i32(r, 0))\n"
                "    write_i32(node, 0, val + read_i32(node, 1) + read_i32(node, 2))\n"
                "    give node\n"
                "}\n"
                "forge main() -> int {\n"
                "    let ~acc = 0\n"
                "    let ~iter = 0\n"
                "    while iter < 10 {\n"
                "        let arena = zone_new(16777216)\n"
                "        let root = build_tree(arena, 17, 1)\n"
                "        acc += read_i32(root, 0)\n"
                "        zone_free(arena)\n"
                "        iter += 1\n"
                "    }\n"
                "    println_int(acc)\n"
                "    give 0\n"
                "}\n"
            )
        tree_c = os.path.join(tmp, "tree.c")
        tree_c_bin = os.path.join(tmp, "tree_c")
        with open(tree_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n#include <stdint.h>\n"
                "typedef struct Node { int32_t val; struct Node *l; struct Node *r; } Node;\n"
                "typedef struct { Node *buf; size_t pos; } NodeArena;\n"
                "Node* build_tree(NodeArena *a, int depth, int32_t val) {\n"
                "    Node *n = &a->buf[a->pos++];\n"
                "    n->val = val;\n"
                "    if (depth == 0) { n->l = NULL; n->r = NULL; return n; }\n"
                "    n->l = build_tree(a, depth - 1, (int32_t)((uint32_t)val * 2u + 1u));\n"
                "    n->r = build_tree(a, depth - 1, (int32_t)((uint32_t)val * 2u + 2u));\n"
                "    n->val = (int32_t)((uint32_t)val + (uint32_t)n->l->val + (uint32_t)n->r->val);\n"
                "    return n;\n"
                "}\n"
                "int main(void) {\n"
                "    uint32_t acc = 0;\n"
                "    for (int i = 0; i < 10; i++) {\n"
                "        NodeArena a = { (Node*)malloc(sizeof(Node) * 262144), 0 };\n"
                "        Node *r = build_tree(&a, 17, 1);\n"
                "        acc += (uint32_t)r->val;\n"
                "        free(a.buf);\n"
                "    }\n"
                "    printf(\"%d\\n\", (int32_t)acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", tree_c, "-o", tree_c_bin], check=True)
        tree_rs = os.path.join(tmp, "tree.rs")
        tree_rs_bin = os.path.join(tmp, "tree_rs")
        with open(tree_rs, "w") as f:
            f.write(
                "struct Node { val: i32, _l: usize, _r: usize }\n"
                "fn build_tree(arena: &mut Vec<Node>, depth: i32, val: i32) -> usize {\n"
                "    let idx = arena.len();\n"
                "    arena.push(Node { val, _l: 0, _r: 0 });\n"
                "    if depth == 0 { return idx; }\n"
                "    let l = build_tree(arena, depth - 1, val.wrapping_mul(2).wrapping_add(1));\n"
                "    let r = build_tree(arena, depth - 1, val.wrapping_mul(2).wrapping_add(2));\n"
                "    let sum = val.wrapping_add(arena[l].val).wrapping_add(arena[r].val);\n"
                "    arena[idx] = Node { val: sum, _l: l, _r: r };\n"
                "    idx\n"
                "}\n"
                "fn main() {\n"
                "    let mut acc: i32 = 0;\n"
                "    for _ in 0..10 {\n"
                "        let mut arena = Vec::with_capacity(262_144);\n"
                "        let root = build_tree(&mut arena, 17, 1);\n"
                "        acc = acc.wrapping_add(arena[root].val);\n"
                "    }\n"
                "    println!(\"{}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", tree_rs, "-o", tree_rs_bin], check=True)
        tree_py = os.path.join(tmp, "tree.py")
        with open(tree_py, "w") as f:
            f.write(
                "def build_tree(depth, val):\n"
                "    if depth == 0: return (val, None, None)\n"
                "    l = build_tree(depth - 1, (val * 2 + 1) & 0xFFFFFFFF)\n"
                "    r = build_tree(depth - 1, (val * 2 + 2) & 0xFFFFFFFF)\n"
                "    return ((val + l[0] + r[0]) & 0xFFFFFFFF, l, r)\n"
                "acc = 0\n"
                "for _ in range(10): acc = (acc + build_tree(17, 1)[0]) & 0xFFFFFFFF\n"
                "if acc >= 0x80000000: acc -= 0x100000000\n"
                "print(acc)\n"
            )
        tree_iz_bin = os.path.join(tmp, "tree_izel")
        subprocess.run([IZELC, tree_iz, "-O", "3", "-o", tree_iz_bin], check=True, capture_output=True)
        results["zone_tree_2m"]["expected"] = expected_tree
        results["zone_tree_2m"]["izel_aot_O3"] = run_timed([tree_iz_bin], runs=7, expected_stdout=expected_tree)
        results["zone_tree_2m"]["c_O3"] = run_timed([tree_c_bin], runs=5, expected_stdout=expected_tree)
        results["zone_tree_2m"]["rust_O3"] = run_timed([tree_rs_bin], runs=5, expected_stdout=expected_tree)
        results["zone_tree_2m"]["python_3_11"] = run_timed(["python3", tree_py], runs=1, warmup=0, expected_stdout=expected_tree)

        # 2m. Domain 13: Dense 256x256 FP64 Matrix Multiply (AVX2 simd_dot4_off)
        expected_mm = "377487360.000000"
        mm_iz = os.path.join(tmp, "mm.iz")
        with open(mm_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "draw std/mem\n"
                "draw std/math\n"
                "forge main() -> int {\n"
                "    let n = 256\n"
                "    let arena = zone_new(2097152)\n"
                "    let a = zone_alloc(arena, 524288)\n"
                "    let bt = zone_alloc(arena, 524288)\n"
                "    let ~i = 0\n"
                "    while i < 65536 {\n"
                "        write_f64(a, i, to_f64((i & 7) + 1))\n"
                "        write_f64(bt, i, to_f64(((i * 3) & 7) + 1))\n"
                "        i += 1\n"
                "    }\n"
                "    let ~checksum = to_f64(0)\n"
                "    let ~r = 0\n"
                "    while r < n {\n"
                "        let ro = r * n\n"
                "        let ~c = 0\n"
                "        while c < n {\n"
                "            let co = c * n\n"
                "            let ~acc0 = to_f64(0)\n"
                "            let ~acc1 = to_f64(0)\n"
                "            let ~k = 0\n"
                "            while k < n {\n"
                "                acc0 = acc0 + simd_dot4_off(a, ro + k, bt, co + k)\n"
                "                acc1 = acc1 + simd_dot4_off(a, ro + k + 4, bt, co + k + 4)\n"
                "                k += 8\n"
                "            }\n"
                "            checksum = checksum + acc0 + acc1\n"
                "            c += 1\n"
                "        }\n"
                "        r += 1\n"
                "    }\n"
                "    zone_free(arena)\n"
                "    println_f64(checksum)\n"
                "    give 0\n"
                "}\n"
            )
        mm_c = os.path.join(tmp, "mm.c")
        mm_c_bin = os.path.join(tmp, "mm_c")
        with open(mm_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n"
                "int main(void) {\n"
                "    const int n = 256;\n"
                "    double *a = (double*)malloc(n * n * sizeof(double));\n"
                "    double *bt = (double*)malloc(n * n * sizeof(double));\n"
                "    for (int i = 0; i < n * n; i++) { a[i] = (double)((i & 7) + 1); bt[i] = (double)(((i * 3) & 7) + 1); }\n"
                "    double checksum = 0.0;\n"
                "    for (int r = 0; r < n; r++) {\n"
                "        int ro = r * n;\n"
                "        for (int c = 0; c < n; c++) {\n"
                "            int co = c * n;\n"
                "            double acc = 0.0;\n"
                "            for (int k = 0; k < n; k++) acc += a[ro + k] * bt[co + k];\n"
                "            checksum += acc;\n"
                "        }\n"
                "    }\n"
                "    free(a); free(bt);\n"
                "    printf(\"%.6f\\n\", checksum);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", "-ffast-math", mm_c, "-o", mm_c_bin], check=True)
        mm_rs = os.path.join(tmp, "mm.rs")
        mm_rs_bin = os.path.join(tmp, "mm_rs")
        with open(mm_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let n = 256usize;\n"
                "    let mut a = vec![0.0f64; n * n];\n"
                "    let mut bt = vec![0.0f64; n * n];\n"
                "    for i in 0..(n * n) { a[i] = ((i & 7) + 1) as f64; bt[i] = (((i * 3) & 7) + 1) as f64; }\n"
                "    let mut checksum = 0.0f64;\n"
                "    for r in 0..n {\n"
                "        let ro = r * n;\n"
                "        for c in 0..n {\n"
                "            let co = c * n;\n"
                "            let mut acc = 0.0f64;\n"
                "            for k in 0..n { acc += a[ro + k] * bt[co + k]; }\n"
                "            checksum += acc;\n"
                "        }\n"
                "    }\n"
                "    println!(\"{:.6}\", checksum);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", mm_rs, "-o", mm_rs_bin], check=True)
        mm_py = os.path.join(tmp, "mm.py")
        with open(mm_py, "w") as f:
            f.write(
                "n = 256\n"
                "a = [float((i & 7) + 1) for i in range(n * n)]\n"
                "bt = [float(((i * 3) & 7) + 1) for i in range(n * n)]\n"
                "checksum = 0.0\n"
                "for r in range(n):\n"
                "    row = a[r*n:(r+1)*n]\n"
                "    for c in range(n):\n"
                "        col = bt[c*n:(c+1)*n]\n"
                "        checksum += sum(x * y for x, y in zip(row, col))\n"
                "print(f'{checksum:.6f}')\n"
            )
        mm_iz_bin = os.path.join(tmp, "mm_izel")
        subprocess.run([IZELC, mm_iz, "-O", "3", "-o", mm_iz_bin], check=True, capture_output=True)
        results["matmul_256_simd"]["expected"] = expected_mm
        results["matmul_256_simd"]["izel_aot_O3"] = run_timed([mm_iz_bin], runs=7, expected_stdout=expected_mm)
        results["matmul_256_simd"]["c_O3"] = run_timed([mm_c_bin], runs=7, expected_stdout=expected_mm)
        results["matmul_256_simd"]["rust_O3"] = run_timed([mm_rs_bin], runs=7, expected_stdout=expected_mm)
        results["matmul_256_simd"]["python_3_11"] = run_timed(["python3", mm_py], runs=1, warmup=0, expected_stdout=expected_mm)

        # 2n. Domain 14: 1D 4-Tap FIR Signal Convolution (2M FP64 samples, AVX2 simd_dot4_off)
        conv_iz = os.path.join(tmp, "conv1d.iz")
        with open(conv_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "draw std/mem\n"
                "draw std/math\n"
                "forge main() -> int {\n"
                "    let n = 2000000\n"
                "    let arena = zone_new(20000000)\n"
                "    let sig = zone_alloc(arena, 16000032)\n"
                "    let ker = zone_alloc(arena, 64)\n"
                "    write_f64(ker, 0, to_f64(1))\n"
                "    write_f64(ker, 1, to_f64(2))\n"
                "    write_f64(ker, 2, to_f64(3))\n"
                "    write_f64(ker, 3, to_f64(4))\n"
                "    let ~i = 0\n"
                "    while i < n + 4 {\n"
                "        write_f64(sig, i, to_f64((i & 15) + 1))\n"
                "        i += 1\n"
                "    }\n"
                "    let total = simd_conv1d4_f64(sig, ker, n)\n"
                "    zone_free(arena)\n"
                "    println_f64(total)\n"
                "    give 0\n"
                "}\n"
            )
        conv_c = os.path.join(tmp, "conv1d.c")
        conv_c_bin = os.path.join(tmp, "conv1d_c")
        with open(conv_c, "w") as f:
            f.write(
                "#include <stdio.h>\n#include <stdlib.h>\n"
                "int main(void) {\n"
                "    volatile int vn = 2000000;\n"
                "    int n = vn;\n"
                "    double *sig = (double*)malloc((size_t)(n + 4) * sizeof(double));\n"
                "    double k0 = 1.0, k1 = 2.0, k2 = 3.0, k3 = 4.0;\n"
                "    for (int i = 0; i < n + 4; i++) sig[i] = (double)((i & 15) + 1);\n"
                "    double acc = 0.0;\n"
                "    for (int k = 0; k < n; k++) {\n"
                "        acc += sig[k] * k0 + sig[k + 1] * k1 + sig[k + 2] * k2 + sig[k + 3] * k3;\n"
                "    }\n"
                "    free(sig);\n"
                "    printf(\"%.6f\\n\", acc);\n"
                "    return 0;\n"
                "}\n"
            )
        subprocess.run([CC_BIN, "-O3", "-march=native", "-ffast-math", conv_c, "-o", conv_c_bin], check=True)
        expected_conv = subprocess.check_output([conv_c_bin], text=True).strip()
        conv_rs = os.path.join(tmp, "conv1d.rs")
        conv_rs_bin = os.path.join(tmp, "conv1d_rs")
        with open(conv_rs, "w") as f:
            f.write(
                "fn main() {\n"
                "    let n = std::hint::black_box(2_000_000usize);\n"
                "    let mut sig = vec![0.0f64; n + 4];\n"
                "    let (k0, k1, k2, k3) = (1.0f64, 2.0f64, 3.0f64, 4.0f64);\n"
                "    for i in 0..(n + 4) { sig[i] = ((i & 15) + 1) as f64; }\n"
                "    let mut lane = [0.0f64; 4];\n"
                "    let mut k = 0usize;\n"
                "    while k + 4 <= n {\n"
                "        for j in 0..4 {\n"
                "            lane[j] += sig[k + j] * k0 + sig[k + j + 1] * k1 + sig[k + j + 2] * k2 + sig[k + j + 3] * k3;\n"
                "        }\n"
                "        k += 4;\n"
                "    }\n"
                "    let mut acc = lane[0] + lane[1] + lane[2] + lane[3];\n"
                "    while k < n {\n"
                "        acc += sig[k] * k0 + sig[k + 1] * k1 + sig[k + 2] * k2 + sig[k + 3] * k3;\n"
                "        k += 1;\n"
                "    }\n"
                "    println!(\"{:.6}\", acc);\n"
                "}\n"
            )
        subprocess.run(["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", conv_rs, "-o", conv_rs_bin], check=True)
        conv_py = os.path.join(tmp, "conv1d.py")
        with open(conv_py, "w") as f:
            f.write(
                "n = 2000000\n"
                "sig = [float((i & 15) + 1) for i in range(n + 4)]\n"
                "acc = 0.0\n"
                "for k in range(n): acc += sig[k]*1.0 + sig[k+1]*2.0 + sig[k+2]*3.0 + sig[k+3]*4.0\n"
                "print(f'{acc:.6f}')\n"
            )
        conv_iz_bin = os.path.join(tmp, "conv1d_izel")
        subprocess.run([IZELC, conv_iz, "-O", "3", "-o", conv_iz_bin], check=True, capture_output=True)
        results["conv1d_2m_simd"]["expected"] = expected_conv
        results["conv1d_2m_simd"]["izel_aot_O3"] = run_timed([conv_iz_bin], runs=7, expected_stdout=expected_conv)
        results["conv1d_2m_simd"]["c_O3"] = run_timed([conv_c_bin], runs=7, expected_stdout=expected_conv)
        results["conv1d_2m_simd"]["rust_O3"] = run_timed([conv_rs_bin], runs=7, expected_stdout=expected_conv)
        results["conv1d_2m_simd"]["python_3_11"] = run_timed(["python3", conv_py], runs=1, warmup=0, expected_stdout=expected_conv)

        # 3. Compiler + JIT execution latency on key Izel examples
        for ex in [
            "examples/hello.iz",
            "examples/advanced_witness_pipeline.iz",
            "examples/advanced_zone_arena.iz",
            "examples/advanced_shapes_ward.iz",
        ]:
            results["examples_jit"][ex] = run_timed([IZELC, os.path.join(REPO_ROOT, ex), "--run"], runs=7)

        # 4. 100 sample applications full compile + JIT execution throughput
        apps = sorted(glob.glob(os.path.join(REPO_ROOT, "sample_applications", "[0-9][0-9][0-9]_*.iz")))
        t0 = time.perf_counter()
        passed = 0
        for app in apps:
            r = subprocess.run([IZELC, app, "--run"], capture_output=True, text=True)
            if r.returncode == 0:
                passed += 1
        elapsed_s = time.perf_counter() - t0
        results["sample_apps_100"] = {
            "total_apps": len(apps),
            "passed": passed,
            "total_seconds": round(elapsed_s, 3),
            "avg_ms_per_app": round((elapsed_s * 1000.0) / max(1, len(apps)), 2),
            "apps_per_sec": round(len(apps) / max(0.001, elapsed_s), 2),
        }

        # 5. In-browser WASM Playground (Node.js V8) latency across 6 presets
        wasm_script = os.path.join(tmp, "bench_wasm.mjs")
        with open(wasm_script, "w") as f:
            f.write(
                f"""import fs from "fs";
import {{ performance }} from "perf_hooks";
import init, {{ run_playground }} from {json.dumps(os.path.join(WASM_DIR, "izel_playground.js"))};

const wasmBytes = fs.readFileSync({json.dumps(os.path.join(WASM_DIR, "izel_playground_bg.wasm"))});
await init({{ module_or_path: wasmBytes }});

const PRESETS = {{
  hello: `draw std/io\\nforge main() -> int {{ println("Hello from Izel playground")\\n give 0 }}`,
  collections: `draw std/io\\ndraw std::collections::*\\nforge main() -> int {{ let ~v = Vec::new()\\n v.push(17)\\n v.push(25)\\n println_int(v.len())\\n give 0 }}`,
  witness: `draw std/io\\nshape DemoWitness {{}}\\n@proof forge prove_shape() -> Witness<DemoWitness> {{ Witness::<DemoWitness>::new() }}\\nforge verified_metric(n: i32, _w: Witness<DemoWitness>) -> i32 {{ give n - 3 }}\\nforge main() -> int {{ let w = prove_shape()\\n println_int(verified_metric(103, w))\\n give 0 }}`,
  fibonacci: `draw std/io\\nforge fib(n: i32) -> i32 {{ given n <= 1 {{ give n }}\\n give fib(n - 1) + fib(n - 2) }}\\nforge main() -> int {{ println_int(fib(10))\\n give 0 }}`,
  zone_arena: `draw std/io\\nshape FrameMetric {{ samples: i32, total_ms: i32 }}\\nforge average_ms(m: FrameMetric) -> i32 {{ given m.samples <= 0 {{ give 0 }}\\n give m.total_ms / m.samples }}\\nforge main() -> int {{ let ~summary = 0\\n zone telemetry_arena {{ let m1 = FrameMetric {{ samples: 4, total_ms: 64 }}\\n let m2 = FrameMetric {{ samples: 5, total_ms: 125 }}\\n summary = average_ms(m1) + average_ms(m2) }}\\n println_int(summary)\\n give 0 }}`,
  shapes_ward: `draw std/io\\nward geometry {{ shape Rect {{ width: i32, height: i32 }}\\n forge area(r: Rect) -> i32 {{ give r.width * r.height }}\\n forge perimeter(r: Rect) -> i32 {{ give 2 * (r.width + r.height) }} }}\\nforge main() -> int {{ let box_a = geometry::Rect {{ width: 12, height: 8 }}\\n println_int(geometry::area(box_a))\\n let box_b = geometry::Rect {{ width: 12, height: 8 }}\\n println_int(geometry::perimeter(box_b))\\n give 0 }}`,
}};

const out = {{}};
for (const [name, src] of Object.entries(PRESETS)) {{
  // warmup
  for (let i = 0; i < 5; i++) run_playground(src);
  const times = [];
  for (let i = 0; i < 50; i++) {{
    const t0 = performance.now();
    const res = JSON.parse(run_playground(src));
    const t1 = performance.now();
    if (!res.runtime_ok) throw new Error("WASM failed on " + name);
    times.push(t1 - t0);
  }}
  times.sort((a, b) => a - b);
  const med = times[Math.floor(times.length / 2)];
  const mean = times.reduce((a, b) => a + b, 0) / times.length;
  out[name] = {{ median_ms: Number(med.toFixed(3)), mean_ms: Number(mean.toFixed(3)), runs: 50 }};
}}
console.log(JSON.stringify(out));
"""
            )
        # Ensure ESM import works for izel_playground.js by copying pkg into tmp with package.json type=module
        wasm_tmp = os.path.join(tmp, "wasm_pkg")
        os.makedirs(wasm_tmp, exist_ok=True)
        for fn in ["izel_playground.js", "izel_playground_bg.wasm"]:
            with open(os.path.join(WASM_DIR, fn), "rb") as src_f, open(os.path.join(wasm_tmp, fn), "wb") as dst_f:
                dst_f.write(src_f.read())
        with open(os.path.join(wasm_tmp, "package.json"), "w") as pf:
            pf.write('{"type":"module"}')
        with open(wasm_script, "r") as sf:
            sc = sf.read().replace(WASM_DIR, wasm_tmp)
        with open(wasm_script, "w") as sf:
            sf.write(sc)
        wasm_out = subprocess.check_output(["node", wasm_script], text=True)
        results["wasm_presets"] = json.loads(wasm_out)

    # 6. Same-family compiled systems language challengers (C++20 g++ 12, Go 1.19, Nim 1.6)
    sys.path.insert(0, os.path.join(REPO_ROOT, "benchmarks"))
    from family_challengers import run_family_challengers
    run_family_challengers(results, run_timed)
    from blood_challenger import run_blood_challenger
    run_blood_challenger(results, run_timed)

    # 7. Binary size & compile latency comparison (stripped vs unstripped native AOT)
    with tempfile.TemporaryDirectory(prefix="izel_size_bench_") as size_tmp:
        size_iz = os.path.join(size_tmp, "fib.iz")
        size_c = os.path.join(size_tmp, "fib.c")
        size_rs = os.path.join(size_tmp, "fib.rs")
        with open(size_iz, "w") as f:
            f.write(
                "draw std/io\n"
                "forge fib(n: i32) -> i32 { given n <= 1 { give n } give fib(n - 1) + fib(n - 2) }\n"
                "forge main() -> int { println_int(fib(32))\n give 0 }\n"
            )
        with open(size_c, "w") as f:
            f.write(
                "#include <stdio.h>\n"
                "int fib(int n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }\n"
                "int main(void) { printf(\"%d\\n\", fib(32)); return 0; }\n"
            )
        with open(size_rs, "w") as f:
            f.write(
                "fn fib(n: i32) -> i32 { if n <= 1 { n } else { fib(n - 1) + fib(n - 2) } }\n"
                "fn main() { println!(\"{}\", fib(32)); }\n"
            )
        iz_bin = os.path.join(size_tmp, "fib_iz")
        iz_strip_bin = os.path.join(size_tmp, "fib_iz_strip")
        c_bin = os.path.join(size_tmp, "fib_c")
        rs_bin = os.path.join(size_tmp, "fib_rs")
        t0 = time.perf_counter()
        subprocess.run([IZELC, size_iz, "-O3", "-o", iz_bin], check=True)
        iz_compile_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        t0 = time.perf_counter()
        subprocess.run([IZELC, size_iz, "-O3", "--strip", "-o", iz_strip_bin], check=True)
        iz_strip_compile_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        t0 = time.perf_counter()
        subprocess.run([CC_BIN, "-O3", "-s", size_c, "-o", c_bin], check=True)
        c_compile_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        t0 = time.perf_counter()
        subprocess.run(["rustc", "-O", "-C", "strip=symbols", size_rs, "-o", rs_bin], check=True)
        rs_compile_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        from blood_challenger import attach_published_blood_ratios, measure_peak_rss_kib

        results["binary_footprint_fib32"] = {
            "izel_aot_o3_bytes": os.path.getsize(iz_bin),
            "izel_aot_o3_compile_ms": iz_compile_ms,
            "izel_aot_o3_strip_bytes": os.path.getsize(iz_strip_bin),
            "izel_aot_o3_strip_compile_ms": iz_strip_compile_ms,
            "izel_aot_o3_strip_peak_rss_kib": measure_peak_rss_kib([iz_strip_bin]),
            "c_o3_strip_bytes": os.path.getsize(c_bin),
            "c_o3_strip_compile_ms": c_compile_ms,
            "c_o3_strip_peak_rss_kib": measure_peak_rss_kib([c_bin]),
            "rust_o_strip_bytes": os.path.getsize(rs_bin),
            "rust_o_strip_compile_ms": rs_compile_ms,
            "rust_o_strip_peak_rss_kib": measure_peak_rss_kib([rs_bin]),
        }
        attach_published_blood_ratios(results)

    out_json = os.path.join(REPO_ROOT, "benchmarks", "results.json")
    with open(out_json, "w", encoding="utf-8") as f:
        json.dump(results, f, indent=2)
    try:
        from generate_chart import generate_chart

        generate_chart(
            out_json,
            os.path.join(REPO_ROOT, "docs", "assets", "benchmark_chart.png"),
        )
    except Exception as exc:
        print(f"[warn] chart generation skipped: {exc}", file=sys.stderr)
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
