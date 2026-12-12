# Izel Sample Applications Tutorial

This guide walks through 7 representative programs from `sample_applications/` to show how real Izel code uses heap buffers, SIMD floating-point kernels, lexical zones, validated `@proof` witnesses, file I/O, and IEP-007 cooperative concurrency.

## 1. Heap Buffers & Sieve Algorithms (`001_sieve_of_eratosthenes.iz`)
`001_sieve_of_eratosthenes.iz` draws `std/io` and `std/mem`, allocates a zero-initialized byte bitmap with `zero_alloc(limit + 1)`, marks composites with `write_u8`, and reads back prime counts, twin primes, and prime gaps before calling `free(flags)`.

```bash
./target/debug/izelc --run sample_applications/001_sieve_of_eratosthenes.iz
```

## 2. Iterative Sorting & Invariant Checks (`011_quicksort_lomuto_partition.iz`)
`011_quicksort_lomuto_partition.iz` implements an iterative stack-based Quicksort over `i32` buffers using `read_i32` / `write_i32`, verifying both sorted order and element-sum conservation after sorting 64 pseudo-random keys.

## 3. SIMD Floating-Point Kernels (`055_simd_dot_product_cosine.iz`)
`055_simd_dot_product_cosine.iz` populates two 64-element `f64` vectors with `write_f64`, computes dot products and L2 norms via `simd_dot_f64` and `sqrt`, and verifies `0.000000` discrepancy against a scalar reference loop.

## 4. Zone Arena Bump Allocation (`091_zone_arena_bump_allocator.iz`)
`091_zone_arena_bump_allocator.iz` creates a reusable 16 KiB arena with `zone_new(16384)`, runs 5 allocation/verification epochs calling `zone_reset(arena)` between phases, and releases the arena once with `zone_free(arena)`.

## 5. Validated `@proof` Witnesses (`095_witness_nonzero_safe_division.iz`)
`095_witness_nonzero_safe_division.iz` guards `safe_div` with `Witness<NonZeroDivisor>`. Zero divisors are rejected before division, and `@proof forge certify_nonzero` validates `divisor != 0` before minting the zero-cost witness token.

## 6. Cooperative Concurrency (`099_flow_tide_cooperative_tasks.iz`)
`099_flow_tide_cooperative_tasks.iz` demonstrates IEP-007 structured concurrency: `flow forge` tasks execute inside lexical `zone` scopes and suspend/await via `tide` (enforced by the type checker to appear only inside `flow forge` bodies).

## 7. Stage-3 Self-Hosted Parity (`100_stage3_selfhost_crc_fib_verify.iz`)
`100_stage3_selfhost_crc_fib_verify.iz` combines Fibonacci, Euclidean GCD, modular checksum mixing inside a `zone`, and a `Witness<ParityCertified>` token, compiling identically under both the Rust reference compiler (`izelc --run`) and the self-hosted Stage-3 compiler (`tools/bootstrap/stage3_suite.sh`).
