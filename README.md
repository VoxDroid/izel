<p align="center">
  <a href="https://voxdroid.github.io/izel/">
    <img src="docs/assets/readme_banner.png" alt="Izel Programming Language — Glacial Monograph Banner" width="100%" />
  </a>
</p>

<p align="center">
  <a href="https://voxdroid.github.io/izel/"><img src="https://img.shields.io/badge/website-voxdroid.github.io%2Fizel-1B68CE?style=flat-square" alt="Website" /></a>
  <a href="https://voxdroid.github.io/izel/playground/"><img src="https://img.shields.io/badge/playground-WASM%20Live-0F1B2E?style=flat-square" alt="WASM Playground" /></a>
  <a href="https://github.com/VoxDroid/izel/releases/tag/v0.3.0"><img src="https://img.shields.io/badge/release-v0.3.0-1B68CE?style=flat-square" alt="Release v0.3.0" /></a>
  <a href="https://github.com/VoxDroid/izel/actions"><img src="https://img.shields.io/badge/coverage-100%25%20LCOV-0F1B2E?style=flat-square" alt="100% LCOV Coverage" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-475569?style=flat-square" alt="MIT License" /></a>
</p>

---

**Izel** is a statically typed, ahead-of-time compiled systems programming language implemented in Rust, targeting **LLVM 17** and **WebAssembly**. It unifies lexical algebraic effect rows, zero-cost proof-carrying witnesses, and deterministic region-scoped zone arenas in a single 22-crate compiler toolchain.

**[Website](https://voxdroid.github.io/izel/)** &middot; **[The Izel Book](https://voxdroid.github.io/izel/docs/)** &middot; **[Normative Spec](https://voxdroid.github.io/izel/spec/)** &middot; **[100 Examples](https://voxdroid.github.io/izel/examples/)** &middot; **[WASM Playground](https://voxdroid.github.io/izel/playground/)**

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

## Documentation, Editor Support & Assets

- **Online Documentation**: [The Izel Book](https://voxdroid.github.io/izel/docs/) &middot; [Normative Spec](https://voxdroid.github.io/izel/spec/)
- **Repository Docs**: `docs/book/`, `docs/spec/`, `docs/reference/`, `docs/project_overview.md`
- **VS Code Extension**: `tools/grammar/vscode-izel` (`npm install && npm run package`)
- **Blender Asset Pipeline**: All 2D icons and architectural studio plates are reproducibly generated via `blender --background --python tools/assets/render_blender_assets.py -- --mode all --out docs/assets`

## License

MIT — see [LICENSE](LICENSE).
