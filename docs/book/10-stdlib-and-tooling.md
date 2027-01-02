# 10. Standard Library & Developer Tooling

Izel ships with a 47-module zero-dependency standard library under `std/` and an integrated toolchain (`izelc`, `izel`, `izel-lsp`, `izel-fmt`, `izel-lint`, `izel-doc`) backed by a literal **100.00% nightly function/branch/line/region coverage gate**.

## Standard Library Modules (`std/*.iz`)

- **Core, Math & Memory (12)**: `std/io`, `std/str`, `std/bytes`, `std/bits`, `std/math`, `std/matrix`, `std/stats`, `std/graph`, `std/mem`, `std/collections`, `std/hash`, `std/rand`
- **Data Formats, Storage & Crypto (15)**: `std/json`, `std/toml`, `std/yaml`, `std/ini`, `std/xml`, `std/markdown`, `std/csv`, `std/sql`, `std/archive`, `std/compress`, `std/base64`, `std/regex`, `std/semver`, `std/uuid`, `std/crypto`
- **OS, Filesystem, CLI & UI (14)**: `std/args`, `std/env`, `std/fs`, `std/path`, `std/glob`, `std/process`, `std/log`, `std/time`, `std/datetime`, `std/tui`, `std/ui`, `std/color`, `std/image`, `std/audio`
- **Networking & Concurrency (6)**: `std/net`, `std/http`, `std/ip`, `std/url`, `std/sync`, `std/thread`

```iz
draw std/io
draw std/collections

forge main() -> int {
    println("Izel stdlib ready")
    give 0
}
```

## Compiler Driver (`izelc`)

```bash
izelc main.iz --run                    # JIT compile and execute via LLVM 17
izelc main.iz -O3 --strip -o app       # Stripped native AOT binary (14.1 KiB for fib32)
izelc main.iz --emit llvm-ir           # Inspect optimized LLVM 17 IR
izelc main.iz --emit doc-html          # Generate Glacial Monograph HTML API docs
izelc main.iz --test                   # Run native @test functions
```

## Package Manager (`izel`)

`izel` provides 19 operational subcommands for full project lifecycle management:

- **Workspace & Execution**: `izel new`, `izel build`, `izel run`, `izel test`, `izel bench`, `izel check`, `izel repl`, `izel clean`
- **Dependencies & Supply Chain**: `izel add`, `izel remove`, `izel update` (syncs `Izel.lock`), `izel lock`, `izel verify`, `izel tree`, `izel audit`, `izel publish` (local dry-run validation)
- **Code Quality & Docs**: `izel fmt`, `izel lint`, `izel doc`

## Editor & IDE Support

- **LSP (`izel_lsp`)**: Diagnostics, hover, go-to-definition, signature help, prefix-prioritized completions, code actions, semantic tokens, and VS Code-aligned CodeLens (`izel.runFile` / `izel.testFile`).
- **Grammars**: Tree-sitter (`tools/grammar/tree-sitter-izel`) with slash/colon `draw` paths and VS Code extension (`tools/grammar/vscode-izel`) with `/~ ... ~/` block comments.
