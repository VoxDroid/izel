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
| `std/collections.iz` | Wrapper over `std/mem` intrinsics | `vec_new`, `vec_new_in_zone`, `vec_len`, `vec_cap`, `vec_is_empty`, `vec_push`, `vec_get`, `vec_set`, `vec_pop`, `vec_clear`, `vec_free`, `map_new`, `map_len`, `map_cap`, `map_put`, `map_contains`, `map_get_or`, `map_remove`, `map_put_str`, `map_contains_str`, `map_get_str_or`, `map_remove_str`, `map_free` |
| `std/env.iz` | Runtime C-ABI intrinsics | `env_get`, `env_has`, `env_has_bool`, `env_set`, `env_set_ok`, `env_unset`, `env_unset_ok`, `env_cwd`, `env_temp_dir`, `env_free_str`, `env_argc`, `env_argv` |
| `std/path.iz` | Pure Izel over `std/io` string intrinsics | `path_is_sep`, `path_is_abs`, `path_is_rel`, `path_trimmed_len`, `path_basename_offset`, `path_dirname_len`, `path_ext_offset`, `path_has_ext`, `path_stem_len`, `path_is_hidden`, `path_depth` |
| `std/hash.iz` | Pure Izel deterministic hashing | `fnv1a_32_init`, `fnv1a_32_step`, `fnv1a_32_str`, `djb2_str`, `sdbm_str`, `hash_i32`, `hash_combine`, `hash_str_nonneg` |
| `std/time.iz` | Runtime C-ABI intrinsics | `time_now_secs`, `time_mono_ms`, `time_mono_us`, `time_sleep_ms`, `time_elapsed_ms`, `time_elapsed_us`, `time_sleep_ok`, `time_secs_to_ms`, `time_ms_to_us` |
| `std/rand.iz` | Runtime `xorshift64*` & pure Izel PRNG | `rand_seed`, `rand_seed_ok`, `rand_next`, `rand_next_nonneg`, `rand_range`, `rand_bool`, `lcg32_next`, `xorshift32_next` |
| `std/json.iz` | Pure Izel RFC 8259 validator & inspector | `json_is_valid`, `json_find_key_value`, `json_has_key`, `json_get_int_or`, `json_get_bool_or`, `json_get_str_offset`, `json_get_str_len`, `json_array_len`, `json_object_len` |
| `std/bytes.iz` | Pure Izel over `std/io` string intrinsics | `bytes_is_ascii_digit`, `bytes_is_ascii_alpha`, `bytes_is_ascii_hex`, `bytes_to_ascii_lower`, `bytes_to_ascii_upper`, `bytes_hex_nibble_val`, `bytes_hex_nibble_char`, `bytes_hex_is_valid`, `bytes_hex_decode_byte`, `bytes_eq_const_time`, `bytes_find_byte`, `bytes_count_byte`, `bytes_starts_with`, `bytes_ends_with`, `bytes_pack_u16_be`, `bytes_pack_u16_le`, `bytes_pack_u32_be`, `bytes_pack_u32_le`, `bytes_unpack_u16_hi`, `bytes_unpack_u16_lo` |
| `std/csv.iz` | Pure Izel RFC 4180 CSV validator & inspector | `csv_is_valid`, `csv_row_count`, `csv_field_count`, `csv_field_is_quoted`, `csv_field_offset`, `csv_field_len`, `csv_field_get_int_or` |
| `std/base64.iz` | Pure Izel RFC 4648 Base64 & Base64URL validator & decoder | `b64_char_val`, `b64_url_char_val`, `b64_is_std_char`, `b64_is_url_char`, `b64_encode_char`, `b64_url_encode_char`, `b64_encoded_len`, `b64_is_valid`, `b64_decoded_len`, `b64_decode_byte_at` |
| `std/url.iz` | Pure Izel RFC 3986 URL & percent-encoding inspector | `url_is_unreserved`, `url_is_scheme_char`, `url_pct_is_valid`, `url_pct_decoded_len`, `url_pct_decode_byte_at`, `url_scheme_len`, `url_has_authority`, `url_host_offset`, `url_host_len`, `url_port`, `url_path_offset`, `url_query_offset`, `url_fragment_offset` |
| `std/semver.iz` | Pure Izel SemVer 2.0.0 validator, parser & comparator | `semver_is_valid`, `semver_major`, `semver_minor`, `semver_patch`, `semver_prerelease_offset`, `semver_has_prerelease`, `semver_build_offset`, `semver_has_build`, `semver_compare`, `semver_is_compatible` |
| `std/uuid.iz` | Pure Izel RFC 9562 / RFC 4122 UUID validator & inspector | `uuid_is_valid`, `uuid_is_compact_valid`, `uuid_is_nil`, `uuid_is_max`, `uuid_version`, `uuid_variant`, `uuid_byte_at`, `uuid_eq`, `uuid_compare` |
| `std/toml.iz` | Pure Izel TOML v1.0.0 subset validator & key/section inspector | `toml_is_valid`, `toml_section_count`, `toml_key_count`, `toml_has_section`, `toml_has_key`, `toml_find_value_offset`, `toml_find_value_len`, `toml_find_in_section`, `toml_get_int_or`, `toml_get_bool_or` |
| `std/glob.iz` | Pure Izel linear-space glob & path-aware wildcard matcher | `glob_is_valid`, `glob_match`, `glob_match_nocase`, `glob_match_path`, `glob_has_meta`, `glob_literal_prefix_len`, `glob_star_count`, `glob_is_exact` |

> **Note:** For future language-specification API surface fixtures (not yet runtime-backed), see [`library/std/README.md`](../library/std/README.md).
