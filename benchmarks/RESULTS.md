# Izel v0.3.0 Live Benchmark Results

All measurements below were recorded directly on this machine using [`benchmarks/run_benchmarks.py`](./run_benchmarks.py) and saved verbatim to [`benchmarks/results.json`](./results.json).

## Hardware & Toolchain Environment

| Component | Exact Value |
| --- | --- |
| **OS / Kernel** | `Linux-6.12.105+-x86_64-with-glibc2.36` |
| **CPU** | `Intel(R) Xeon(R) Platinum 8481C` (2 vCPUs) |
| **Izel** | `izelc 0.3.0` (`--release` binary, LLVM 17.0.6 backend — AOT `-O 3` + JIT `-O 3`) |
| **C** | `clang version 17.0.6` (`-O3`, pre-compiled AOT binary) |
| **Rust** | `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3`, pre-compiled AOT binary) |
| **Python** | `Python 3.11.2` |
| **Node.js (WASM)** | `v18.20.4` (V8 executing `tools/playground/pkg/izel_playground_bg.wasm`) |

> **Methodology Note:** **Izel AOT (`-O 3`)** compiles a standalone native executable (`izelc file.iz -O 3 -o bin`) with function internalization, LLVM `default<O3>` passes, and dead-code elimination — apples-to-apples with pre-compiled C (`clang -O3`) and Rust (`rustc -O3`). **Izel JIT (`--run -O 3`)** measures full cold-start compilation + LLVM `default<O3>` optimization + JIT execution on every invocation. Every run verifies identical `stdout` (`2178309` for `fib(32)` and `27237500` for the 5M arithmetic loop).

## 1. Cross-Language Compute Benchmarks

### Recursive Fibonacci — `fib(32)` (`stdout = 2178309`)

| Runtime | Execution Mode | Median (ms) | Mean (ms) | Min (ms) | Speedup vs Python 3.11 |
| --- | --- | ---: | ---: | ---: | ---: |
| **Rust 1.100.1 (`-O3`)** | Pre-compiled AOT | 8.57 | 8.60 | 8.46 | 29.67× |
| **C `clang 17.0.6` (`-O3`)** | Pre-compiled AOT | 8.87 | 8.95 | 8.69 | 28.67× |
| **Izel 0.3.0 (`-O 3` AOT)** | Pre-compiled AOT | **9.05** | **9.09** | **8.88** | **28.10×** |
| **Izel 0.3.0 (`--run -O 3`)** | Cold Compile + LLVM 17 JIT | 43.21 | 43.27 | 42.42 | 5.89× |
| **Python 3.11.2** | Bytecode Interpreter | 254.31 | 256.64 | 251.03 | 1.00× |

### Tight Arithmetic Loop — 5,000,000 Iterations (`stdout = 27237500`)

| Runtime | Execution Mode | Median (ms) | Mean (ms) | Min (ms) | Speedup vs Python 3.11 |
| --- | --- | ---: | ---: | ---: | ---: |
| **C `clang 17.0.6` (`-O3`)** | Pre-compiled AOT | 5.70 | 5.68 | 5.56 | 69.92× |
| **Rust 1.100.1 (`-O3`)** | Pre-compiled AOT | 5.95 | 5.95 | 5.85 | 66.99× |
| **Izel 0.3.0 (`-O 3` AOT)** | Pre-compiled AOT | **6.51** | **6.50** | **6.39** | **61.22×** |
| **Izel 0.3.0 (`--run -O 3`)** | Cold Compile + LLVM 17 JIT | 37.00 | 36.64 | 35.51 | 10.77× |
| **Python 3.11.2** | Bytecode Interpreter | 398.57 | 401.13 | 392.58 | 1.00× |

## 2. Compiler + JIT Latency & 100-App Suite Throughput

| Benchmark | Result |
| --- | --- |
| `examples/hello.iz` (cold compile + JIT) | **15.44 ms** median (13.18 ms min) |
| `examples/advanced_witness_pipeline.iz` | **15.54 ms** median (14.67 ms min) |
| `examples/advanced_shapes_ward.iz` | **16.86 ms** median (14.83 ms min) |
| `examples/advanced_zone_arena.iz` | **16.90 ms** median (16.62 ms min) |
| **Full 100-Application Suite (`sample_applications/001`–`100`)** | **100 / 100 passed** in **1.459 s** (**14.59 ms/app**, **68.55 apps/sec**) |

## 3. In-Browser WASM Playground Latency (50 Runs Each)

Measured against the compiled `tools/playground/pkg/izel_playground_bg.wasm` bundle (916 KB) on Node.js `v18.20.4`:

| Playground Preset | Median (ms) | Mean (ms) |
| --- | ---: | ---: |
| `hello` | 0.038 | 0.129 |
| `collections` | 0.069 | 0.159 |
| `witness` | 0.127 | 0.265 |
| `zone_arena` | 0.174 | 0.599 |
| `shapes_ward` | 0.179 | 0.438 |
| `fibonacci` (`fib(10)`) | 3.012 | 2.356 |

## Reproducing Locally

```bash
cargo build --release -p izel_driver -p izel_pm
python3 benchmarks/run_benchmarks.py
```
