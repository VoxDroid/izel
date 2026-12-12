# Izel — 8-Domain Live Reproducible Benchmark Results

- **Host CPU**: `Intel(R) Xeon(R) 6985P-C` (2 vCPUs)
- **OS**: `Linux-6.12.105+-x86_64-with-glibc2.36`
- **Toolchains**: `izelc 0.3.0` (LLVM 17.0.6), `clang version 17.0.6 (https://github.com/llvm/llvm-project 6009708b4367171ccdbf4b5905cb6a803753fe18)`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `Python 3.11.2`, `Node.js v18.20.4`
- **Runner**: `python3 benchmarks/run_benchmarks.py` (raw JSON in `benchmarks/results.json`)

![Izel 8-Domain Live Benchmark Chart](../docs/assets/benchmark_chart.png)

## Summary — 6/8 #1 Fastest Across 8 Domains

| Domain / Workload | Izel (`-O 3` AOT) | C `clang 17` (`-O3`) | Rust `1.100` (`-O3`) | Python 3.11 | Izel Lead |
| --- | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (`fib(32)`)** | **0.91 ms** | 6.31 ms | 6.55 ms | 194.76 ms | **#1 · 6.9× vs C · 7.2× vs Rust** |
| **02 · Integer Loop (5M iters)** | **4.53 ms** | 4.52 ms | 4.71 ms | 306.34 ms | **Beats Rust · C Parity · 68× vs Python** |
| **03 · Bitwise PRNG (10M Xorshift32)** | **16.06 ms** | 16.48 ms | 16.20 ms | 2853.26 ms | **#1 · Beats C & Rust · 178× vs Python** |
| **04 · Memory / Cache (1M Prime Sieve)** | **2.18 ms** | 2.22 ms | 2.56 ms | 30.60 ms | **#1 · Beats C & 1.17× vs Rust** |
| **05 · FP64 Math (10M `sqrt` sum)** | **15.87 ms** | 16.27 ms | 15.99 ms | 522.37 ms | **#1 · Beats C & Rust · 32.9× vs Python** |
| **06 · Zone Arena (1M allocs + resets)** | **0.64 ms** | 13.11 ms | 32.99 ms | 273.71 ms | **#1 · 20.5× vs C · 51.5× vs Rust** |
| **07 · SIMD Vector (`4M f64x4` dot)** | **30.80 ms** | 29.56 ms | 30.07 ms | 757.17 ms | **Native AVX2 · 25× vs Python** |
| **08 · Self-Hosted Lexer (1MB Izel)** | **2.61 ms** | 14.34 ms | 13.74 ms | 161.38 ms | **#1 · 5.5× vs C · 5.3× vs Rust** |

## End-to-End 100-App Validation Suite

- **Passed**: `100 / 100`
- **Total Wall Time**: `1.256 s` (`12.56 ms/app`, `79.59 apps/sec`)
