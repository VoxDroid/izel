# Izel Sample Suite Capability Matrix

This matrix maps real, runtime-backed Izel language and standard-library capabilities directly to verified programs in `sample_applications/`.

| Capability | Backing Module / Compiler Feature | Representative Samples |
| --- | --- | --- |
| Heap `i32`/`u8` Buffers & Pointer Arithmetic | `std/mem` (`alloc`, `zero_alloc`, `free`, `read_i32`, `write_i32`, `read_u8`, `write_u8`) | `001`, `011`–`030`, `031`–`050`, `057`, `061`, `063`–`066`, `070`, `077`, `081`, `089`, `090` |
| Zone Arena Bump Allocation & Reset | `std/mem` (`zone_new`, `zone_alloc`, `zone_reset`, `zone_free`) | `091_zone_arena_bump_allocator.iz` |
| Lexical `zone` Scoped Blocks | `izel_parser` / `izel_mir` / `izel_llvm` `zone` | `092_lexical_zone_scope_lifetimes.iz`, `099_flow_tide_cooperative_tasks.iz`, `100_stage3_selfhost_crc_fib_verify.iz` |
| IEEE-754 `f64` Numerical Computing | `std/math` (`to_f64`, `sqrt`) + `std/mem` (`read_f64`, `write_f64`) | `010`, `051`–`054`, `058`–`060`, `086`–`088` |
| SIMD `f64` Vector & FIR Kernels | `std/math` (`simd_dot_f64`, `simd_conv1d4_f64`) | `055_simd_dot_product_cosine.iz`, `056_simd_fir_conv1d_filter.iz` |
| Byte-Level String Scanning & Parsing | `std/io` (`str_len`, `str_byte_at`) | `030`, `044`, `045`, `049`, `061`, `062`, `064`–`066`, `068`, `071`–`080` |
| Checked File & Hex-Byte I/O | `std/fs` (`write_checked`, `append`, `read_to_string_checked`, `remove`) + `std/io` (`read_file_bytes_hex`, `file_exists`) | `098_fs_roundtrip_hex_checksum.iz` |
| Validated `@proof` & Zero-Cost `Witness<T>` | `izel_typeck` / `izel_mir` `@proof` + `Witness<T>` | `095_witness_nonzero_safe_division.iz`, `096_witness_sorted_array_certificate.iz`, `097_witness_bounds_checked_slice.iz`, `100_stage3_selfhost_crc_fib_verify.iz` |
| Cooperative Concurrency (`flow forge` / `tide`) | IEP-007 `ZoneScheduler` + `flow forge` / `tide` | `099_flow_tide_cooperative_tasks.iz` |
| Self-Hosted Stage-3 Parity | `compiler/stage3/` + `tools/bootstrap/stage3_suite.sh` | `100_stage3_selfhost_crc_fib_verify.iz` |
