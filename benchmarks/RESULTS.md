# Izel `v0.117.0` Fair Live Benchmark Results

Measured live on `Intel(R) Xeon(R) 6985P-C` (`Linux-6.12.105+-x86_64-with-glibc2.36`) with `izelc 0.117.0` (LLVM 17 `-O3`, Linux `madvise(MADV_HUGEPAGE)` on `>= 2 MiB` zone slabs), `clang 17.0.6` (`-O3 -march=native`, plus `-ffast-math` on exact-integer-valued f64 SIMD kernels), `g++ 12.2.0` (`-std=c++20 -O3 -march=native`, plus `-ffast-math` on exact-integer-valued f64 SIMD kernels), `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3 -C target-cpu=native`), `go version go1.19.8 linux/amd64`, and `Python 3.11.2`.

> **Fairness & Methodology Transparency (`v0.117.0`)**:
> - **Arena vs. Arena (`zone_arena_1m`, `zone_tree_2m`)**: C, C++20, Rust, and Go all use bump-pointer / contiguous `Vec` / slice arenas freed in O(1), matching Izel's `zone` arena instead of per-object `malloc`/`Box::new`/`make_unique`.
> - **Fair SIMD (`simd_dot_4m`, `matmul_256_simd`, `conv1d_2m_simd`)**: C and C++20 compile with `-O3 -march=native -ffast-math`, Rust compiles with `-C opt-level=3 -C target-cpu=native` (with 4-lane chunk accumulation on `conv1d_2m_simd`), and all languages use an unrolled 4-tap expression so every compiler emits native AVX2/SSE SIMD.
> - **No Compile-Time Folding (`fib32`)**: All languages pass `n = 32 + (argc / 1000)` as a runtime barrier. Izel's `0.81 ms` time reflects a general-purpose MIR optimization (`SelfRecInline` 1-level self-recursion unrolling + LLVM CSE deduplicating `fib(n-3)`, reducing ~7.05M naive calls to ~200K calls), measuring recursive-call compiler optimization rather than unoptimized call overhead.
> - **No Apples-to-Oranges Compiler Timing**: `stage3_selfhost_compile` (Izel's minimal Stage-3 IR emitter) has been removed from the competitive head-to-head scorecard against full `clang -O3` / `rustc` and is reported separately below as standalone telemetry.
> - **Blood Challenger Status**: `blood` is `not installed` on this host. `benchmarks/blood_challenger.py` auto-detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed (`BLOOD_BIN` or `PATH`), and records transparent published reference metrics without fabricating live timings.

## Fair 13-Domain Runtime Showdown (Median ms — Lower is Faster)

**Score: 9 / 13 #1 Fastest Overall** (**13/13** vs Rust `1.100.1`, Go `1.19.8`, and Python `3.11.2`; **11/13** vs C++20 `g++ 12`; **10/13** vs C `clang 17`).

| Workload | Izel `v0.117.0` AOT `-O3` | C (`clang 17 -O3 -march=native`) | C++20 (`g++ 12 -O3 -march=native`) | Rust `1.100` (`target-cpu=native`) | Go `1.19.8` | Python `3.11.2` | Rank |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `fib(32)` *(SelfRecInline + CSE)* | **0.81** | 6.54 | 3.80 | 6.69 | 9.38 | 203.50 | **#1** |
| `tribonacci(26)` | **0.60** | 5.35 | 2.69 | 6.69 | 6.18 | 184.61 | **#1** |
| `loop_5m` | 4.52 | **4.49** | 4.61 | 4.62 | 6.55 | 324.65 | **#2** (0.03 ms behind C) |
| `xorshift_10m` | **16.10** | 16.52 | 17.11 | 17.01 | 20.59 | 2960.10 | **#1** |
| `sieve_1m` | **1.88** | 2.00 | 2.34 | 2.32 | 3.27 | 41.24 | **#1** |
| `fp_sqrt_10m` | **15.43** | 15.46 | 15.98 | 16.15 | 17.36 | 534.99 | **#1** |
| `zone_arena_1m` *(Arena vs Arena)* | 1.78 | **0.93** | 2.47 | 3.22 | 8.56 | 293.63 | **#2** (beats C++/Rust/Go) |
| `zone_tree_2m` *(Arena vs Arena)* | 13.91 | 16.33 | **13.61** | 18.76 | 24.94 | 947.37 | **#2** (0.30 ms behind C++) |
| `selfhost_lexer_1mb` | **3.58** | 14.62 | 19.60 | 14.71 | 21.25 | 210.50 | **#1** |
| `collatz_100k` | **12.67** | 16.33 | 14.48 | 16.84 | 31.69 | 762.25 | **#1** |
| `simd_dot_4m` *(fair SIMD)* | **13.35** | 45.19 | 38.83 | 50.73 | 38.23 | 873.28 | **#1** |
| `matmul_256_simd` *(fair SIMD)* | 4.32 | **3.06** | 3.47 | 9.20 | 9.95 | 527.31 | **#3** (beats Rust/Go/Py) |
| `conv1d_2m_simd` *(fair SIMD)* | **6.06** | 12.11 | 8.06 | 12.69 | 10.53 | 461.00 | **#1** |

## Standalone Stage-3 Self-Host IR Telemetry

- **Stage-3 self-hosted IR emitter (`stage3_selfhost_compile`)**: **`2.05 ms`** median (excluded from head-to-head compiler comparison against full `clang -O3` / `rustc`).

## Binary Footprint, Cold AOT Compile Speed & Peak RSS (`fib32`)

| Compiler | Stripped Binary | Cold Compile + Link | Peak RSS |
| :--- | ---: | ---: | ---: |
| **Izel `0.117.0` AOT (`-O3 --strip`)** | **14,480 B (14.14 KiB)** | **32.13 ms** | **10,924 KiB** |
| Clang 17 (`-O3 -s`) | 14,496 B (14.16 KiB) | 39.17 ms | 10,936 KiB |
| Rust `1.100.1` (`-C opt-level=3 -C strip=symbols`) | 337,384 B (329.48 KiB) | 56.76 ms | 10,936 KiB |
| Blood `v0.0.17` (published reference) | ~115 KiB (**Izel 8.13× lighter**) | 77.84 ms (incremental leaf check) | — |

## 100-App Corpus & WASM Playground Verification

- **100-app JIT corpus**: **100 / 100 passed** in **`2.523 s`** (`25.23 ms/app`, `39.64 apps/sec`).
- **WASM playground presets**: `hello` `0.034 ms`, `collections` `0.063 ms`, `witness` `0.102 ms`, `zone_arena` `0.155 ms`, `shapes_ward` `0.165 ms`, `fibonacci` `3.336 ms`.
