# Izel `v0.112.0` Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.112.0` (LLVM 17 `-O3`), `gcc (Debian 12.2.0-14+deb12u1) 12.2.0`, `g++ 12.2.0` (`-O3`), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## 14-Domain Runtime Showdown (Median ms — Lower is Faster)

| Workload | Izel `v0.112.0` AOT `-O3` | GCC 12 `-O3` | C++20 (`g++ 12 -O3`) | Rust `1.100 -O3` | Go `1.19.8` | Python `3.11.2` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fib(32)` | **0.74** | 3.51 | 3.58 | 6.41 | 9.18 | 205.98 |
| `tribonacci(26)` | **0.53** | 2.74 | 2.83 | 6.24 | 6.41 | 171.49 |
| `loop_5m` | **4.21** | 4.34 | 4.39 | 4.40 | 6.14 | 305.80 |
| `xorshift_10m` | **16.07** | 16.21 | 16.30 | 16.22 | 19.80 | 3071.77 |
| `sieve_1m` | 1.95 | **1.92** | 2.63 | 2.28 | 2.74 | 42.17 |
| `fp_sqrt_10m` | 15.75 | **15.69** | 16.18 | 15.93 | 16.63 | 534.49 |
| `zone_arena_1m` | **1.68** | 12.37 | 34.26 | 30.41 | 24.24 | 264.77 |
| `zone_tree_2m` | **14.66** | 51.84 | 60.08 | 45.55 | 85.94 | 747.06 |
| `selfhost_lexer_1mb` | **3.35** | 13.12 | 16.42 | 13.04 | 18.63 | 204.32 |
| `collatz_100k` | **12.17** | 15.05 | 15.23 | 16.13 | 31.49 | 741.32 |
| `simd_dot_4m` | 41.79 | 29.85 | 65.90 | **29.74** | 33.50 | 716.58 |
| `matmul_256_simd` | **4.19** | 8.21 | 9.17 | 8.54 | 10.35 | 509.03 |
| `conv1d_2m_simd` | **8.83** | 11.47 | 13.49 | 11.99 | 10.84 | 414.25 |
| `stage3_selfhost_compile` | **2.14** | 43.14 | 50.99 | 35.75 | 3613.46 | 25.84 |

- **Overall #1 Fastest**: **11 / 14** workloads overall (**11/14** vs GCC 12 `-O3`, **14/14** vs C++20 `-O3`, **13/14** vs Rust `1.100 -O3`, **13/14** vs Go `1.19.8`, **14/14** vs Python `3.11.2`).
- **Key `v0.112.0` Gains**: `conv1d_2m_simd` jumped to **#1 overall** (`8.83 ms`, **1.30× faster than GCC**, **1.36× faster than Rust**) via single-pass algebraic interior `v8f64` folding; `xorshift_10m` took **#1 overall** (`16.07 ms`) via constant-shift fast-path; `fp_sqrt_10m` surged **3.05× faster** (`15.75 ms`, beating Rust/C++/Go and within 0.06ms of GCC) via `alwaysinline` + LLVM 17 `speculatable`/`willreturn` math intrinsics.
- **Sample Applications**: **100 / 100** passed in **2.01s** (`20.10 ms/app`, `49.75 apps/sec`).

## Binary Footprint & Compile Latency (`fib32` AOT) — Izel vs GCC, Rust & Blood

| Compiler | Stripped Binary Size | Compile Latency | Notes |
| :--- | ---: | ---: | :--- |
| **Izel `v0.112.0` (`-O3 --strip`)** | **14,480 B (14.1 KiB)** | **35.52 ms** | Matches GCC floor; **1.60× faster compile than GCC**, **1.89× faster than Rust**; **23.3× lighter** than Rust; **~8.13× lighter** than Blood v0.0.17 pub ref |
| **GCC 12.2 (`-O3 -s`)** | 14,480 B (14.1 KiB) | 56.88 ms | C dynamic ELF baseline |
| **Rust 1.100 (`-C opt-level=3 -C strip=symbols`)** | 337,384 B (329.5 KiB) | 67.17 ms | 23.3× larger binary, 1.89× slower compile |
| **Blood (`anomalyco/blood`, pub ref)** | 115 KiB (`v0.0.17` ref) | 77.84 ms (inc. leaf check) | Published `0.98×` vs `clang-23 -O3` on `clbg-kernels`, `1.6 MiB` RSS |

![Izel v0.112.0 14-Domain Benchmark Chart](../docs/assets/benchmark_chart.png)
