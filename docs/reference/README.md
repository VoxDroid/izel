# Izel API & Toolchain Reference

This directory is the canonical landing page for the Izel compiler, toolchain, and standard library reference.

## 1. Compiler & Toolchain Crates

| Crate | Responsibility |
|-------|----------------|
| `izel_span` | Source IDs, byte spans, and `SourceMap` line/column queries |
| `izel_session` | `Session` and `SessionOptions` compiler configuration |
| `izel_diagnostics` | Structured diagnostics (`error`, `warning`, source labels, human/JSON rendering) |
| `izel_lexer` | Incremental lexer, string/byte/raw/interpolated literal scanning |
| `izel_parser` | Lossless CST/AST parser, `echo` compile-time evaluator, temporal contracts |
| `izel_ast_lower` | AST lowering, macro expansion, `dual shape` elaboration, cascade lowering |
| `izel_resolve` | Lexical and module-level symbol resolution (`Resolver`, `Scope`) |
| `izel_typeck` | Hindley–Milner type inference, effect rows, witness/contract checking, overloads |
| `izel_hir` | High-level IR lowering and typed module representation |
| `izel_mir` | Control-flow MIR (`MirBody`), SSA lowering, and core optimization passes |
| `izel_borrow` | Ownership, borrow checking, and zone-escape analysis |
| `izel_opt` | `PassManager<MirBody>` orchestrating `ConstFold`, `Gvn`, `Sroa`, `Escape`, `Inline`, `Licm`, `PipelineFusion`, `Tco`, and `Dce` |
| `izel_codegen` | LLVM 17 IR generation via `inkwell`, `TargetMachine` native emission (`obj`, `asm`, `bin`), and MCJIT execution |
| `izel_driver` | `izelc` CLI driver coordinating compilation, emission stages, and JIT execution |
| `izel_fmt` | Deterministic source code formatter (`format_source`) |
| `izel_lint` | AST lint pass manager (`SnakeCaseForgeLint`, `EmptyForgeBodyLint`) |
| `izel_doc` | Documentation generator (`DocGenerator`) rendering HTML/Markdown module docs |
| `izel_lsp` | Language Server Protocol server (diagnostics, hover, completion, go-to-def, rename) |
| `izel_pm` | `izel` package manager supporting both native `Izel.toml` and Cargo layouts |
| `izel_std` | Standard library sources and runtime primitives |
| `izel_query` | Typed incremental query database |
| `izel_proc_macro` | Procedural macro and derive trait interfaces |

## 2. `izelc` Compiler CLI

- **Emission stages (`--emit`)**: `tokens`, `cst`, `ast`, `lint`, `doc`, `doc-html`, `hir`, `query-stats`, `mir`, `llvm-ir`, `obj`, `asm`, `bin`
- **Execution**: `--run` (MCJIT execution for the host target)
- **Optimization & Codegen**: `-O <0|1|2|3>`, `--lto`, `--strip`, `--target <triple>`, `--target-cpu <cpu>`, `--debug`
- **Language & Diagnostics**: `--no-std`, `--check-effects`, `--keep-witnesses`, `--error-format <human|json>`, `-o <path>`

## 3. `izel` Package Manager CLI

Native `Izel.toml` projects (and Cargo-layout projects) support:

- `izel new <name> [--bin|--lib|--workspace]` — scaffold a new project
- `izel build [--release] [--target <triple>]` — compile the project via `izelc`
- `izel run [-- <args>...]` — compile and execute with forwarded runtime arguments
- `izel check` — type-check and lower to MIR
- `izel test [filter]` — run project tests under `tests/` (or `src/`)
- `izel bench [filter]` — run benchmarks at `-O3` under `benches/` (or `src/`)
- `izel fmt [--check]` — format `.iz` sources with `izel_fmt`
- `izel lint` — run `izel_lint` diagnostics across `src/`
- `izel doc [--open]` — generate `target/doc/index.html` via `izel_doc`
- `izel clean` — remove `target/` build artifacts
- `izel add` / `izel remove` / `izel deps` / `izel audit` — manage and inspect `Izel.toml` dependencies

## 4. Standard Library (`std`) Index

| Module | Summary |
|--------|---------|
| `std::core` | No-alloc core types, memory primitives, and intrinsic traits |
| `std::prim` / `std::ops` / `std::cmp` | Primitive numeric/boolean methods, operator traits, ordering |
| `std::option` / `std::result` | Optional (`?T`) and fallible (`Result<T, E>`) combinators |
| `std::iter` | Lazy iterator traits and fusion-eligible combinators |
| `std::collections` | `Vec`, `HashMap`, `BTreeMap` |
| `std::fmt` | Formatting traits and string builders |
| `std::io` / `std::fs` / `std::os` / `std::env` | Buffered I/O, filesystem, OS process, and environment APIs |
| `std::math` / `std::hash` / `std::codec` | Numeric math helpers, hashing, and serialization codecs |
| `std::thread` / `std::sync` / `std::atomic` / `std::flow` | Threads, channels, atomics, and structured `flow`/`tide` concurrency |
| `std::witness` | Built-in refinement witnesses (`NonZero`, `InBounds`, `Sorted`) |
| `std::test` / `std::bench` | Unit testing assertions and micro-benchmark harness |

For full normative standard library signatures and language specification details, see:
- `docs/spec/appendix-c-stdlib.md`
- `docs/project_overview.md`
- `docs/book/`
