# 10. Standard Library & Toolchain

Izel `v0.110.0` ships with a batteries-included standard library (**32 modules** under `std/`), a unified compiler (`izelc`), a package manager (`izel` with **19 subcommands**), an LSP server (`izel_lsp`), formatter (`izel_fmt`), linter (`izel_lint`), doc generator (`izel_doc`), and editor grammars (VS Code TextMate + Tree-sitter).

## Standard Library Modules (`std/`)

Import modules with `draw std/<module>`:

- **Core & Memory**: `std/prelude`, `std/mem`, `std/ptr`, `std/alloc`, `std/slice`, `std/option`, `std/result`, `std/cmp`, `std/ops`, `std/iter`, `std/convert`, `std/fmt`, `std/hash`
- **Collections & Text**: `std/collections`, `std/vec`, `std/map`, `std/set`, `std/str`, `std/bytes`, `std/json`, `std/regex`
- **Math & SIMD**: `std/math`, `std/simd`, `std/rand`
- **I/O, OS & Networking**: `std/io`, `std/fs`, `std/path`, `std/env`, `std/process`, `std/time`, `std/net`, `std/http`
- **Concurrency**: `std/thread`, `std/sync`

## Compiler CLI (`izelc`)

```bash
izelc main.iz --run                # Compile & run via LLVM 17 JIT
izelc main.iz -O3 -o app           # Native AOT binary with -O3 + --gc-sections
izelc main.iz -O3 --strip -o app   # Stripped native AOT binary (~14.1 KiB)
izelc main.iz --emit-llvm          # Emit optimized LLVM IR
izelc main.iz --test               # Run @test functions
izelc main.iz --bench              # Run @bench functions
```

## Package Manager (`izel`)

`izel` manages `Izel.toml` manifests and `Izel.lock` (v2 SHA-256) lockfiles:

- **Project lifecycle**: `izel init`, `izel new`, `izel build`, `izel run`, `izel test`, `izel bench`, `izel check`, `izel clean`
- **Dependencies & verification**: `izel add`, `izel remove`, `izel lock`, `izel verify`, `izel vendor`, `izel tree`, `izel update`, `izel publish`
- **Developer tooling**: `izel fmt`, `izel lint`, `izel doc`

## Editor & IDE Support

- **LSP (`izel_lsp`)**: Diagnostics, hover, go-to-definition, find-references, cross-file rename, priority-sorted completions, semantic tokens, and inlay hints.
- **Grammars**: `tools/grammar/vscode-izel/` (TextMate + `~` / `/~ ... ~/` comment config) and `tools/grammar/tree-sitter-izel/` (full CST grammar including slash/string `draw` paths).
