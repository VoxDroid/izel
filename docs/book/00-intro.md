# Introduction to Izel

**Izel** is a statically typed, ahead-of-time compiled systems programming language implemented in Rust and targeting **LLVM 17** and **WebAssembly**. It is designed for engineers who want predictable native performance without sacrificing explicit control over side effects, invariants, or memory reclamation.

## Why Izel Exists

Modern systems languages force a trade-off between ergonomics, static verification, and deterministic memory control:

- **Hidden side effects** make pure business logic difficult to test and reason about.
- **Runtime assertions** repeat the same invariant checks across function boundaries instead of proving properties once.
- **Manual allocation or stop-the-world GC** either leaks complexity into every signature or introduces unpredictable latency spikes.

Izel addresses all three directly in its grammar, type system, and MIR checker:

| Mechanism | Syntax | Guarantee | Runtime Overhead |
| :--- | :--- | :--- | :--- |
| **Algebraic Effects** | `forge f() -> i32 ! IO` | All side effects are explicit in signatures and discharged lexically via `handle` | Zero hidden global state |
| **Proof-Carrying Witnesses** | `@proof forge ... -> Witness<T>` | Invariants are constructed once and enforced statically at call sites | Zero (erased before LLVM codegen) |
| **Zone Memory Arenas** | `zone scratch { ... }` | Scoped arena allocations are bulk-reclaimed deterministically on scope exit | O(1) region exit |
| **Move & Borrow Checking** | `let ~x = ...` | Mutability is explicit (`~`) and MIR borrow checking aborts compilation on violations | Compile-time only |

## Compiler Pipeline Overview

Every `.iz` source file passes through a deterministic 22-crate compiler pipeline:

1. **Lexing & Parsing** (`izel_span`, `izel_lexer`, `izel_parser`, `izel_diagnostics`) — Produces lossless source spans and a strongly typed AST.
2. **Name Resolution & HIR Lowering** (`izel_resolve`, `izel_ast_lower`, `izel_hir`) — Resolves `ward` modules, `draw` imports, and `shape`/`scroll`/`weave` definitions.
3. **Type, Effect & Witness Checking** (`izel_typeck`, `izel_query`) — Performs bidirectional inference, effect row verification, and `@proof` witness validation backed by an incremental cycle-detecting query database.
4. **MIR Lowering, Borrow Checking & Optimization** (`izel_mir`, `izel_borrow`, `izel_opt`) — Lowers HIR to control-flow graphs, enforces ownership/borrowing rules (including inside `ward` blocks), and runs constant folding, DCE, inlining, LICM, TCO, SROA, and GVN.
5. **LLVM 17 Codegen & Tooling** (`izel_codegen`, `izel_driver`, `izel_lsp`, `izel_fmt`, `izel_lint`, `izel_doc`, `izel_pm`) — Emits native LLVM IR/JIT executables or runs the frontend inside WebAssembly.

## First Complete Program

```iz
draw std/io

forge main() -> int {
    println("Hello from Izel v0.107.0")
    give 0
}
```

Compile and execute natively with `izelc`:

```bash
izelc examples/hello.iz --run
```
