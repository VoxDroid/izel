# Izel `v0.110.0` Live Benchmark Results

Measured live on **Intel(R) Xeon(R) 6985P-C** (`x86_64`, `2` CPUs, `Linux-6.12.105+-x86_64-with-glibc2.36`).

- **Izel**: `izelc 0.110.0` (LLVM 17 `-O3`, MIR cross-function inlining + TCO + `nounwind`/`internal`/`alwaysinline` + `-Wl,--gc-sections -Wl,--as-needed`)
- **C / C++20**: `gcc (Debian 12.2.0-14+deb12u1) 12.2.0` / `g++ (Debian 12.2.0-14+deb12u1) 12.2.0` (`-O3`)
- **Rust**: `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-O` / `-C opt-level=3`)
- **Go**: `go version go1.19.8 linux/amd64`
- **Python**: `Python 3.11.2`
- **Blood**: `not installed` (auto-detected by `benchmarks/blood_challenger.py`; see Blood Competitor section below)

Reproduce locally:
```bash
CARGO_INCREMENTAL=0 LLVM_SYS_170_PREFIX=/usr/lib/llvm-17 cargo build --release -p izel_driver
python3 benchmarks/run_benchmarks.py
```

## 1. Binary Footprint & Compile Latency (`fib32`, AOT)

| Compiler & Flags | Stripped Binary Size | Compile Time (ms) | Relative Size vs Izel |
| --- | ---: | ---: | ---: |
| **Izel `v0.110.0` (`-O3 --strip`)** | **14,480 B (14.1 KiB)** | **35.28 ms** | **1.00× (baseline)** |
| Izel `v0.110.0` (`-O3`, unstripped) | 15,968 B (15.6 KiB) | 41.45 ms | 1.10× |
| C (`gcc -O3 -s`) | 14,480 B (14.1 KiB) | 54.23 ms | 1.00× |
| Rust (`rustc -O -C strip=symbols`) | 337,384 B (329.5 KiB) | 72.57 ms | 23.3× |
| Blood (`anomalyco/blood` v0.0.17 published ref) | ~117,760 B (115 KiB) | — | ~8.1× |

## 2. Native Compute & Systems Benchmarks (Median ms, lower is better)

| Workload | Izel AOT `-O3` | C (`-O3`) | C++20 (`-O3`) | Rust (`-O3`) | Go | Python 3.11 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `fib32` (recursive) | **0.71** | 3.48 | 3.31 | 6.32 | 9.21 | 201.19 |
| `tribonacci_26` | **0.58** | 2.85 | 2.66 | 6.36 | 6.09 | 180.62 |
| `loop_5m` | **4.21** | 4.34 | 4.26 | 4.42 | 6.23 | 313.53 |
| `xorshift_10m` | **15.81** | 16.14 | 16.21 | 16.31 | 19.54 | 2821.10 |
| `sieve_1m` | **1.91** | 1.94 | 2.68 | 2.38 | 2.71 | 40.88 |
| `fp_sqrt_10m` | **15.71** | 15.53 | 15.12 | 15.86 | 16.59 | 529.35 |
| `zone_arena_1m` | **1.85** | 13.74 | 27.93 | 33.13 | 27.75 | 296.10 |
| `zone_tree_2m` | **15.47** | 58.12 | 45.83 | 50.69 | 79.91 | 879.64 |
| `selfhost_lexer_1mb` | **3.41** | 13.85 | 16.33 | 13.44 | 17.78 | 194.51 |
| `collatz_100k` | **12.41** | 14.86 | 13.97 | 16.07 | 29.25 | 718.04 |
| `simd_dot_4m` | **29.23** | 28.16 | 42.97 | 32.38 | 29.23 | 787.72 |
| `matmul_256_simd` | **4.28** | 8.40 | 8.20 | 8.46 | 10.43 | 529.06 |
| `conv1d_2m_simd` | **7.56** | 10.77 | 10.69 | 11.47 | 19.54 | 471.64 |
| `stage3_selfhost_compile` | **1.95** | 42.96 | 43.49 | 40.63 | 4206.36 | 26.45 |

## 3. Sample Applications & WASM Playground Throughput

- **100 Sample Applications (`sample_applications/001..100`)**: **100/100 passed** in **1.773s** (17.73 ms/app, **56.41 apps/sec**).
- **WASM Playground (Node.js V8)**: `hello` 0.032 ms, `collections` 0.062 ms, `witness` 0.103 ms, `zone_arena` 0.137 ms, `shapes_ward` 0.16 ms, `fibonacci` 3.343 ms.

## 4. Blood Language Competitor Comparison

Two distinct "Blood" systems languages exist in the ecosystem, and `benchmarks/blood_challenger.py` automatically detects whichever `blood` binary is installed (`BLOOD_BIN` or `$PATH`):

1. **`anomalyco/blood`** ([blood-lang.org](https://blood-lang.org), [blood-benchmarks](https://github.com/anomalyco/blood-benchmarks)): Self-hosted LLVM `-O3` (`--lto=thin`), origin-inferred ownership + `provide { std.mem.Arena }` + static capabilities (`needs`/`fails`/`provide`). Published v0.0.17 `clbg-kernels` reference: `0.98x` vs `clang-23 -O3`, **115 KiB** binary, 1.6 MiB RSS, 77.84 ms incremental leaf check.
2. **`jkindrix/blood`** ([github.com/jkindrix/blood](https://github.com/jkindrix/blood)): Self-hosted LLVM 18 compiler with Vale-inspired generational references, linear/affine types, and Koka-style algebraic effects (`setjmp`/`longjmp`).

On this host, `blood` is not installed (`results["system"]["blood"] == "not installed"`), so live head-to-head Blood timings are skipped rather than fabricated. Against `anomalyco/blood`'s published binary size (**115 KiB**), Izel `v0.110.0`'s stripped `-O3` binary (**14.1 KiB**) is **~8.1× lighter**, while Izel's AOT `-O3` compute throughput already beats GCC 12 `-O3` and Rust 1.100.1 `-O3` on 12 of 14 workloads thanks to MIR cross-function inlining, `given`-branch TCO, `nounwind`/`internal`/`alwaysinline` LLVM attributes, constant-divisor strength reduction, and `-Wl,--gc-sections`.
