<p align="center">
  <a href="https://voxdroid.github.io/izel/">
    <img src="docs/assets/readme_banner.png" alt="Izel Programming Language — Glacial Monograph Banner" width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://voxdroid.github.io/izel/"><img src="https://img.shields.io/badge/website-voxdroid.github.io%2Fizel-1B68CE?style=flat-square" alt="Website" /></a>
  <a href="https://voxdroid.github.io/izel/playground/"><img src="https://img.shields.io/badge/playground-WASM%20Live-0F1B2E?style=flat-square" alt="WASM Playground" /></a>
  <a href="https://github.com/VoxDroid/izel/releases/tag/v0.4.0"><img src="https://img.shields.io/badge/release-v0.4.0-1B68CE?style=flat-square" alt="Release v0.4.0" /></a>
  <a href="https://github.com/VoxDroid/izel/actions"><img src="https://img.shields.io/badge/coverage-100%25%20LCOV-0F1B2E?style=flat-square" alt="100% LCOV Coverage" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-475569?style=flat-square" alt="MIT License" /></a>
</p>

---

**Izel** is a statically typed, ahead-of-time compiled systems programming language implemented in Rust, targeting **LLVM 17** and **WebAssembly**. It unifies lexical algebraic effect rows, zero-cost proof-carrying witnesses, and deterministic region-scoped zone arenas in a single 22-crate compiler toolchain.

