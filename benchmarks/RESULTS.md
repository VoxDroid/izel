# Izel v0.3.0 Live Benchmark Results

All measurements below were recorded directly on this machine using [`benchmarks/run_benchmarks.py`](./run_benchmarks.py) and saved verbatim to [`benchmarks/results.json`](./results.json).

## Hardware & Toolchain Environment

| Component | Exact Value |
| --- | --- |
| **OS / Kernel** | `Linux-6.12.105+-x86_64-with-glibc2.36` |
| **CPU** | `Intel(R) Xeon(R) Platinum 8481C` (2 vCPUs) |
| **Izel** | `izelc 0.3.0` (`--release` binary, LLVM 17.0.6 backend) |
| **C** | `clang version 17.0.6` (`-O3`, pre-compiled AOT binary) |
| **Rust** | `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`, pre-compiled AOT binary) |
| **Python** | `Python 3.11.2` |
| **Node.js (WASM)** | `v18.20.4` (V8 executing `tools/playground/pkg/izel_playground_bg.wasm`) |

> **Methodology Note:** Izel timings (`izelc <file> --run -O 3`) measure **full end-to-end wall-clock time** — including lexing, parsing, type/borrow checking, HIR/MIR lowering, LLVM 17 IR generation, JIT compilation, and execution (~13.2 ms baseline startup overhead measured on `examples/hello.iz`). C and Rust timings measure pre-compiled AOT executables only; Python 3.11 measures interpreter startup + execution. Every run verifies identical `stdout` output (`2178309` for `fib(32)` and `27237500` for the 5M-iteration arithmetic loop).

## 1. Cross-Language Compute Benchmarks

### Recursive Fibonacci — `fib(32)` (`stdout = 2178309`)

| Runtime | Execution Mode | Median (ms) | Mean (ms) | Min (ms) | Speedup vs Python 3.11 |
| --- | --- | ---: | ---: | ---: | ---: |
| **Rust 1.100.1 (`-O3`)** | Pre-compiled AOT | 8.83 | 8.76 | 7.86 | 28.34× |
| **C `clang 17.0.6` (`-O3`)** | Pre-compiled AOT | 9.05 | 8.98 | 8.79 | 27.65× |
| **Izel 0.3.0 (`-O 3`)** | Full Compile + LLVM 17 JIT | **30.56** | **30.66** | **30.16** | **8.19×** |
| **Python 3.11.2** | Bytecode Interpreter | 250.20 | 249.96 | 247.16 | 1.00× |

### Tight Arithmetic Loop — 5,000,000 Iterations (`stdout = 27237500`)

| Runtime | Execution Mode | Median (ms) | Mean (ms) | Min (ms) | Speedup vs Python 3.11 |
| --- | --- | ---: | ---: | ---: | ---: |
| **C `clang 17.0.6` (`-O3`)** | Pre-compiled AOT | 5.65 | 5.64 | 5.58 | 70.06× |
| **Rust 1.100.1 (`-O3`)** | Pre-compiled AOT | 5.79 | 5.79 | 5.70 | 68.37× |
| **Izel 0.3.0 (`-O 3`)** | Full Compile + LLVM 17 JIT | **22.52** | **22.66** | **21.83** | **17.58×** |
| **Python 3.11.2** | Bytecode Interpreter | 395.84 | 399.11 | 389.33 | 1.00× |

## 2. Compiler + JIT Latency & 100-App Suite Throughput

| Benchmark | Result |
| --- | --- |
| `examples/hello.iz` (baseline compile + JIT) | **13.21 ms** median (12.82 ms min) |
| `examples/advanced_witness_pipeline.iz` | **14.01 ms** median (13.77 ms min) |
| `examples/advanced_zone_arena.iz` | **14.22 ms** median (13.73 ms min) |
| `examples/advanced_shapes_ward.iz` | **14.64 ms** median (14.20 ms min) |
| **Full 100-Application Suite (`sample_applications/001`–`100`)** | **100 / 100 passed** in **1.391 s** (**13.91 ms/app**, **71.88 apps/sec**) |

## 3. In-Browser WASM Playground Latency (50 Runs Each)

Measured against the compiled `tools/playground/pkg/izel_playground_bg.wasm` bundle (916 KB) on Node.js `v18.20.4`:

| Playground Preset | Median (ms) | Mean (ms) |
| --- | ---: | ---: |
| `hello` | 0.033 | 0.088 |
| `collections` | 0.063 | 0.156 |
| `witness` | 0.116 | 0.248 |
| `shapes_ward` | 0.155 | 0.450 |
| `zone_arena` | 0.157 | 0.473 |
| `fibonacci` (`fib(10)`) | 3.074 | 2.672 |

## Reproducing Locally

```bash
cargo build --release -p izel-driver -p izel-pm
python3 benchmarks/run_benchmarks.py
```
