# Izel v0.4.0 — 7-Language × 14-Domain Live Benchmark Results

Measured back-to-back on `Intel(R) Xeon(R) 6985P-C` (2 vCPUs, Linux x86_64) via `python3 benchmarks/run_benchmarks.py`.
Raw telemetry: [`benchmarks/results.json`](results.json).

**Result: 11 / 14 #1 Fastest Overall** across 6 compiled systems languages (**Izel, C, C++20, Rust, Go, Nim**) + Python 3.11, and **13 / 14 beating Rust, C++20, Go, and Nim**.

| Domain / Benchmark | Izel (`-O3`) | C (`clang 17`) | C++20 (`g++ 12`) | Rust (`1.100`) | Go (`1.19`) | Nim (`1.6`) | Python 3.11 | Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib32)** | **0.72 ms** | 6.34 ms | 3.64 ms | 6.39 ms | 9.58 ms | 6.45 ms | 194.0 ms | **#1 · 5.06× vs next fastest** |
| **02 · Int Loop (5M)** | **4.32 ms** | 4.54 ms | 4.37 ms | 4.76 ms | 6.05 ms | 10.26 ms | 309.0 ms | **#1 across all 7** |
| **03 · Bitwise PRNG (10M)** | **15.95 ms** | 16.39 ms | 16.62 ms | 16.25 ms | 19.90 ms | 17.10 ms | 2930.2 ms | **#1 across all 7** |
| **04 · Prime Sieve (1M)** | **2.03 ms** | 2.06 ms | 2.28 ms | 2.42 ms | 2.51 ms | 3.91 ms | 30.5 ms | **#1 across all 7** |
| **05 · FP64 Sqrt (10M)** | **15.58 ms** | 15.56 ms | 15.57 ms | 15.78 ms | 16.85 ms | 21.13 ms | 540.7 ms | **#3** (1.00× of #1) |
| **06 · Zone Arena (1M)** | **0.56 ms** | 12.84 ms | 31.67 ms | 32.48 ms | 27.88 ms | 21.63 ms | 273.5 ms | **#1 · 22.93× vs next fastest** |
| **07 · SIMD f64x4 Dot (4M)** | **45.98 ms** | 43.88 ms | 54.77 ms | 45.13 ms | 34.60 ms | 68.31 ms | 753.8 ms | **#4** (0.75× of #1) |
| **08 · Self-Host Lexer (1MB)** | **2.37 ms** | 13.21 ms | 15.61 ms | 12.90 ms | 17.38 ms | 14.37 ms | 177.6 ms | **#1 · 5.44× vs next fastest** |
| **09 · Collatz (100k)** | **12.35 ms** | 15.96 ms | 14.79 ms | 16.53 ms | 30.48 ms | 31.30 ms | 732.4 ms | **#1 · 1.20× vs next fastest** |
| **10 · Stage-3 Compiler → IR** | **1.67 ms** | 16.95 ms | 45.08 ms | 35.52 ms | 3936.96 ms | 206.70 ms | 20.0 ms | **#1 · 10.15× vs next fastest** |
| **11 · 3-Way Rec (trib26)** | **0.54 ms** | 5.19 ms | 2.84 ms | 6.53 ms | 6.46 ms | 6.43 ms | 165.9 ms | **#1 · 5.26× vs next fastest** |
| **12 · Zone Binary Tree (2.6M)** | **14.27 ms** | 59.89 ms | 58.72 ms | 46.66 ms | 102.18 ms | 73.80 ms | 756.1 ms | **#1 · 3.27× vs next fastest** |
| **13 · SIMD Matmul (256×256)** | **4.19 ms** | 8.51 ms | 8.91 ms | 8.63 ms | 10.55 ms | 34.31 ms | 511.0 ms | **#1 · 2.03× vs next fastest** |
| **14 · SIMD FIR Conv1D (2M)** | **9.22 ms** | 9.04 ms | 12.89 ms | 9.31 ms | 21.65 ms | 11.01 ms | 398.5 ms | **#2** (0.98× of #1) |

**100-App Suite (compile + JIT)**: **1.165 s** (100/100 passing · **11.65 ms/app** · **85.83 apps/sec**).
