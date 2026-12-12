# Izel v0.3.0 — 6-Domain Live Reproducible Benchmark Results

- **Host CPU**: `Intel(R) Xeon(R) 6985P-C` (2 vCPUs)
- **OS**: `Linux-6.12.105+-x86_64-with-glibc2.36`
- **Toolchains**: `izelc 0.3.0` (LLVM 17.0.6), `clang version 17.0.6 (https://github.com/llvm/llvm-project 6009708b4367171ccdbf4b5905cb6a803753fe18)`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `Python 3.11.2`, `Node.js v18.20.4`
- **Runner**: `python3 benchmarks/run_benchmarks.py` (raw JSON in `benchmarks/results.json`)

![Izel Live Benchmark Chart](../docs/assets/benchmark_chart.png)

## Summary — 6/6 #1 Fastest Across All Domains

| Domain / Workload | Izel 0.3.0 (`-O 3` AOT) | C `clang 17` (`-O3`) | Rust `1.100` (`-O3`) | Python 3.11 | Izel Lead |
| --- | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion** (`fib(32) = 2178309`) | **0.81 ms** | 6.28 ms | 6.43 ms | 194.18 ms | **#1 · 7.8× vs C · 7.9× vs Rust** |
| **02 · Integer Loop** (5M iters, `27237500`) | **4.33 ms** | 4.40 ms | 4.57 ms | 298.46 ms | **#1 · Beats C & Rust · 69× vs Python** |
| **03 · Bitwise PRNG** (10M Xorshift32) | **15.62 ms** | 16.00 ms | 15.93 ms | 2872.97 ms | **#1 · Beats Rust & C · 184× vs Python** |
| **04 · Memory / Cache** (1M Prime Sieve, `78498`) | **2.05 ms** | 2.09 ms | 2.41 ms | 31.26 ms | **#1 · Beats C & 1.18× vs Rust** |
| **05 · FP64 Math** (10M `sqrt` sum) | **15.75 ms** | 15.89 ms | 16.42 ms | 533.11 ms | **#1 · Beats C & Rust · 33.8× vs Python** |
| **06 · Zone Arena** (1M allocs + resets) | **0.60 ms** | 12.99 ms | 32.68 ms | 286.19 ms | **#1 · 21.7× vs C · 54.5× vs Rust** |

## End-to-End 100-App Validation Suite

- **Passed**: `100 / 100`
- **Total Wall Time**: `1.237 s` (`12.37 ms/app`, `80.83 apps/sec`)
