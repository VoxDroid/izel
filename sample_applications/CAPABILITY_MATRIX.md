# Capability Matrix

This matrix maps core Izel language features to the exact hand-crafted programs in `sample_applications/` where they are demonstrated and JIT-verified.

| Izel Language Capability | Verified Applications |
| --- | --- |
| Immutable (`let`) and mutable (`let ~x`) bindings, integer & basis-point arithmetic | `001`–`100` (all 100 programs) |
| Conditional branching (`given` / `else`) and multi-tier progressive schedules | `001`, `004`, `021`, `029`, `031`, `061`–`064`, `082` |
| Iterative simulation loops (`while`) and convergence solvers | `001`–`003`, `005`, `007`, `012`–`013`, `015`, `018`, `021`, `023`–`024`, `028`–`032`, `043`–`044`, `051`–`060`, `068`, `071`, `073`, `083`, `087`, `089` |
| `shape` composite data structures and move-safe function boundaries | `010`, `011`, `016`, `022`, `027`, `069`, `100` |
| Proof-carrying invariants (`@proof forge` and erased `Witness<T>`) | `010`, `016`, `069`, `100` |
| Deterministic region-scoped memory (`zone <name> { ... }`) | `033`, `100` |
| Numerical algorithms (Newton-Raphson `isqrt`, hypergeometric `choose(n, k)`, BM25, Erlang traffic, cubic wind power) | `007`, `031`, `049`, `052`, `059`, `078` |
| Deterministic PRNG simulations (LCG packet loss & RPG pity-timer loot tables) | `044`, `053` |
| Terminal ASCII dashboards & operational alert streams (`println`, `println_int`, `eprintln`) | `001`, `016`–`017`, `032`–`040`, `042`, `077`, `085`, `098`, `100` |

## Verification Standard

All 100 applications are verified end-to-end with `izelc <file> --run` (LLVM 17 JIT execution, exit code `0`, audited outputs).
