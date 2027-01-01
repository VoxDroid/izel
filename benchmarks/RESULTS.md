# Izel `v0.114.0` Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.114.0` (LLVM 17 `-O3`), `gcc (Debian 12.2.0-14+deb12u1) 12.2.0`, `g++ 12.2.0` (`-O3`), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## 14-Domain Runtime Showdown (Median ms — Lower is Faster)

**Score: 12 / 14 #1 Fastest Overall** (14/14 vs C++20, Rust, Python; 13/14 vs GCC 12 `-O3` and Go 1.19.8).

| Workload | Izel `v0.114.0` AOT `-O3` | GCC 12 `-O3` | C++20 (`g++ 12 -O3`) | Rust `1.100 -O3` | Go `1.19.8` | Python `3.11.2` | Rank |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fib(32)` | **0.78** | 3.52 | 3.56 | 6.59 | 9.11 | 213.73 | **#1** |
| `tribonacci(26)` | **0.57** | 2.78 | 2.72 | 6.14 | 6.64 | 175.85 | **#1** |
| `loop_5m` | **4.40** | 4.55 | 4.41 | 4.65 | 6.17 | 313.18 | **#1** |
| `xorshift_10m` | **15.35** | 15.43 | 16.29 | 15.47 | 19.96 | 2865.67 | **#1** |
| `sieve_1m` | **1.85** | 1.92 | 2.47 | 2.28 | 2.96 | 40.40 | **#1** |
| `fp_sqrt_10m` | 15.08 | **15.03** | 15.53 | 15.11 | 16.27 | 514.32 | **#2** (0.3% tie) |
| `zone_arena_1m` | **1.72** | 12.29 | 29.84 | 29.91 | 28.21 | 284.77 | **#1** |
| `zone_tree_2m` | **16.12** | 61.29 | 59.63 | 52.15 | 103.24 | 914.98 | **#1** |
| `selfhost_lexer_1mb` | **3.27** | 12.28 | 14.72 | 12.12 | 16.35 | 175.34 | **#1** |
| `collatz_100k` | **11.93** | 14.44 | 14.63 | 15.86 | 30.26 | 749.27 | **#1** |
| `simd_dot_4m` | 29.83 | 31.67 | 48.57 | 33.86 | **24.91** | 660.21 | **#2** (beats C/Rust) |
| `matmul_256_simd` | **4.32** | 8.58 | 9.46 | 8.68 | 11.13 | 532.19 | **#1** |
| `conv1d_2m_simd` | **5.81** | 9.12 | 11.31 | 9.66 | 11.99 | 436.38 | **#1** |
| `stage3_selfhost_compile` | **2.06** | 40.30 | 43.10 | 35.00 | 4092.36 | 22.34 | **#1** |

## Binary Footprint, Cold AOT Compile Speed & Peak RSS (`fib32`)

| Compiler | Stripped Binary | Cold Compile + Link | Peak RSS |
| :--- | ---: | ---: | ---: |
| **Izel `0.114.0` AOT (`-O3 --strip`)** | **14,480 B (14.14 KiB)** | **37.15 ms** | **10,952 KiB** |
| GCC 12 (`-O3 -s`) | 14,480 B (14.14 KiB) | 59.89 ms | 10,964 KiB |
| Rust `1.100.1` (`-C opt-level=3 -C strip=symbols`) | 337,384 B (329.48 KiB) | 74.91 ms | 10,964 KiB |
| Blood `v0.0.17` (published reference) | ~115 KiB (**Izel 8.13× lighter**) | 77.84 ms (incremental leaf check) | — |

## 100-App Suite & WASM Presets

- **100 Sample Applications (`sample_applications/001..100`)**: **100 / 100 PASS** in **1.787 s** (**17.87 ms/app**, **55.96 apps/sec**).
- **WASM Playground Presets (`tools/playground/pkg/`)**: `hello` `0.030 ms`, `collections` `0.055 ms`, `witness` `0.094 ms`, `zone_arena` `0.123 ms`, `shapes_ward` `0.141 ms`, `fibonacci` `3.306 ms`.
