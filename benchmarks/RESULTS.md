# Izel `v0.115.0` Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.115.0` (LLVM 17 `-O3`, Linux `madvise(MADV_HUGEPAGE)` on `>= 2 MiB` zone slabs), `gcc (Debian 12.2.0-14+deb12u1) 12.2.0`, `g++ 12.2.0` (`-O3`), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## 14-Domain Runtime Showdown (Median ms — Lower is Faster)

**Score: 12 / 14 #1 Fastest Overall** (**14/14 clean sweep** over C++20, Go 1.19.8, and Python 3.11.2; **13/14** vs Rust 1.100.1; **12/14** vs GCC 12 `-O3`, with `sieve_1m` within 0.02 ms).

| Workload | Izel `v0.115.0` AOT `-O3` | GCC 12 `-O3` | C++20 (`g++ 12 -O3`) | Rust `1.100 -O3` | Go `1.19.8` | Python `3.11.2` | Rank |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fib(32)` | **0.73** | 3.55 | 3.49 | 6.63 | 9.50 | 215.97 | **#1** |
| `tribonacci(26)` | **0.64** | 3.01 | 2.83 | 6.61 | 6.76 | 186.93 | **#1** |
| `loop_5m` | **4.50** | 4.64 | 4.66 | 4.73 | 6.66 | 308.36 | **#1** |
| `xorshift_10m` | 16.40 | 16.14 | 16.91 | **15.88** | 20.72 | 2871.42 | **#3** (beats C++/Go/Py) |
| `sieve_1m` | 1.76 | **1.74** | 2.70 | 2.17 | 3.55 | 40.58 | **#2** (0.02 ms tie) |
| `fp_sqrt_10m` | **15.48** | 15.55 | 16.79 | 15.87 | 17.59 | 537.91 | **#1** |
| `zone_arena_1m` | **1.59** | 12.00 | 31.17 | 30.55 | 29.33 | 304.71 | **#1** |
| `zone_tree_2m` | **13.89** | 55.99 | 48.78 | 46.78 | 104.45 | 999.22 | **#1** |
| `selfhost_lexer_1mb` | **3.52** | 15.99 | 17.17 | 15.85 | 19.18 | 189.39 | **#1** |
| `collatz_100k` | **12.70** | 15.29 | 15.86 | 16.87 | 31.66 | 755.89 | **#1** |
| `simd_dot_4m` | **19.02** | 48.00 | 70.35 | 46.00 | 36.47 | 690.42 | **#1** (**1.92× vs Go**, **2.42× vs Rust**) |
| `matmul_256_simd` | **4.35** | 8.68 | 9.57 | 8.97 | 10.68 | 542.55 | **#1** |
| `conv1d_2m_simd` | **3.37** | 15.53 | 17.07 | 16.06 | 21.47 | 427.86 | **#1** |
| `stage3_selfhost_compile` | **1.92** | 48.09 | 50.03 | 42.25 | 4125.32 | 23.24 | **#1** |

## Binary Footprint, Cold AOT Compile Speed & Peak RSS (`fib32`)

| Compiler | Stripped Binary | Cold Compile + Link | Peak RSS |
| :--- | ---: | ---: | ---: |
| **Izel `0.115.0` AOT (`-O3 --strip`)** | **14,480 B (14.14 KiB)** | **42.53 ms** | **10,848 KiB** |
| GCC 12 (`-O3 -s`) | 14,480 B (14.14 KiB) | 65.41 ms | 10,864 KiB |
| Rust `1.100.1` (`-C opt-level=3 -C strip=symbols`) | 337,384 B (329.48 KiB) | 92.07 ms | 10,864 KiB |
| Blood `v0.0.17` (published reference) | ~115 KiB (**Izel 8.13× lighter**) | 77.84 ms (incremental leaf check) | — |

## 100-App Suite & WASM Presets

- **100 Sample Applications (`sample_applications/001..100`)**: **100 / 100 PASS** in **2.607 s** (**26.07 ms/app**, **38.36 apps/sec**).
- **WASM Playground Presets (`tools/playground/pkg/`)**: `hello` `0.032 ms`, `collections` `0.061 ms`, `witness` `0.101 ms`, `zone_arena` `0.137 ms`, `shapes_ward` `0.147 ms`, `fibonacci` `3.344 ms`.
