# Izel Runtime Standard Library (`std/`)

This directory contains the **live, runtime-backed standard library modules** loaded by `izelc` when programs execute `draw std/<module>`.

| Module | Backing | Key Provided Functions |
| --- | --- | --- |
| `std/io.iz` | Runtime C-ABI intrinsics | `print`, `print_int`, `println`, `println_int`, `println_f64`, `eprintln`, `str_len`, `str_byte_at`, `read_stdin*`, `read_file`, `write_file`, `append_file`, `remove_file`, `file_exists`, `list_dir*`, `read_file_bytes_hex`, `write_file_bytes_hex`, `native_argc`, `native_argv` |
| `std/mem.iz` | Runtime C-ABI intrinsics | `alloc`, `zero_alloc`, `free`, `read_i32`, `write_i32`, `read_u8`, `write_u8`, `read_f64`, `write_f64`, `zone_new`, `zone_alloc`, `zone_reset`, `zone_free` |
| `std/math.iz` | Runtime C-ABI, LLVM SIMD & pure Izel | `abs`, `sqrt`, `ceil`, `floor`, `to_f64`, `min`, `max`, `clamp`, `sign`, `is_even`, `is_odd`, `pow`, `gcd`, `lcm`, `simd_sum4`, `simd_dot4_at`, `simd_dot4_off`, `simd_dot_f64`, `simd_conv1d4_f64` |
| `std/fs.iz` | Wrapper over `std/io` | `read_to_string_checked`, `write_checked`, `append`, `remove`, `exists`, `list`, `list_structured` |
| `std/tui.iz` | Wrapper over `std/io` | `tui_line`, `tui_separator`, `tui_title`, `tui_metric`, `tui_progress`, `tui_alert` |
| `std/str.iz` | Wrapper over `std/io` intrinsics | `len`, `byte_at`, `is_empty`, `eq`, `starts_with`, `ends_with`, `contains`, `index_of`, `count_byte`, `is_ascii_whitespace`, `trim_start_offset`, `trim_end_offset`, `utf8_char_count` |
| `std/bits.iz` | Pure Izel bit operations | `bit_get`, `bit_set`, `bit_clear`, `bit_toggle`, `popcount`, `ctz`, `is_power_of_two`, `next_power_of_two`, `highest_bit` |
| `std/collections.iz` | Wrapper over `std/mem` intrinsics | `vec_new`, `vec_new_in_zone`, `vec_len`, `vec_cap`, `vec_is_empty`, `vec_push`, `vec_get`, `vec_set`, `vec_pop`, `vec_clear`, `vec_free`, `map_new`, `map_len`, `map_cap`, `map_put`, `map_contains`, `map_get_or`, `map_remove`, `map_free` |

> **Note:** For future language-specification API surface fixtures (not yet runtime-backed), see [`library/std/README.md`](../library/std/README.md).
