# Izel `v0.111.0` Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.111.0` (LLVM 17 `-O3`), `gcc (Debian 12.2.0-14+deb12u1) 12.2.0`, `g++ 12.2.0` (`-O3`), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-O3`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## 14-Domain Runtime Showdown (Median ms — Lower is Faster)

| Workload | Izel `v0.111.0` AOT `-O3` | GCC 12 `-O3` | C++20 (`g++ 12 -O3`) | Rust `1.100 -O3` | Go `1.19.8` | Python `3.11.2` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fib(32)` | **2.88** | 7.60 | 7.52 | 12.83 | 16.73 | 452.54 |
| `tribonacci(26)` | **0.62** | 2.98 | 6.99 | 8.08 | 14.03 | 246.19 |
| `loop_5m` | **4.23** | 10.15 | 10.82 | 6.22 | 10.84 | 507.17 |
| `xorshift_10m` | **17.10** | 16.48 | 32.02 | 16.45 | 38.00 | 8327.88 |
| `sieve_1m` | **6.58** | 7.94 | 5.32 | 8.78 | 6.04 | 99.78 |
| `fp_sqrt_10m` | **48.11** | 47.69 | 31.95 | 42.84 | 32.83 | 1477.07 |
| `zone_arena_1m` | **7.26** | 48.02 | 61.05 | 78.24 | 64.09 | 747.38 |
| `zone_tree_2m` | **18.15** | 56.20 | 112.02 | 52.30 | 235.16 | 1055.49 |
| `selfhost_lexer_1mb` | **8.22** | 31.53 | 33.88 | 28.75 | 38.89 | 411.62 |
| `collatz_100k` | **25.60** | 30.81 | 33.91 | 31.98 | 63.55 | 1245.95 |
| `simd_dot_4m` | **34.43** | 78.02 | 148.63 | 92.59 | 67.81 | 1438.86 |
| `matmul_256_simd` | **8.75** | 16.38 | 17.99 | 19.41 | 24.14 | 839.62 |
| `conv1d_2m_simd` | **23.29** | 21.36 | 40.51 | 9.73 | 30.29 | 509.33 |
| `stage3_selfhost_compile` | **3.91** | 58.90 | 116.02 | 75.71 | 9220.66 | 47.47 |

- **Overall #1 Fastest**: **10 / 14** workloads (11/14 vs GCC 12 `-O3`, 12/14 vs C++20 `-O3`, 11/14 vs Rust `1.100 -O3`).
- **Sample Applications**: **100 / 100** passed in **2.949s** (`29.49 ms/app`, `33.91 apps/sec`).

## Binary Footprint & Compile Latency (`fib32` AOT) — Izel vs GCC, Rust & Blood

| Compiler | Stripped Binary Size | Compile Latency | Notes |
| :--- | ---: | ---: | :--- |
| **Izel `v0.111.0` (`-O3 --strip`)** | **14,480 B (14.1 KiB)** | **73.90 ms** | Matches GCC floor; **23.3× lighter** than Rust; **~8.13× lighter** than Blood v0.0.17 pub ref |
| **GCC 12.2 (`-O3 -s`)** | 14,480 B (14.1 KiB) | 56.18 ms | C dynamic ELF baseline |
| **Rust 1.100 (`-O -C strip=symbols`)** | 337,384 B (329.5 KiB) | 156.10 ms | 23.3× larger binary, 2.11× slower compile |
| **Blood (`anomalyco/blood`, pub ref)** | 115 KiB (`v0.0.17` ref) | 77.84 ms (inc. leaf check) | Published `0.98×` vs `clang-23 -O3` on `clbg-kernels`, `1.6 MiB` RSS |

![Izel v0.111.0 14-Domain Benchmark Chart](../docs/assets/benchmark_chart.png)
