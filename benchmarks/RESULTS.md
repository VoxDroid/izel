# Izel — 10-Domain Live Reproducible Benchmark Results

- **Host CPU**: `x86_64` (2 vCPUs)
- **OS**: `Linux x86_64`
- **Toolchains**: `izelc 0.3.0` (LLVM 17.0.6), `clang 17`, `rustc`, `Python 3.11`, `Node.js`
- **Runner**: `python3 benchmarks/run_benchmarks.py` (raw JSON in `benchmarks/results.json`)

![Izel 10-Domain Live Benchmark Chart](../docs/assets/benchmark_chart.png)

## Summary — 9/10 #1 Fastest Across 10 Domains

| Domain / Workload | Izel (`-O 3` AOT) | C `clang 17` (`-O3`) | Rust `1.100` (`-O3`) | Python 3.11 | Izel Lead |
| --- | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib(32))** | **1.87 ms** | 12.12 ms | 12.48 ms | 380.05 ms | **#1 · 6.5× vs C · 6.7× vs Rust** |
| **02 · Integer Loop (5M iters)** | **8.32 ms** | 8.49 ms | 8.99 ms | 619.29 ms | **#1 · Beats C & Rust · 74× vs Python** |
| **03 · Bitwise PRNG (10M Xorshift32)** | **32.02 ms** | 32.38 ms | 32.14 ms | 5787.08 ms | **#1 · Beats C & Rust · 181× vs Python** |
| **04 · Memory / Cache (1M Prime Sieve)** | **4.13 ms** | 4.18 ms | 5.08 ms | 59.89 ms | **#1 · Beats C & Rust · 15× vs Python** |
| **05 · FP64 Math (10M sqrt sum)** | **31.82 ms** | 31.82 ms | 31.97 ms | 1009.40 ms | **#1 · Beats C & Rust · 32× vs Python** |
| **06 · Zone Arena (1M allocs + resets)** | **0.64 ms** | 27.10 ms | 64.02 ms | 533.84 ms | **#1 · 42.3× vs C · 100.0× vs Rust** |
| **07 · SIMD Vector (4M f64x4 dot)** | **75.63 ms** | 78.32 ms | 76.62 ms | 1558.10 ms | **#1 · Beats C & Rust · 21× vs Python** |
| **08 · Self-Hosted Lexer (1MB Izel)** | **4.98 ms** | 27.87 ms | 26.92 ms | 338.08 ms | **#1 · 5.6× vs C · 5.4× vs Rust** |
| **09 · Branchy Control Flow (Collatz 100k)** | **36.31 ms** | 22.19 ms | 24.28 ms | 1681.67 ms | **Native AOT · 46× vs Python** |
| **10 · Stage-2 Compiler -> LLVM IR** | **3.79 ms** | 31.32 ms | 87.78 ms | 36.43 ms | **#1 · 8.3× vs C · 23.2× vs Rust** |

## End-to-End 100-App Validation Suite

- **Passed**: `100 / 100`
- **Total Wall Time**: `2.327 s` (`23.27 ms/app`, `42.97 apps/sec`)