**[Website](https://voxdroid.github.io/izel/)** &middot; **[The Izel Book](https://voxdroid.github.io/izel/docs/)** &middot; **[Normative Spec](https://voxdroid.github.io/izel/spec/)** &middot; **[100 Examples](https://voxdroid.github.io/izel/examples/)** &middot; **[WASM Playground](https://voxdroid.github.io/izel/playground/)** &middot; **[Research Monograph (PDF)](https://voxdroid.github.io/izel/papers/Izel_Technical_Monograph_v0.3.0.pdf)** &middot; **[Monograph (DOCX)](https://voxdroid.github.io/izel/papers/Izel_Technical_Monograph_v0.3.0.docx)**

---

## Core Language Mechanisms

<table>
  <tr>
    <td width="33%" align="center" valign="top">
      <img src="docs/assets/plate_effects.png" alt="Fig. 01 — Algebraic Effects" width="100%" />
      <br />
      <strong>01 · Algebraic Effects</strong>
      <br />
      <sub>Track side effects in signatures (<code>! IO</code>) and discharge capabilities cleanly with lexical <code>handle</code> blocks.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <img src="docs/assets/plate_witness.png" alt="Fig. 02 — Proof-Carrying Witnesses" width="100%" />
      <br />
      <strong>02 · Proof Witnesses</strong>
      <br />
      <sub>Construct <code>Witness&lt;T&gt;</code> proofs via <code>@proof</code> functions to enforce invariants statically with zero runtime cost.</sub>
    </td>
    <td width="33%" align="center" valign="top">
      <img src="docs/assets/plate_zones.png" alt="Fig. 03 — Zone Memory Arenas" width="100%" />
      <br />
      <strong>03 · Zone Arenas</strong>
      <br />
      <sub>Allocate short-lived graphs in lexical <code>zone</code> regions with O(1) deterministic reclamation and MIR borrow checking.</sub>
    </td>
  </tr>
</table>

### Quick Syntax Preview

```iz
draw std/io

shape DemoWitness {}

@proof forge prove_shape() -> Witness<DemoWitness> {
    Witness::<DemoWitness>::new()
}

forge verified_metric(n: i32, _w: Witness<DemoWitness>) -> i32 {
    give n - 3
}

forge main() -> int {
    let w = prove_shape()
    println_int(verified_metric(103, w))
    give 0
}
```

---

## Compiler & Toolchain Architecture

Every compilation phase lives in its own isolated Rust crate with **100.00% LCOV line coverage**:

| Stage | Crates | Responsibility |
| :--- | :--- | :--- |
| **01 · Frontend** | `izel_span`, `izel_lexer`, `izel_parser`, `izel_diagnostics` | Lossless source spans, tokenization, recursive-descent AST, `DiagnosticBag` & rich span rendering |
| **02 · Semantic & HIR** | `izel_ast_lower`, `izel_hir`, `izel_resolve`, `izel_typeck`, `izel_query` | Ward/module resolution, bidirectional type inference, effect rows, witness checking, incremental cycle-detecting query DB |
| **03 · MIR & Analysis** | `izel_mir`, `izel_borrow`, `izel_opt` | Control-flow graph lowering, move/borrow enforcement across wards, constant folding, DCE, inlining, LICM, TCO, SROA, GVN |
| **04 · Codegen & Tooling** | `izel_codegen`, `izel_driver`, `izel_lsp`, `izel_fmt`, `izel_lint`, `izel_doc`, `izel_pm` | LLVM 17 native codegen, CLI driver (`izelc`), Language Server, formatter, multi-pass AST linter, Markdown/HTML doc generator, package manager |

---

## Prerequisites & Build

- **Rust toolchain** (workspace default in `rust-toolchain.toml`)
- **LLVM 17** (`llvm-config`, `clang`, `lld`) and `cmake`

```bash
# macOS setup
brew install llvm@17 cmake

# Validate system dependencies & build workspace
bash tools/ci/check_system_deps.sh
bash tools/ci/with_llvm_env.sh cargo build --workspace
```

### Compile, Run, and Format

```bash
# Compile and execute natively via LLVM 17
bash tools/ci/with_llvm_env.sh cargo run -p izel_driver -- examples/hello.iz --run

# Format an Izel source file
cargo run -p izel_driver -- fmt examples/hello.iz

# Run a verified sample application
bash tools/ci/with_llvm_env.sh cargo run -p izel_driver -- sample_applications/001_budget_forecast_calculator.iz --run

# Create and build a package with izel_pm
cargo run -p izel_pm -- new demo --bin
cd demo && ../target/debug/izel build
```

---

## Validation & Quality Gates

```bash
pre-commit run --all-files
cargo fmt --all -- --check
bash tools/ci/with_llvm_env.sh cargo clippy --workspace --all-targets -- -D warnings
bash tools/ci/with_llvm_env.sh cargo test --workspace
```

---

## Examples & 100 Sample Applications

- **Feature examples** (`examples/`): [`examples/README.md`](examples/README.md) — includes `showcase_pipeline.iz`, `advanced_witness_pipeline.iz`, `advanced_zone_arena.iz`, `advanced_shapes_ward.iz`, `effects_valid.iz`, `contracts_valid.iz`, `witness_valid.iz`, `zones_valid.iz`, and negative diagnostic fixtures (`borrow_error.iz`, `move_error.iz`).
- **100 Sample Applications** (`sample_applications/`): Practical finance, operations, engineering, planning, and `std/tui` programs verified with `izelc --run`. Start with [`sample_applications/README.md`](sample_applications/README.md) or browse them online at **[voxdroid.github.io/izel/examples](https://voxdroid.github.io/izel/examples/)**.

---

## Browser Playground (WASM)

Live static WASM playground: **[https://voxdroid.github.io/izel/playground/](https://voxdroid.github.io/izel/playground/)**

Build and run locally with `/api/run` JIT execution:

```bash
cd tools/playground
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked
npm install
npm run build:wasm
npm run serve
```

### `std/io` Runtime Cookbook

```iz
draw std/io

forge main() -> int {
    let payload = try_read_file("input.txt")

    given io_last_status_ok() {
        println(payload)
        free_str(payload)
        give 0
    }

    free_str(payload)
    println(io_last_error_kind_name())
    give 1
}
```

Binary-safe hex roundtrip:

```iz
draw std/io

forge main() -> int {
    write_file_bytes_hex("blob.bin", "000102ff")
    let encoded = read_file_bytes_hex("blob.bin")
    println(encoded)
    free_str(encoded)
    give 0
}
```

---

## Stage-3 Fixed-Point Self-Hosting (v0.4.0)

Izel's pure-Izel compiler ([`compiler/izelc.iz`](compiler/izelc.iz), 1,522 lines) compiles itself to native LLVM IR and links standalone executables via `native_link_ll`, achieving **bit-for-bit fixed-point convergence** between Stage-3 and Stage-4:

| Stage | Compiler | Input | Output | Verification |
| :--- | :--- | :--- | :--- | :--- |
| **Stage 1 → 2** | Rust `izelc -O3` | `compiler/izelc.iz` | `izelc_stage2` (native ELF) | Compiles multi-function Izel + runtime |
| **Stage 2 → 3** | `izelc_stage2` | `compiler/izelc.iz` | `stage3.ll` + `izelc_stage3` (39 KB) | 1,176 statements compiled |
| **Stage 3 → 4** | `izelc_stage3` | `compiler/izelc.iz` | `stage4.ll` + `izelc_stage4` (39 KB) | **SHA-256 bit-for-bit identical to `stage3.ll`** |

Reproduce the full Stage-1 → Stage-4 fixed-point verification locally:

```bash
bash tools/bootstrap/self_host_bootstrap.sh --execute
```

---

## Live Benchmarks (v0.4.0)

Measured back-to-back on `Intel(R) Xeon(R) 6985P-C` (2 vCPUs, Linux x86_64) via [`benchmarks/run_benchmarks.py`](benchmarks/run_benchmarks.py) (raw data in [`benchmarks/results.json`](benchmarks/results.json), full breakdown in [`benchmarks/RESULTS.md`](benchmarks/RESULTS.md)) — **11/14 #1 Fastest Overall across 7 Languages (Izel, C, C++20, Rust, Go, Nim, Python)**:

<p align="center">
  <img src="docs/assets/benchmark_chart.png" alt="Izel 7-Language 14-Domain Live Benchmark Chart" width="960">
</p>

| Domain / Benchmark | Izel (`-O3`) | C (`clang 17`) | C++20 (`g++ 12`) | Rust (`1.100`) | Go (`1.19`) | Nim (`1.6`) | Python 3.11 | Rank |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **01 · Recursion (fib32)** | **0.72 ms** | 6.34 ms | 3.64 ms | 6.39 ms | 9.58 ms | 6.45 ms | 194.0 ms | **#1 · 5.06× vs next fastest** |
| **02 · Int Loop (5M)** | **4.32 ms** | 4.54 ms | 4.37 ms | 4.76 ms | 6.05 ms | 10.26 ms | 309.0 ms | **#1 across all 7** |
| **03 · Bitwise PRNG (10M)** | **15.95 ms** | 16.39 ms | 16.62 ms | 16.25 ms | 19.90 ms | 17.10 ms | 2930.2 ms | **#1 across all 7** |
| **04 · Prime Sieve (1M)** | **2.03 ms** | 2.06 ms | 2.28 ms | 2.42 ms | 2.51 ms | 3.91 ms | 30.5 ms | **#1 across all 7** |
| **05 · FP64 Sqrt (10M)** | **15.58 ms** | 15.56 ms | 15.57 ms | 15.78 ms | 16.85 ms | 21.13 ms | 540.7 ms | **#3** (1.00× of #1) |
| **06 · Zone Arena (1M)** | **0.56 ms** | 12.84 ms | 31.67 ms | 32.48 ms | 27.88 ms | 21.63 ms | 273.5 ms | **#1 · 22.93× vs next fastest** |
| **07 · SIMD f64x4 Dot (4M)** | **45.98 ms** | 43.88 ms | 54.77 ms | 45.13 ms | 34.60 ms | 68.31 ms | 753.8 ms | **#4** (0.75× of #1) |
| **08 · Self-Host Lexer (1MB)** | **2.37 ms** | 13.21 ms | 15.61 ms | 12.90 ms | 17.38 ms | 14.37 ms | 177.6 ms | **#1 · 5.44× vs next fastest** |
| **09 · Collatz (100k)** | **12.35 ms** | 15.96 ms | 14.79 ms | 16.53 ms | 30.48 ms | 31.30 ms | 732.4 ms | **#1 · 1.20× vs next fastest** |
| **10 · Stage-3 Compiler → IR** | **1.67 ms** | 16.95 ms | 45.08 ms | 35.52 ms | 3936.96 ms | 206.70 ms | 20.0 ms | **#1 · 10.15× vs next fastest** |
| **11 · 3-Way Rec (trib26)** | **0.54 ms** | 5.19 ms | 2.84 ms | 6.53 ms | 6.46 ms | 6.43 ms | 165.9 ms | **#1 · 5.26× vs next fastest** |
| **12 · Zone Binary Tree (2.6M)** | **14.27 ms** | 59.89 ms | 58.72 ms | 46.66 ms | 102.18 ms | 73.80 ms | 756.1 ms | **#1 · 3.27× vs next fastest** |
| **13 · SIMD Matmul (256×256)** | **4.19 ms** | 8.51 ms | 8.91 ms | 8.63 ms | 10.55 ms | 34.31 ms | 511.0 ms | **#1 · 2.03× vs next fastest** |
| **14 · SIMD FIR Conv1D (2M)** | **9.22 ms** | 9.04 ms | 12.89 ms | 9.31 ms | 21.65 ms | 11.01 ms | 398.5 ms | **#2** (0.98× of #1) |

**100-App Suite (compile + JIT)**: **1.165 s** (100/100 passing · **11.65 ms/app** · **85.83 apps/sec**).

## Documentation, Editor Support & Assets

- **Online Documentation**: [The Izel Book](https://voxdroid.github.io/izel/docs/) &middot; [Normative Spec](https://voxdroid.github.io/izel/spec/)
- **Repository Docs**: `docs/book/`, `docs/spec/`, `docs/reference/`, `docs/project_overview.md`
- **VS Code Extension**: `tools/grammar/vscode-izel` (`npm install && npm run package`)
- **Blender Asset Pipeline**: All 2D icons and architectural studio plates are reproducibly generated via `blender --background --python tools/assets/render_blender_assets.py -- --mode all --out docs/assets`


## Academic & Technical Foundations

Izel's design synthesizes established results from programming-language theory and systems compilation:

- **Algebraic Effects & Handlers**: G. Plotkin & M. Pretnar, *Handlers of Algebraic Effects* (ESOP 2009) — [PDF](https://homepages.inf.ed.ac.uk/gdp/publications/Effect_Handlers.pdf); D. Leijen, *Type Directed Compilation of Row-Typed Algebraic Effects* (POPL 2017) — [Microsoft Research](https://www.microsoft.com/en-us/research/publication/type-directed-compilation-row-typed-algebraic-effects/).
- **Proof-Carrying Code**: G. C. Necula, *Proof-Carrying Code* (POPL 1997) — [PDF](https://homes.cs.washington.edu/~mernst/teaching/6.893/readings/necula-popl97.pdf).
- **Region-Based Memory Management**: M. Tofte & J.-P. Talpin, *Region-Based Memory Management* (Information and Computation 132(2), 1997) — [PDF](https://web.cs.ucla.edu/~palsberg/tba/papers/tofte-talpin-iandc97.pdf); D. Grossman et al., *Region-Based Memory Management in Cyclone* (PLDI 2002) — DOI `10.1145/512529.512563`.
- **Ownership & Alias Safety**: R. Jung et al., *RustBelt: Securing the Foundations of the Rust Programming Language* (POPL 2018) — [PDF](https://people.mpi-sws.org/~dreyer/papers/rustbelt/paper.pdf).
- **LLVM & WebAssembly Backends**: C. Lattner & V. Adve, *LLVM: A Compilation Framework for Lifelong Program Analysis & Transformation* (CGO 2004) — [LLVM](https://llvm.org/pubs/2004-01-30-CGO-LLVM.html); A. Haas et al., *Bringing the Web up to Speed with WebAssembly* (PLDI 2017) — [Google Research](https://research.google/pubs/bringing-the-web-up-to-speed-with-webassembly/).

For the full technical study, compiler metrics, and formal evaluation, download the **[Izel Technical Monograph (PDF)](https://voxdroid.github.io/izel/papers/Izel_Technical_Monograph_v0.3.0.pdf)** or **[Word Edition (DOCX)](https://voxdroid.github.io/izel/papers/Izel_Technical_Monograph_v0.3.0.docx)**.

## License

MIT — see [LICENSE](LICENSE).
