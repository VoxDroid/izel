# Izel `v0.116.0` Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.116.0` (LLVM 17 `-O3`, Linux `madvise(MADV_HUGEPAGE)` on `>= 2 MiB` zone slabs), `gcc (Debian 12.2.0-14+deb12u1) 12.2.0`, `g++ 12.2.0` (`-O3`), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## 14-Domain Runtime Showdown (Median ms — Lower is Faster)

**Score: 12 / 14 #1 Fastest Overall** (**14/14 clean sweep** over C++20, Go 1.19.8, and Python 3.11.2; **13/14** vs Rust 1.100.1; **12/14** vs GCC 12 `-O3`, with `sieve_1m` within 0.06 ms).

| Workload | Izel `v0.116.0` AOT `-O3` | GCC 12 `-O3` | C++20 (`g++ 12 -O3`) | Rust `1.100 -O3` | Go `1.19.8` | Python `3.11.2` | Rank |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fib(32)` | **0.78** | 3.59 | 3.70 | 6.68 | 9.62 | 215.19 | **#1** |
| `tribonacci(26)` | **0.59** | 3.03 | 2.88 | 6.60 | 6.82 | 183.88 | **#1** |
| `loop_5m` | **4.51** | 4.65 | 4.63 | 4.81 | 6.44 | 320.42 | **#1** |
| `xorshift_10m` | 16.76 | 16.49 | 16.99 | **16.18** | 20.69 | 3005.32 | **#3** (beats C++/Go/Py) |
| `sieve_1m` | 2.02 | **1.96** | 2.60 | 2.44 | 3.00 | 47.90 | **#2** (0.06 ms behind) |
| `fp_sqrt_10m` | **16.42** | 16.43 | 16.56 | 16.53 | 17.33 | 552.82 | **#1** |
| `zone_arena_1m` | **1.75** | 12.50 | 30.99 | 30.71 | 26.14 | 366.79 | **#1** |
| `zone_tree_2m` | **13.38** | 46.31 | 49.41 | 41.15 | 100.00 | 869.01 | **#1** |
| `selfhost_lexer_1mb` | **3.08** | 13.26 | 20.13 | 14.15 | 17.14 | 199.94 | **#1** |
| `collatz_100k` | **12.34** | 14.87 | 15.27 | 16.35 | 31.50 | 761.31 | **#1** |
| `simd_dot_4m` | **30.40** | 59.66 | 68.11 | 59.87 | 32.79 | 837.61 | **#1** (**1.08× vs Go**, **1.96× vs C**, **1.97× vs Rust**) |
| `matmul_256_simd` | **4.22** | 8.69 | 8.74 | 8.75 | 11.07 | 526.33 | **#1** |
| `conv1d_2m_simd` | **3.10** | 23.46 | 27.00 | 22.51 | 26.85 | 465.97 | **#1** |
| `stage3_selfhost_compile` | **1.81** | 46.95 | 50.72 | 46.03 | 3974.92 | 24.12 | **#1** |

## Binary Footprint, Cold AOT Compile Speed & Peak RSS (`fib32`)

| Compiler | Stripped Binary | Cold Compile + Link | Peak RSS |
| :--- | ---: | ---: | ---: |
| **Izel `0.116.0` AOT (`-O3 --strip`)** | **14,480 B (14.14 KiB)** | **41.15 ms** | **11,032 KiB** |
| GCC 12 (`-O3 -s`) | 14,480 B (14.14 KiB) | 64.50 ms | — |
| Rust `1.100.1` (`-C opt-level=3 -C strip=symbols`) | 337,384 B (329.48 KiB) | 88.00 ms | — |
| Blood `v0.0.17` (published reference) | ~115 KiB (**Izel 8.13× lighter**) | 77.84 ms (incremental leaf check) | — |

## 100-App Suite & WASM Presets

- **100 Sample Applications (`sample_applications/001..100`)**: **100 / 100 PASS** in **2.746 s** (**27.46 ms/app**, **36.42 apps/sec**).
- **WASM Playground Presets (`tools/playground/pkg/`)**: `hello` `0.033 ms`, `collections` `0.062 ms`, `witness` `0.100 ms`, `zone_arena` `0.136 ms`, `shapes_ward` `0.152 ms`, `fibonacci` `3.310 ms`.
