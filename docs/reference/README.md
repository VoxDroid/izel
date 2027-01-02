# Izel API & Toolchain Reference (`v1.0.0`)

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
| `izel_lint` | AST lint pass manager (`SnakeCaseForgeLint`, `EmptyForgeBodyLint`, `PascalCaseTypeLint`, `DuplicateParamLint`, `EmptyZoneLint`, `SelfAssignLint`, `UnreachableAfterGiveLint`, `BooleanComparisonLint`, `UnusedVariableLint`, `DeadImportLint`, `OverSpecifiedEffectLint`) |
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
- `izel add` / `izel remove` / `izel tree` / `izel lock` / `izel update` / `izel verify` / `izel audit` / `izel publish` / `izel repl` — manage dependencies, regenerate/verify `Izel.lock`, run security audits, run local publish dry-run validation, and launch the interactive REPL

## 4. Standard Library (`std`) Index

The 47 shipped standard-library modules under `std/*.iz` (`draw std/<module>`):

| Group | Modules |
|-------|---------|
| Core, Memory & Math | `std/bits`, `std/bytes`, `std/collections`, `std/graph`, `std/math`, `std/matrix`, `std/mem`, `std/rand`, `std/stats`, `std/str` |
| I/O, OS, CLI & UI | `std/args`, `std/audio`, `std/color`, `std/env`, `std/fs`, `std/glob`, `std/image`, `std/io`, `std/log`, `std/path`, `std/process`, `std/tui`, `std/ui` |
| Concurrency & Time | `std/datetime`, `std/sync`, `std/thread`, `std/time` |
| Networking & Web | `std/http`, `std/ip`, `std/net`, `std/url` |
| Encoding, Formats, Storage & Crypto | `std/archive`, `std/base64`, `std/compress`, `std/crypto`, `std/csv`, `std/hash`, `std/ini`, `std/json`, `std/markdown`, `std/regex`, `std/semver`, `std/sql`, `std/toml`, `std/uuid`, `std/xml`, `std/yaml` |

For full normative standard library signatures and language specification details, see:
- `docs/spec/appendix-c-stdlib.md`
- `docs/project_overview.md`
- `docs/book/`
