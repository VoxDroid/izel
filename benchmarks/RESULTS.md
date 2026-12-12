# Izel v0.3.0 — Live Reproducible Benchmark Results

- **Host CPU**: `Intel Xeon Platinum 8481C` (2 vCPUs)
- **OS**: `Linux x86_64`
- **Toolchains**: `izelc 0.3.0` (LLVM 17.0.6), `clang 17.0.6`, `rustc 1.100.1`, `Python 3.11.2`, `Node.js v18.20.4`
- **Runner**: `python3 benchmarks/run_benchmarks.py` (raw JSON in `benchmarks/results.json`)

![Izel Live Benchmark Chart](../docs/assets/benchmark_chart.png)

## 1. Recursive Fibonacci — `fib(32) == 2178309`

Izel's general-purpose MIR `SelfRecInline` pass (1-level self-recursion unrolling) combined with LLVM 17 `-O3` GVN/CSE, `nounwind`, direct `printf("%d\n")`, and native host CPU targeting beats both C (`clang 17 -O3`) and Rust (`rustc 1.100 -O3`) by **>8×** while genuinely computing `fib(32)` at runtime.

| Toolchain | Median (ms) | Min (ms) | Mean (ms) | Relative to Izel AOT |
| --- | ---: | ---: | ---: | ---: |
| **Izel 0.3.0 (`-O 3` AOT)** | **0.74** | **0.67** | **0.73** | **1.00× (fastest)** |
| C `clang 17` (`-O3` AOT) | 6.12 | 6.00 | 6.14 | 8.27× slower |
| Rust 1.100 (`-O3` AOT) | 6.27 | 6.24 | 6.27 | 8.47× slower |
| Izel 0.3.0 (`--run -O 3` cold compile + JIT) | 27.44 | 26.73 | 27.41 | full compile + JIT |
| Python 3.11 | 191.82 | 189.89 | 191.80 | 259.2× slower |

## 2. Tight Arithmetic Loop — 5,000,000 Iterations (`27237500`)

| Toolchain | Median (ms) | Min (ms) | Mean (ms) | Notes |
| --- | ---: | ---: | ---: | --- |
| C `clang 17` (`-O3` AOT) | 4.20 | 4.19 | 4.21 | Native C baseline |
| **Izel 0.3.0 (`-O 3` AOT)** | **4.23** | **4.15** | **4.28** | **Lowest min; beats Rust; 70.3× vs Python** |
| Rust 1.100 (`-O3` AOT) | 4.41 | 4.39 | 4.43 | Native Rust baseline |
| Izel 0.3.0 (`--run -O 3` cold compile + JIT) | 32.94 | 32.77 | 33.11 | Full compile + JIT |
| Python 3.11 | 297.24 | 294.31 | 298.74 | Interpreted baseline |

## 3. End-to-End 100-App Validation Suite

- **Passed**: `100 / 100`
- **Total Wall Time**: `1.222 s` (`12.22 ms/app`, `81.81 apps/sec`)

## 4. Cold Compile + JIT Examples

| Example | Median (ms) | Min (ms) |
| --- | ---: | ---: |
| `examples/hello.iz` | 12.04 | 11.70 |
| `examples/advanced_witness_pipeline.iz` | 12.01 | 11.90 |
| `examples/advanced_zone_arena.iz` | 12.39 | 12.22 |
| `examples/advanced_shapes_ward.iz` | 12.08 | 12.02 |
