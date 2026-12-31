# 11. Self-Hosting Bootstrap & Benchmarks

## Stage-3 Fixed-Point Self-Hosting

Izel maintains a self-hosted compiler written in Izel (`compiler/izelc.iz`, `compiler/lexer.iz`, `compiler/parser.iz`) verified on every CI run to reach a **byte-for-byte Stage-3 fixed point** (`stage3 == stage4 == stage5`), with source integrity pinned in `tools/bootstrap/bootstrap_sources.sha256`.

## Optimization Pipeline (`v0.110.0`)

Izel's native compilation pipeline stacks **MIR-level** and **LLVM 17** optimizations:

1. **MIR Optimizer (`izel_opt` + `izel_mir`)**: Pre-inline simplification (`CopyProp`, `ConstFold`, `SCCP`, `JumpThread`, `AlgebraicSimplify`, `DCE`, `DSE`, `CfgSimplify`, `LICM`, `GVN`), cross-function `Inline::run_module` (with entry-trampoline resolution and strict integer-width type safety), `given`-branch tail-call optimization (`Tco`), and post-inline cleanup.
2. **LLVM 17 Codegen (`izel_codegen`)**: `nounwind` on all definitions and non-LLVM external declarations, `internal` linkage on non-`main` AOT helpers for aggressive IPO/dead-code elimination, `alwaysinline` + `internal` on bounds-checked AOT shape helpers, constant-divisor fast-path (`sdiv`/`udiv`/`srem`/`urem` without guard selects so LLVM strength-reduces and vectorizes), and `-O3` vectorization/unrolling/interleaving.
3. **Native Linking**: `-Wl,--gc-sections` and `-Wl,--as-needed` on Linux ELF (`-Wl,-dead_strip` on macOS) plus `--strip`.

## Live `v0.110.0` Benchmark Summary

Measured on `Intel(R) Xeon(R) 6985P-C` (`x86_64`):

- **Binary Footprint (`fib32`, `-O3 --strip`)**: **14,480 bytes (14.1 KiB)** in **35.28 ms** — matching GCC 12 `-O3 -s` byte-for-byte (while compiling 1.54× faster), **23.3× lighter** than Rust 1.100.1 (`337,384` B), and **~8.1× lighter** than `anomalyco/blood`'s published `115 KiB` binary.
- **Compute Throughput**: Izel AOT `-O3` beats GCC 12 `-O3`, C++20 `g++ 12 -O3`, Rust 1.100.1 `-O3`, Go 1.19.8, and Python 3.11.2 on 12 of 14 workloads (`fib32` 0.71 ms, `tribonacci_26` 0.58 ms, `zone_arena_1m` 1.85 ms, `selfhost_lexer_1mb` 3.41 ms, `matmul_256_simd` 4.28 ms, `conv1d_2m_simd` 7.56 ms).
- **Blood Competitor Tracking**: `benchmarks/blood_challenger.py` auto-detects both `anomalyco/blood` and `jkindrix/blood` for reproducible head-to-head runs whenever `blood` is installed.

See [`benchmarks/RESULTS.md`](../../benchmarks/RESULTS.md) for the complete 14-workload table and reproduction instructions.
