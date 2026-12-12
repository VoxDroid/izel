# Ownership, Mutability, and Borrowing

Izel enforces memory safety at compile time in the MIR borrow checker (`izel_borrow`) without requiring a tracing garbage collector.

## Immutable by Default, Explicit Mutability (`~`)

Bindings declared with `let` are immutable by default. To mutate a binding or call mutating methods on a collection, mark it explicitly with the tilde prefix (`~`):

```iz
draw std/io
draw std::collections::*

forge main() -> int {
    let fixed = 10
    let ~counter = fixed
    counter = counter + 5

    let ~items = Vec::new()
    items.push(counter)
    println_int(items.len())
    give 0
}
```

## Move Semantics and Borrow Enforcement

Non-copy resources have a single owner. Assigning or passing an owned value transfers ownership (a **move**). Attempting to use a value after it has been moved, or mutating a value while an active borrow exists, causes `izelc` to report a borrow check error and abort compilation with a non-zero exit code:

```iz
// Rejected by izel_borrow (see examples/move_error.iz and examples/borrow_error.iz)
// Compilation aborts before LLVM codegen.
```

### Checking Across `ward` Boundaries

The borrow checker traverses both top-level `forge` items and functions nested inside `ward` modules. Any borrow violation anywhere in the compilation unit halts code generation cleanly after optional `--emit mir` inspection.

## Ownership Rules Summary

| Rule | Description |
| :--- | :--- |
| **Single Owner** | Every owned allocation has exactly one lexical owner at any program point. |
| **Explicit Mutation** | Reassignment or mutable borrowing requires a `~` binding. |
| **Aliasing Discipline** | Either multiple shared borrows or one exclusive mutable borrow may be active at a time. |
| **Deterministic Cleanup** | Owned runtime buffers (such as `read_file` or `to_str`) are released explicitly via `free_str`, or bulk-reclaimed inside a `zone`. |

## Inspecting MIR Locally

You can inspect the lowered MIR control-flow graph produced before borrow checking and optimization:

```bash
izelc examples/advanced_zone_arena.iz --emit mir
```
