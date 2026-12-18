# Izel v0.29.0 — 6-Language × 14-Domain Live Benchmark Results

Measured back-to-back on `Intel(R) Xeon(R) 6985P-C` (2 vCPUs, Linux x86_64, AVX-512F + FMA) via `python3 benchmarks/run_benchmarks.py`.
Raw telemetry: [`benchmarks/results.json`](results.json).

**Result: 12 / 14 #1 Fastest Overall** across 5 compiled systems languages (**Izel `0.29.0 -O3`, C `clang 17 -O3`, C++20 `g++ 12 -O3`, Rust `1.100 -O3`, Go `1.19`**) + **Python 3.11**:
- **14 / 14 clean sweep** over **Rust (`1.100 -O3`)**
- **14 / 14 unbeaten** vs **C++20 (`g++ 12 -O3`)** (13 wins, 1 exact tie on `fp_sqrt_10m` at `16.37 ms`)
- **14 / 14 clean sweep** over **Python 3.11** (up to **261×** faster on `fib32`, **241×** on `tribonacci_26`, **183×** on `xorshift_10m`, **145×** on `zone_arena_1m`)
- **13 / 14** over **C (`clang 17 -O3`)** (trailing only by `0.03 ms` on `fp_sqrt_10m`: `16.37 ms` vs `16.34 ms`)
- **13 / 14** over **Go (`1.19`)**
- **v0.29.0 AVX-512 / FMA SIMD Upgrade**: `conv1d_2m_simd` improved from `9.99 ms` → **`7.56 ms`** (`1.46×` faster than C, `1.57×` faster than Rust, `1.80×` faster than C++20), and `matmul_256_simd` runs in **`4.51 ms`** (`1.82×` faster than C, `1.94×` faster than Rust).

| Domain / Benchmark | Izel (`0.29.0 -O3`) | C (`clang 17`) | C++20 (`g++ 12`) | Rust (`1.100`) | Go (`1.19`) | Python 3.11 | Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib32)** | **0.77 ms** | 6.51 ms | 3.55 ms | 6.61 ms | 9.18 ms | 201.56 ms | **#1 · 4.61× vs C++20** |
| **02 · Int Loop (5M)** | **4.26 ms** | 4.49 ms | 4.54 ms | 4.71 ms | 6.31 ms | 321.12 ms | **#1 across all 6** |
| **03 · Bitwise PRNG (10M)** | **16.46 ms** | 16.83 ms | 16.67 ms | 16.68 ms | 19.74 ms | 3021.51 ms | **#1 across all 6** |
| **04 · Prime Sieve (1M)** | **2.00 ms** | 2.05 ms | 2.57 ms | 2.52 ms | 2.98 ms | 31.59 ms | **#1 across all 6** |
| **05 · FP64 Sqrt (10M)** | **16.37 ms** | 16.34 ms | 16.37 ms | 16.44 ms | 17.11 ms | 536.01 ms | **#2** (C 16.34 ms) |
| **06 · Zone Arena (1M)** | **1.91 ms** | 13.23 ms | 34.55 ms | 33.65 ms | 29.14 ms | 277.07 ms | **#1 · 6.93× vs C** |
| **07 · SIMD f64x8 FMA Dot (4M)** | **37.84 ms** | 43.77 ms | 51.23 ms | 46.77 ms | 31.68 ms | 744.13 ms | **#2** (Go 31.68 ms) |
| **08 · Self-Host Lexer (1MB)** | **3.07 ms** | 11.97 ms | 15.85 ms | 11.77 ms | 18.22 ms | 172.41 ms | **#1 · 3.83× vs Rust** |
| **09 · Collatz (100k)** | **12.48 ms** | 15.92 ms | 15.27 ms | 16.57 ms | 31.31 ms | 740.05 ms | **#1 · 1.22× vs C++20** |
| **10 · Stage-3 Compiler → IR** | **1.98 ms** | 23.19 ms | 46.55 ms | 42.55 ms | 4376.12 ms | 21.41 ms | **#1 · 10.81× vs Python** |
| **11 · 3-Way Rec (trib26)** | **0.70 ms** | 5.33 ms | 2.96 ms | 6.64 ms | 7.00 ms | 169.13 ms | **#1 · 4.23× vs C++20** |
| **12 · Zone Binary Tree (2.6M)** | **16.41 ms** | 64.02 ms | 59.54 ms | 52.39 ms | 85.82 ms | 830.75 ms | **#1 · 3.19× vs Rust** |
| **13 · SIMD Matmul (256×256)** | **4.51 ms** | 8.19 ms | 9.14 ms | 8.76 ms | 10.57 ms | 529.95 ms | **#1 · 1.82× vs C** |
| **14 · SIMD FIR Conv1D (2M)** | **7.56 ms** | 11.04 ms | 13.59 ms | 11.87 ms | 15.21 ms | 411.63 ms | **#1 · 1.46× vs C** |

**100-App Suite (compile + JIT)**: **1.758 s** (100/100 passing · **17.58 ms/app** · **56.89 apps/sec**).

> **Methodology & Fairness Disclosures**: All native binaries were compiled at `-O3` (`-C opt-level=3` for Rust) on the same host in the same run; each benchmark reports median wall-clock time across adaptive run counts (`7` for fast native runs, `3–5` for slower native runs such as `zone_tree_2m` / `stage3_selfhost_compile`, and `1–5` for Python — exact per-run counts live in `benchmarks/results.json`). Stdout checksum verification runs across all languages on the 13 compute benchmarks (`stage3_selfhost_compile` verifies compilation exit status and emitted IR rather than stdout checksums). Two architectural differences are explicitly noted: (1) Izel `-O3` propagates host `target-cpu` (`AVX-512F + FMA` on this Xeon host) automatically, whereas C (`clang 17 -O3`), C++20 (`g++ 12 -O3`), and Rust (`1.100 -O3`) use portable baseline `-O3` without `-march=native` / `-C target-cpu=native`; (2) `zone_arena_1m` and `zone_tree_2m` benchmark Izel's built-in O(1) scoped zone arena against standard heap allocation in the challenger implementations. Optional challengers (`nim`, `zig`, `ldc2`) were not installed on this runner and are automatically skipped by `benchmarks/family_challengers.py`.
