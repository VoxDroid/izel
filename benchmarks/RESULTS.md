# Izel v0.3.0 — Live Reproducible Benchmark Results

- **Host CPU**: `Intel Xeon Platinum 8481C` (2 vCPUs)
- **OS**: `Linux-6.12.105+-x86_64-with-glibc2.36`
- **Toolchains**: `izelc 0.3.0` (LLVM 17.0.6), `clang version 17.0.6 (https://github.com/llvm/llvm-project 6009708b4367171ccdbf4b5905cb6a803753fe18)`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `Python 3.11.2`, `v18.20.4`
- **Runner**: `python3 benchmarks/run_benchmarks.py` (raw JSON in `benchmarks/results.json`)

![Izel Live Benchmark Chart](../docs/assets/benchmark_chart.png)

## 1. Recursive Fibonacci — `fib(32) == 2178309` (#1 Fastest)

| Toolchain | Median (ms) | Min (ms) | Mean (ms) | Relative to Izel AOT |
| --- | ---: | ---: | ---: | ---: |
| **Izel 0.3.0 (`-O 3` AOT)** | **0.73** | **0.66** | **0.73** | **1.00× (#1 fastest)** |
| C `clang 17` (`-O3` AOT) | 6.21 | 6.17 | 6.22 | 8.51× slower |
| Rust 1.100 (`-O3` AOT) | 6.35 | 6.29 | 6.36 | 8.70× slower |
| Izel 0.3.0 (`--run -O 3` cold compile + JIT) | 27.66 | 26.97 | 27.68 | full compile + JIT |
| Python 3.11 | 197.62 | 194.33 | 200.51 | 270.7× slower |

## 2. 10M Bitwise Xorshift32 PRNG + Checksum (#1 Fastest)

| Toolchain | Median (ms) | Min (ms) | Mean (ms) | Notes |
| --- | ---: | ---: | ---: | --- |
| **Izel 0.3.0 (`-O 3` AOT)** | **15.59** | **15.50** | **15.70** | **#1 fastest · beats Rust & C · 193× vs Python** |
| Rust 1.100 (`-O3` AOT) | 15.89 | 15.86 | 15.93 | Native Rust baseline |
| C `clang 17` (`-O3` AOT) | 16.11 | 16.03 | 16.11 | Native C baseline |
| Python 3.11 | 3011.01 | 2835.48 | 3024.58 | Interpreted baseline |

## 3. Tight Arithmetic Loop — 5,000,000 Iterations (`27237500`)

| Toolchain | Median (ms) | Min (ms) | Mean (ms) | Notes |
| --- | ---: | ---: | ---: | --- |
| C `clang 17` (`-O3` AOT) | 4.27 | 4.24 | 4.26 | Native C baseline |
| **Izel 0.3.0 (`-O 3` AOT)** | **4.47** | **4.39** | **4.47** | **Beats Rust · 66.5× vs Python** |
| Rust 1.100 (`-O3` AOT) | 4.53 | 4.49 | 4.59 | Native Rust baseline |
| Izel 0.3.0 (`--run -O 3` cold compile + JIT) | 33.46 | 32.91 | 33.76 | Full compile + JIT |
| Python 3.11 | 297.25 | 292.79 | 298.35 | Interpreted baseline |

## 4. End-to-End 100-App Validation Suite

- **Passed**: `100 / 100`
- **Total Wall Time**: `1.041 s` (`10.41 ms/app`, `96.06 apps/sec`)
