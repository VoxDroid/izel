# Izel v0.4.0 — 9-Language × 14-Domain Live Benchmark Results

Measured back-to-back on `Intel(R) Xeon(R) 6985P-C` (2 vCPUs, Linux x86_64) via `python3 benchmarks/run_benchmarks.py`.
Raw telemetry: [`benchmarks/results.json`](results.json).

**Result: 10 / 14 #1 Fastest Overall** across 8 compiled systems languages (**Izel, C, C++20, Rust, Zig, D, Go, Nim**) + Python 3.11:
- **14 / 14 clean sweep** over **Rust (`1.100 -O3`)** and **Nim (`1.6 -d:release`)**
- **13 / 14** over **Zig (`0.13 -OReleaseFast`)**, **D (`ldc2 1.30 -O3 -release`)**, and **Go (`1.19`)**
- **12 / 14** over **C (`clang 14 -O3`)** and **C++20 (`g++ 12 -O3`)**

| Domain / Benchmark | Izel (`-O3`) | C (`clang 14`) | C++20 (`g++ 12`) | Rust (`1.100`) | Zig (`0.13`) | D (`ldc2 1.30`) | Go (`1.19`) | Nim (`1.6`) | Python 3.11 | Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib32)** | **0.66 ms** | 5.57 ms | 3.50 ms | 6.15 ms | 5.85 ms | 6.41 ms | 9.15 ms | 6.30 ms | 195.2 ms | **#1 · 5.30× vs C++20** |
| **02 · Int Loop (5M)** | **4.23 ms** | 4.29 ms | 4.57 ms | 4.57 ms | 5.28 ms | 5.68 ms | 6.39 ms | 10.49 ms | 305.0 ms | **#1 across all 9** |
| **03 · Bitwise PRNG (10M)** | **16.26 ms** | 16.54 ms | 16.01 ms | 16.29 ms | 15.38 ms | 16.47 ms | 19.11 ms | 17.08 ms | 3045.3 ms | **#3** (Zig 15.38 ms) |
| **04 · Prime Sieve (1M)** | **1.89 ms** | 1.78 ms | 2.29 ms | 2.19 ms | 1.91 ms | 3.67 ms | 3.18 ms | 4.32 ms | 29.33 ms | **#2** (C 1.78 ms) |
| **05 · FP64 Sqrt (10M)** | **15.30 ms** | 15.55 ms | 15.81 ms | 15.75 ms | 15.49 ms | 18.23 ms | 16.27 ms | 20.99 ms | 523.4 ms | **#1 across all 9** |
| **06 · Zone Arena (1M)** | **0.38 ms** | 13.56 ms | 34.01 ms | 32.26 ms | 28.89 ms | 28.10 ms | 27.96 ms | 20.01 ms | 270.9 ms | **#1 · 35.68× vs C** |
| **07 · SIMD f64x4 Dot (4M)** | **32.93 ms** | 32.82 ms | 28.27 ms | 34.42 ms | 42.57 ms | 35.92 ms | 30.67 ms | 54.77 ms | 684.6 ms | **#4** (C++20 28.27 ms) |
| **08 · Self-Host Lexer (1MB)** | **2.24 ms** | 13.24 ms | 15.69 ms | 13.86 ms | 12.56 ms | 12.70 ms | 18.62 ms | 15.42 ms | 178.4 ms | **#1 · 5.61× vs Zig** |
| **09 · Collatz (100k)** | **11.85 ms** | 17.51 ms | 14.75 ms | 15.69 ms | 15.89 ms | 19.77 ms | 30.04 ms | 31.75 ms | 725.3 ms | **#1 · 1.24× vs C++20** |
| **10 · Stage-3 Compiler → IR** | **1.53 ms** | 23.62 ms | 43.91 ms | 29.58 ms | 4031.2 ms | 35.30 ms | 3962.6 ms | 208.7 ms | 18.00 ms | **#1 · 11.76× vs Python** |
| **11 · 3-Way Rec (trib26)** | **0.46 ms** | 4.92 ms | 2.88 ms | 6.36 ms | 5.17 ms | 5.87 ms | 6.98 ms | 6.16 ms | 163.4 ms | **#1 · 6.26× vs C++20** |
| **12 · Zone Binary Tree (2.6M)** | **15.51 ms** | 64.45 ms | 58.51 ms | 50.57 ms | 66.30 ms | 67.20 ms | 101.0 ms | 65.71 ms | 697.4 ms | **#1 · 3.26× vs Rust** |
| **13 · SIMD Matmul (256×256)** | **4.05 ms** | 8.10 ms | 8.77 ms | 8.27 ms | 8.04 ms | 8.63 ms | 10.45 ms | 35.25 ms | 495.9 ms | **#1 · 1.99× vs Zig** |
| **14 · SIMD FIR Conv1D (2M)** | **9.99 ms** | 10.14 ms | 12.77 ms | 10.84 ms | 14.56 ms | 9.57 ms | 34.91 ms | 11.18 ms | 412.5 ms | **#2** (D 9.57 ms) |

**100-App Suite (compile + JIT)**: **1.382 s** (100/100 passing · **13.82 ms/app** · **72.36 apps/sec**).
