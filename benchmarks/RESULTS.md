# Izel v0.4.0 — 14-Domain Live Benchmark Results

Measured on `Intel(R) Xeon(R) 6985P-C` (2 vCPUs, Linux x86_64) via `python3 benchmarks/run_benchmarks.py`.
Raw telemetry: [`benchmarks/results.json`](results.json).

**Result: 14 / 14 #1 Fastest** against C (`clang 17 -O3`), Rust (`1.100 -O3`), and Python 3.11.

| Domain / Benchmark | Izel (`-O 3` AOT) | C `clang 17` (`-O3`) | Rust `1.100` (`-O3`) | Python 3.11 | Izel Advantage |
| --- | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib32)** | **2.99 ms** | 22.52 ms | 18.47 ms | 582.99 ms | **#1 · 7.53× vs C · 6.18× vs Rust** |
| **02 · Int Loop (5M)** | **13.00 ms** | 15.01 ms | 15.02 ms | 895.00 ms | **#1 · Beats C & Rust · 69× vs Python** |
| **03 · Bitwise PRNG (10M)** | **49.03 ms** | 52.90 ms | 50.98 ms | 8911.94 ms | **#1 · Beats C & Rust · 182× vs Python** |
| **04 · Prime Sieve (1M)** | **5.89 ms** | 6.29 ms | 8.06 ms | 90.01 ms | **#1 · 1.07× vs C · 1.37× vs Rust** |
| **05 · FP64 Sqrt (10M)** | **48.33 ms** | 48.55 ms | 50.72 ms | 1542.94 ms | **#1 · Beats C & Rust · 32× vs Python** |
| **06 · Zone Arena (1M)** | **2.03 ms** | 42.89 ms | 99.00 ms | 1078.89 ms | **#1 · 21.13× vs C · 48.77× vs Rust** |
| **07 · SIMD f64x4 Dot (4M)** | **118.76 ms** | 126.29 ms | 127.02 ms | 2205.89 ms | **#1 · Beats C & Rust · 19× vs Python** |
| **08 · Self-Host Lexer (1MB)** | **8.00 ms** | 65.67 ms | 63.29 ms | 528.36 ms | **#1 · 8.21× vs C · 7.91× vs Rust** |
| **09 · Collatz (100k)** | **35.97 ms** | 47.81 ms | 48.68 ms | 2160.81 ms | **#1 · 1.33× vs C · 1.35× vs Rust** |
| **10 · Stage-3 Compiler → IR** | **5.95 ms** | 66.04 ms | 157.89 ms | 72.46 ms | **#1 · 11.10× vs C · 26.54× vs Rust** |
| **11 · 3-Way Rec (trib26)** | **2.99 ms** | 17.38 ms | 20.00 ms | 495.87 ms | **#1 · 5.81× vs C · 6.69× vs Rust** |
| **12 · Zone Binary Tree (2.6M)** | **46.94 ms** | 153.96 ms | 138.56 ms | 2652.28 ms | **#1 · 3.28× vs C · 2.95× vs Rust** |
| **13 · SIMD Matmul (256×256)** | **13.98 ms** | 26.99 ms | 28.22 ms | 1570.56 ms | **#1 · 1.93× vs C · 2.02× vs Rust** |
| **14 · SIMD FIR Conv1D (2M)** | **25.91 ms** | 29.89 ms | 30.25 ms | 1220.47 ms | **#1 · Beats C & Rust · 47× vs Python** |
| **100-App Suite** — compile + JIT | **4.708 s** (100/100) | — | — | — | **47.08 ms/app · 21.24 apps/sec** |
