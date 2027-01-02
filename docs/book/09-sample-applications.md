# 9. Sample Applications

This chapter introduces the `sample_applications/` suite.

## What You Get

The suite contains 100 numbered applications (`001` to `100`) that model practical domains:

- calculators and forecasting workflows,
- operations and planning use cases,
- monitoring and risk-style reports,
- terminal GUI-style dashboards via `draw std/tui`.

## Core Workflow

Use compile mode as the primary validation path:

```bash
bash tools/ci/with_llvm_env.sh cargo run -p izel_driver -- sample_applications/001_sieve_of_eratosthenes.iz
```

This runs the end-to-end compiler path and emits LLVM IR.

## Validate The Full Suite

```bash
for f in sample_applications/[0-9][0-9][0-9]_*.iz; do
  bash tools/ci/with_llvm_env.sh cargo run -p izel_driver -- "$f" || break
done
```

## Tutorial And Categorized Index

- `sample_applications/README.md`
- `sample_applications/TUTORIAL.md`

## Runtime Coverage Note

Control-flow lowering for `while`, `loop`, `each`, `break`, and `next` is implemented across HIR
and MIR and validated by runtime and MIR tests. The sample suite is designed to remain
compile-first reliable.


> **Verified in `v1.0.0` (baseline `v0.113.0`–`v1.0.0`)**: All **100/100** sample applications (`sample_applications/001..100`) pass under `izelc --run` in **1.787s** (17.87 ms/app, 55.96 apps/sec).
