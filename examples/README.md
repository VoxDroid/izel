# Izel Language Examples

This directory contains runnable programs, compiler-pipeline fixtures, and intentional negative diagnostic examples for the Izel toolchain (`izelc`).

## Quick Run

```bash
# Run an example via LLVM MCJIT
izelc examples/showcase_pipeline.iz --run

# Inspect MIR or LLVM IR
izelc examples/hello.iz --emit mir
izelc examples/hello.iz --emit llvm-ir
```

## Categories

### 1. Runnable End-to-End Examples (`izelc <file> --run`)

| File | Demonstrates |
| :--- | :--- |
| `v1_https_rest_cli.iz` | **v1.0.0 Dogfood**: HTTPS/HTTP JSON REST CLI with automatic RAII cleanup (zero manual `free()`) |
| `v1_native_gui_calculator.iz` | **v1.0.0 Dogfood**: 2D software framebuffer calculator with labeled 4×4 keypad, chained ops & event loop |
| `v1_json_http_server.iz` | **v1.0.0 Dogfood**: Multi-request JSON HTTP/1.1 loopback server + client (`200` / `404`) with automatic RAII |
| `v0119_all_in_one_mega_showcase.iz` | All-in-one showcase exercising `std/sql`, `std/image`, `std/audio`, `std/archive`, `std/graph`, `std/color`, `std/markdown` |
| `native_win32_ui_demo.iz` | Native Win32 GUI window via `bridge "C"` FFI + `std/ui` layout helpers |
| `native_x11_ui_demo.iz` | Native X11 GUI window via `bridge "C"` FFI + `std/ui` layout helpers |
| `hello.iz` | Basic `std/io` `println`, variables, and `forge main()` |
| `getting_started.iz` | Minimal `forge` function and arithmetic |
| `showcase_pipeline.iz` | `@requires`/`@ensures` contracts, `pure forge`, `while` loops, `zone`, and `std/io` |
| `advanced_shapes_ward.iz` | Structured `shape` records and `ward` module organization |
| `advanced_witness_pipeline.iz` | Multi-witness `@proof` gating with `Witness<T>` |
| `advanced_zone_arena.iz` | Scoped `zone` arena allocation with `std/mem` |
| `bitwise_xorshift_hash.iz` | Bitwise Xorshift PRNG & mixing kernel |
| `cascade_errors.iz` | Error propagation (`!`) and contextual fallback (`or "..."`) |
| `contracts_valid.iz` | Valid `@requires` and `@ensures` contract annotations |
| `effects_valid.iz` | Effect-annotated `!io` functions |
| `fp_sqrt_harmonic.iz` | `f64` square-root harmonic accumulation via `std/math` |
| `selfhost_lexer_bench.iz` | Byte-scanning lexer kernel over `std/io` strings |
| `shape.iz` | `shape` structs and `scroll` enums |
| `sieve_primes.iz` | Heap-allocated Sieve of Eratosthenes (`std/mem`) |
| `simd_dot_product.iz` | SIMD `f64` dot-product kernel (`std/math`) |
| `test_lex.iz` | Lexer token coverage (strings, numbers, operators) |
| `traits_test.iz` | `weave` trait & associated type bounded iteration |
| `witness_valid.iz` | Valid `Witness<T>` refinement type usage |
| `zone_arena_stress.iz` | High-throughput `zone_new`/`zone_alloc`/`zone_reset` arena stress benchmark |
| `zones_valid.iz` | Scoped `zone` blocks |

### 2. Front-End, Type-Check & MIR Pipeline Fixtures (`izelc <file> --emit mir`)

These fixtures exercise syntax, type checking, HIR/MIR lowering, and static analysis for features whose full runtime/heap layouts are still being expanded:

| File | Demonstrates |
| :--- | :--- |
| `collections_test.iz` | `Vec`, `HashMap`, and `BTreeMap` standard collection APIs |
| `duality_types.iz` | `dual shape` symmetric codec/roundtrip elaboration |
| `iter_test.iz` | Pipeline operator (`|>`) and `std::iter` combinators |
| `memory_zones.iz` | Linked node allocation inside a `zone` arena |
| `temporal_constraints.iz` | Temporal & resource state constraints |
| `test_syntax.iz` | `ward` modules, `weave` traits, `branch` matching, string interpolation |
| `witness_builtins.iz` | Built-in `NonZero<T>`, `InBounds`, and `Sorted` witnesses |

### 3. Intentional Diagnostic & Negative Examples

These files intentionally trigger compiler diagnostics (borrow checker, effect system, witness gating, async rules, or trait coherence) to demonstrate static safety checks:

| File | Expected Diagnostic |
| :--- | :--- |
| `async_test.iz` | `tide` operator rejected outside `flow forge` (`bad_tide`) |
| `borrow_error.iz` | Borrow checker conflict diagnostic |
| `coherence_test.iz` | Overlapping/orphan `weave` implementation check |
| `effect_test.iz` | Unhandled `[IO]` effect in pure context |
| `effects.iz` | Effect row mismatch diagnostic |
| `move_error.iz` | Use-after-move borrow checker diagnostic |
| `test_effects.iz` | Undeclared effect propagation error |
| `witness_test.iz` | `Witness<T>` construction outside `raw`/proof scope |
