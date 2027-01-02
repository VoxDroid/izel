# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [1.0.0] - 2027-01-02

### Release Overview
`v1.0.0` is Izel's first stable general-purpose release across all five everyday-readiness pillars: deterministic automatic RAII/Drop memory management, bidirectional expression type inference and generic `Type::Param` structural unification, hardened OS `curl` HTTPS/TLS + cross-platform software framebuffer 2D UI canvas & event queue + owned-value stdlib ergonomics, bundled `ld.lld`/`lld-link` discovery with C-driver `-fuse-ld` integration and MSVC/clang fallback, and three zero-manual-`free()` dogfood applications (`examples/v1_https_rest_cli.iz`, `examples/v1_native_gui_calculator.iz`, `examples/v1_json_http_server.iz`).

### Pillar 1 — Deterministic Automatic RAII & Drop
- Added scope-tracked MIR drop lowering for allowlisted owned heap-allocating stdlib calls (`concat`, `trim`, `replace`, `to_lower`, `to_upper`, `slice`, `vec_new`, `map_new`, `strmap_new`, `https_*`, `fs_read_text`, `json_get_str`, `str_join2`, `str_repeat`, etc.) with automatic cleanup across block exits, early `give`, `break`/`next`, and variable reassignments.
- Added user-defined `<Shape>_drop` RAII hooks and ownership move transfer between tracked bindings.

### Pillar 2 — Bidirectional Type Inference & Generic Unification
- Expanded type inference across `let` bindings, `given`/`else` expressions, `f64` arithmetic, and generic `Type::Param` structural unification at `forge` call sites without redundant type annotations.

### Pillar 3 — Everyday Stdlib Ergonomics (HTTPS/TLS, 2D UI Canvas & Owned APIs)
- Added HTTPS/TLS client helpers (`https_request`, `https_get`, `https_post_json`, `http_get_url` in `std/http.iz`) implemented via hardened OS `curl` TLS integration (using the platform's native TLS stack — Schannel/WinHTTP on Windows, SecureTransport/LibreSSL on macOS, OpenSSL/GnuTLS on Linux) with CRLF/flag-injection validation, stdin body piping (`--data-binary @-`), and enforced 16 MiB response size caps on both plaintext HTTP and OS `curl` HTTPS paths.
- Added cross-platform software framebuffer canvas and event queue APIs (`ui_window_open`, `ui_window_clear`, `ui_window_fill_rect`, `ui_window_draw_text` with full ASCII 5×7 font, `ui_window_present`, `ui_window_push_event`, `ui_window_poll_event`, `ui_window_get_pixel`, `ui_window_close`, `ui_win_event_kind`/`x`/`y` in `std/ui.iz`) alongside native Win32/X11 `bridge "C"` windowing helpers.
- Added ergonomic owned-value wrappers (`fs_read_text`, `fs_write_text`, `fs_append_text`, `json_get_str`, `json_get_int`, `json_obj_join`, `str_join2`, `str_repeat`) and registered all 24 new symbols in `izel_lsp`.

### Pillar 4 — Full AOT Runtime Linking (`libizel_rt.a`) & Bundled Linker Packaging
- Extracted the full C-ABI runtime (`izel_rt`, 116 exported `izel_*` functions + 18 `_iz_*` aliases — 134 C-ABI symbols total, including `ZoneScheduler`) into a static library (`libizel_rt.a` / `izel_rt.lib`) linked automatically by `izelc --emit bin`, giving AOT binaries full parity with JIT across `std/http`, `std/ui`, `std/fs`, `std/net`, `std/io`, `std/env`, `std/time`, `std/rand`, `std/proc`, `std/sync`, `std/thread`, and `std/str`.
- Added automatic bundled `ld.lld` (Linux), `ld64.lld` (macOS), and `lld-link.exe` (Windows) discovery in `izel_codegen` with Unix `cc -fuse-ld=lld` driver integration and MSVC/`clang` fallback, plus mandatory linker + `libizel_rt` packaging and AOT smoke tests in `release.yml`.

### Pillar 5 — Zero-Manual-`free()` Dogfood Apps & Stability Freeze
- Shipped three end-to-end zero-manual-`free()` dogfood apps (`examples/v1_https_rest_cli.iz`, `examples/v1_native_gui_calculator.iz`, `examples/v1_json_http_server.iz`) verified in CI.
- Upgraded `IZEL_RUNTIME_ABI_VERSION` to `1.0.0` and verified Stage-3 fixed-point self-hosting (`stage3.ll == stage4.ll == stage5.ll`) and 100.00% F/B/L/R coverage.

## [0.119.0] - 2027-01-01

### Release Overview
`v0.119.0` delivers the second all-in-one, zero-dependency standard library and native UI mega-wave: expanding Izel from **40 → 47 runtime-backed standard library modules**, adding **+14 native Win32/X11 windowing, DPI, framebuffer, and button-grid hit-test helpers** to `std/ui.iz`, shipping **two zero-dependency native OS UI demos** (`examples/native_win32_ui_demo.iz` and `examples/native_x11_ui_demo.iz`) powered by unmangled `bridge "C"` FFI, registering the full new API surface in `izel_lsp`, and preserving literal **100.00% F/B/L/R** nightly coverage.

### Expanded `std/ui.iz` (+14 Native Win32/X11 Windowing, DPI & Hit-Test Helpers)
- **DPI & Aspect-Ratio Geometry**: Added `ui_dpi_scale`, `ui_dpi_unscale`, and `ui_window_aspect_x1000` for resolution-independent native window layouts.
- **XRGB Framebuffer & Grid Hit-Testing**: Added `ui_canvas_pack_xrgb` (0x00RRGGBB pixel packing for Win32 DIBs and X11 `XImage` buffers) and `ui_hit_button_grid` (O(1) pointer hit-testing over button grids such as calculators, keypads, and toolbars).
- **Native Win32 & X11 Constants**: Added `ui_win32_cw_usedefault`, `ui_win32_sw_show`, `ui_win32_mb_ok`, `ui_win32_bs_pushbutton`, `ui_x11_exposure_mask`, `ui_x11_key_press_mask`, `ui_x11_button_press_mask`, `ui_x11_structure_notify_mask`, and `ui_x11_default_event_mask`.

### 7 New Zero-Dependency Standard Library Modules (40 → 47 Modules)
- **`std/sql.iz`** — Zero-dependency SQL query builder & identifier sanitizer (`sql_ident_is_safe`, `sql_escape_quotes`, `sql_quote_str`, `sql_select_all`, `sql_select_where_eq`, `sql_insert_2`, `sql_delete_where_eq`, `sql_is_read_only`).
- **`std/image.iz`** — Pure-Izel RGBA8 framebuffer primitives (`img_byte_size`, `img_pixel_offset`, `img_set_rgba`, `img_get_r`/`g`/`b`/`a`, `img_fill_rect`, `img_draw_hline`, `img_draw_vline`, `img_invert_rgb`, `img_luma_u8`, `img_ppm_header_bytes`).
- **`std/audio.iz`** — PCM audio DSP & WAV framing (`audio_sample_count`, `audio_pcm16_bytes`, `audio_wav_header_size`, `audio_wav_pcm16_file_size`, `audio_clamp_f64`, `audio_f64_to_i16`, `audio_i16_to_f64`, `audio_mix_sample`, `audio_gain_sample`, `audio_lerp_sample`, `audio_square_wave`, `audio_saw_wave`, `audio_triangle_wave`, `audio_rms_f64`, `audio_peak_f64`).
- **`std/archive.iz`** — TAR/USTAR & ZIP binary container primitives (`tar_block_size`, `tar_round_up_block`, `tar_data_blocks`, `tar_single_file_archive_size`, `tar_header_checksum`, `tar_is_ustar_magic`, `zip_is_local_header`, `zip_is_central_dir`, `zip_is_eocd`, `archive_crc16_ccitt`).
- **`std/graph.iz`** — Adjacency-matrix graph algorithms (`graph_adj_offset`, `graph_set_edge`, `graph_has_edge`, `graph_out_degree`, `graph_in_degree`, `graph_edge_count`, `graph_bfs_distance`, `graph_is_reachable`).
- **`std/color.iz`** — Color-space math & WCAG accessibility (`color_hex_digit`, `color_parse_hex6`, `color_pack_rgb`, `color_unpack_r`/`g`/`b`, `color_srgb_luma_x1000`, `color_contrast_x100`, `color_wcag_aa`, `color_wcag_aaa`, `color_invert_rgb`, `color_mix_rgb`, `color_cmyk_k_pct`).
- **`std/markdown.iz`** — Lightweight Markdown analyzer & classifier (`md_heading_level`, `md_is_heading`, `md_is_fence`, `md_is_hr`, `md_is_blockquote`, `md_is_list_item`, `md_is_task_checked`, `md_is_task_unchecked`, `md_is_table_row`, `md_count_headings`, `md_count_fences`).

### Native Win32 & X11 UI Demos + Live Mega Showcase
- **`examples/native_win32_ui_demo.iz`** — Native Windows GUI demo combining `std/ui.iz` DPI/grid/theme/hit-test helpers with unmangled `bridge "C"` Win32 `user32.dll` declarations (`GetSystemMetrics`, `MessageBoxA`, `ShowWindow`, `DestroyWindow`). Verified `--emit obj` exports `T main` with zero `_iz_` extern mangling.
- **`examples/native_x11_ui_demo.iz`** — Native Linux/BSD X11 GUI demo combining `std/ui.iz` XRGB/event-mask/grid helpers with unmangled `bridge "C"` `libX11` declarations (`XOpenDisplay`, `XDefaultScreen`, `XCreateSimpleWindow`, `XMapWindow`, `XFlush`, `XCloseDisplay`), with headless `DISPLAY` detection via `std/env.iz`.
- **`examples/v0119_all_in_one_mega_showcase.iz`** — End-to-end live-executed showcase verifying all 8 `v0.119.0` modules (`std/ui`, `std/sql`, `std/image`, `std/audio`, `std/archive`, `std/graph`, `std/color`, `std/markdown`) together under JIT execution.

### Compiler, LSP & Verification
- Wired all 7 new stdlib modules and expanded `std/ui.iz` into `crates/izel_std/src/lib.rs`, `crates/izel_std/tests/test_std.rs` (47 runtime-backed modules), `crates/izel_lsp/src/lib.rs` (full hover, completion, signature help, and auto-import), and `std/README.md`.
- Verified `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, all `izel_std` & `izel_lsp` tests (84/84 passing), and literal **100.00% Regions / Functions / Lines / Branches** coverage.

## [0.118.0] - 2027-01-01

### Release Overview
`v0.118.0` is an all-in-one, zero-dependency standard library and UI mega-wave that expands Izel from **33 → 40 runtime-backed standard library modules**, grows `std/ui.iz` from 23 → **55+ cross-platform UI & layout helpers**, registers the entire new API surface in `izel_lsp` for instant hover/completion/auto-import support, and upgrades the automated GitHub Release workflow so every release publishes detailed, structured release notes directly from `CHANGELOG.md`.

### Expanded `std/ui.iz` (55+ Zero-Dependency UI, Theme, Layout & Event Helpers)
- **Color Math & Theme Palettes**: Added `ui_color_lerp`, `ui_color_darken`, `ui_color_lighten`, `ui_color_luminance`, `ui_color_is_dark`, and built-in dark/light theme presets (`ui_theme_dark_bg`, `ui_theme_dark_surface`, `ui_theme_dark_text`, `ui_theme_dark_accent`, `ui_theme_light_bg`, `ui_theme_light_surface`, `ui_theme_light_text`, `ui_theme_light_accent`).
- **Rect Geometry & Flex/Stack Layout**: Added `ui_rect_area`, `ui_rect_is_empty`, `ui_rect_inset_xy`, `ui_rect_clamp_x`, `ui_rect_clamp_y`, `ui_hstack_item_x`, `ui_vstack_item_y`, and `ui_flex_span` alongside existing grid, centered, and button-grid helpers.
- **Stateful Widget & Event Primitives**: Added focus traversal (`ui_focus_next`, `ui_focus_prev`), scroll clamping (`ui_scroll_clamp`), slider ratios (`ui_slider_ratio`, `ui_slider_value_at`), toggle flipping (`ui_toggle_flip`), packed event encoding/decoding (`ui_event_pack`, `ui_event_kind`, `ui_event_code`), and expanded Win32 (`WM_SIZE`, `WM_PAINT`, `WM_LBUTTONUP`, `WM_MOUSEMOVE`, `WM_MOUSEWHEEL`, `WM_TIMER`, `WS_VISIBLE`, `WS_CHILD`, `BS_PUSHBUTTON`) plus X11 (`X11_KEY_PRESS`, `X11_BUTTON_PRESS`, `X11_EXPOSE`, `X11_CONFIGURE_NOTIFY`) constants.

### 7 New Zero-Dependency Standard Library Modules (33 → 40 Modules)
- **`std/log.iz`** — Structured leveled logging (`LOG_TRACE` through `LOG_FATAL`, `log_level_name`, `log_should_emit`, `log_emit`, `log_kv`, `log_kv_int`, and shorthand helpers `log_info`, `log_warn`, `log_error`, `log_debug`).
- **`std/ini.iz`** — INI and `.env` configuration parser with section/key counting (`ini_section_count`, `ini_key_count`), syntax validation (`ini_is_valid`), section-aware value lookup (`ini_get`, `ini_has_key`), and typed getters (`ini_get_int`, `ini_get_bool`).
- **`std/yaml.iz`** — Lightweight zero-dependency YAML subset parser supporting indentation levels (`yaml_indent_level`), comment stripping, sequence & mapping detection (`yaml_is_seq_item`, `yaml_is_mapping`, `yaml_key_count`), scalar lookups (`yaml_get`, `yaml_has_key`), and typed getters (`yaml_get_int`, `yaml_get_bool`).
- **`std/xml.iz`** — XML/HTML tag scanner & structural validator (`xml_is_well_formed`, `xml_tag_count`, `xml_has_tag`, `xml_text_offset`, `xml_text_len`, `xml_attr_offset`, `xml_attr_len`, `xml_needs_escape`).
- **`std/compress.iz`** — Pure-Izel compression & integrity primitives: byte-buffer RLE encoding/decoding (`rle_encoded_size`, `rle_encode`, `rle_decode`), compression ratio telemetry (`compress_ratio_permille`), LZ77 match-length scanner (`lz_match_len`), and RFC 1950 Adler-32 checksum (`adler32_buf`).
- **`std/stats.iz`** — Pure-Izel `f64` statistics & analytics: `stats_sum_f64`, `stats_mean_f64`, `stats_min_f64`, `stats_max_f64`, `stats_range_f64`, `stats_variance_f64`, `stats_stddev_f64`, `stats_zscore`, `stats_covariance_f64`, `stats_pearson_f64`, linear regression (`stats_linreg_slope_f64`, `stats_linreg_intercept_f64`), and SIMD-accelerated `stats_cosine_sim_f64`.
- **`std/matrix.iz`** — Pure-Izel linear algebra & geometry: 2D/3D vector operations (`vec2_dot`, `vec2_len`, `vec2_dist`, `vec3_dot`, `vec3_len`, `vec3_cross_x/y/z`), 2×2 determinant/trace (`mat2_det`, `mat2_trace`), and row-major `f64` matrix identity, transpose, multiply, trace, and Frobenius norm (`mat_identity_f64`, `mat_transpose_f64`, `mat_mul_f64`, `mat_trace_f64`, `mat_frobenius_f64`).

### Tooling, Examples, Release Infrastructure & Verification
- **LSP & Stdlib Surface Registration**: Registered all 7 new modules and expanded `std/ui.iz` in `crates/izel_std/src/lib.rs`, `crates/izel_std/tests/test_std.rs`, `crates/izel_lsp/src/lib.rs` (hover signatures & completions), and `std/README.md`.
- **End-to-End Showcase**: Added `examples/all_in_one_stdlib_showcase.iz` exercising all 8 modules (`ui`, `log`, `ini`, `yaml`, `xml`, `compress`, `stats`, `matrix`) together under `izelc --run`.
- **Automated Detailed Release Notes**: Upgraded `.github/workflows/release.yml` to extract the active `## [X.Y.Z]` section from `CHANGELOG.md` and publish it directly as the GitHub Release body via `body_path`.
- **Quality & Coverage**: Full workspace `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, all workspace unit & integration tests, playground tests, and literal **100.00% Functions / Branches / Lines / Regions** coverage verified on modified crates (`izel_std`, `izel_lsp`).

## [0.117.0] - 2027-01-01

### Fixed
- **Nightly CI Fuzz Workspace**: Added `[workspace]` to `crates/izel_lexer/fuzz/Cargo.toml` and `exclude = ["crates/izel_lexer/fuzz"]` to root `Cargo.toml`, resolving the 5-day Nightly CI failure in `cargo fuzz run lexer_fuzz`.
- **Windows FFI Symbol Mangling & `--emit obj` Entrypoint**: Added `HirBridge` / `HirItem::Bridge` in `izel_hir` and unmangled `bridge "C"` LLVM declarations and calls in `izel_codegen` so external symbols like `GetCursorPos` or `abs` link cleanly without `_iz_` prefixes; `--emit obj` now exports the C `main` wrapper automatically.
- **Windows Linker Auto-Discovery & Actionable Diagnostics**: `izel_codegen` now auto-discovers `clang`, `gcc`, `cc`, LLVM, MSYS2, and Visual Studio MSVC `cl.exe` (via `vswhere.exe`) on Windows, supports MSVC `cl.exe` linker flags, and prints a clear error naming the missing linker and `IZEL_CC` override instead of raw `"program not found"`.

### Added
- **64-Bit Pointer & `i64` Memory Intrinsics**: Added `mem_read_i64`, `mem_write_i64`, `mem_read_ptr`, `mem_write_ptr`, `mem_ptr_to_int`, and `mem_int_to_ptr` in `izel_codegen` and `std/mem.iz` so FFI handles and 64-bit pointers can be stored directly without splitting into two 32-bit integers.
- **Zero-Dependency `std/ui.iz` (33rd Runtime Module, +23 Helpers)**: Added `std/ui.iz` (rect/point geometry, hit-testing, inset/padding, centered/grid/button-grid layout math, RGB color packing, and Win32 message/window-style/hit-test constants) with LSP completions and verified `examples/ui_calculator_layout.iz`.
- **Safety Checks On by Default**: Enabled effect checking and contract checking by default in `izel_session` and `izel_driver`, adding `--no-check-effects` and `--no-check-contracts` opt-out flags while keeping `--check-effects` / `--check-contracts` for backwards compatibility.
- **Zone-Scoped String Ergonomics**: Added `str_zone_copy` and `str_zone_concat` to `std/str.iz` so temporary strings allocate inside a `zone` arena and release in O(1) via `zone_free` without manual `str_free`.

### Benchmarks & Fairness
- **Fair 13-Domain Runtime Suite**: Upgraded `zone_arena_1m` and `zone_tree_2m` to true Arena-vs-Arena comparisons, enabled `-O3 -march=native -ffast-math` / `-C target-cpu=native` + 4-tap unrolling on SIMD kernels, added runtime `argc` barriers to `fib32` with transparent `SelfRecInline` + LLVM CSE documentation, and separated `stage3_selfhost_compile` (`2.05 ms`) as standalone telemetry.
- **Live Results**: **9/13 #1 overall** (**13/13** vs Rust `1.100`, Go `1.19.8`, Python `3.11.2`; **11/13** vs C++20 `g++ 12`; **10/13** vs C `clang 17`); stripped `fib32` AOT **`14,480 B` (14.14 KiB)** in **`32.13 ms`** (**8.13× lighter** than Blood's published `115 KiB` reference); **100/100 sample apps passing** in `2.523 s`.

## [0.116.0] - 2027-01-01

### Added
- **Everyday `std/csv` Builders & Field Extraction (+6 helpers)**: Added `csv_field_get_str`, `csv_field_get_str_or`, `csv_escape_field`, `csv_join_row2`, `csv_join_row3`, and `csv_has_header` to `std/csv.iz` for zero-boilerplate RFC 4180 CSV reading, header checks, and row generation.
- **Everyday `std/args` CLI Flag & Positional Helpers (+4 helpers)**: Added `args_has_any_flag`, `args_flag_value`, `args_flag_int_or`, and `args_positional_get` to `std/args.iz` for ergonomic `--flag value` / `-f` CLI parsing.
- **Everyday `std/env` Typed Config Helpers (+2 helpers)**: Added `env_get_int_or` and `env_get_bool_or` to `std/env.iz` for Python/Rust-grade typed environment configuration defaults.
- **Everyday `std/time` Duration & Deadline Helpers (+6 helpers)**: Added `time_ms_to_secs`, `time_us_to_ms`, `time_mins_to_secs`, `time_hours_to_secs`, `time_days_to_secs`, and `time_deadline_expired` to `std/time.iz`.
- **LSP Completions, WASM Playground & Runnable Example**: Registered all 18 new stdlib signatures in `crates/izel_lsp/src/lib.rs`, rebuilt `tools/playground/pkg/izel_playground_bg.wasm` to `v0.116.0`, added `examples/everyday_data_cli_workflow.iz` (verified live in JIT), and expanded `std/README.md` & `docs/book/12-everyday-izel-cookbook.md`.

### Benchmarks & Verification
- **Live 14-Domain Benchmarks**: **12/14 #1 overall** (**14/14 clean sweep** vs C++20/Go/Python, 13/14 vs Rust, 12/14 vs C); `fib32` stripped AOT **`14,480 B` (14.14 KiB)** in **`41.15 ms`** (**8.13× lighter** than Blood's published `115 KiB` reference); **100/100 sample apps passing** in `2.746 s`.
- **Coverage & Hygiene**: Verified **literal 100.00% F/B/L/R** workspace nightly coverage, zero clippy warnings, and all 18 release manifests synced to `0.116.0`.

## [0.115.0] - 2026-12-31

### Added
- **Linux Transparent Huge Pages (`MADV_HUGEPAGE`) for Large Zone Arenas (`izel_codegen`)**: `zone_arena_new` now issues `madvise(page_ptr, thp_len, MADV_HUGEPAGE)` on Linux for arena slabs `>= 2 MiB` (with `get_madvise`, `KNOWN_C_SYMBOLS`, and JIT global mapping wired cleanly under `#[cfg(target_os = "linux")]`). Reclaimed **#1 overall on `simd_dot_4m`** (`19.02 ms` vs Go `36.47 ms`, Rust `46.00 ms`, C `48.00 ms`, C++ `70.35 ms`) and pushed Izel to a **14/14 clean sweep over C++20, Go, and Python**!
- **Everyday `std/json` Builders & String Extraction**: Added 8 ergonomic helpers to `std/json.iz` — `json_get_str_or`, `json_escape`, `json_quote`, `json_kv_str`, `json_kv_int`, `json_kv_bool`, `json_obj_wrap`, and `json_arr_wrap` — enabling zero-boilerplate JSON payload construction and string reading in pure Izel.
- **Everyday `std/http` Response & Query Helpers**: Added 4 ergonomic helpers to `std/http.iz` — `http_body`, `http_status_text`, `http_json_response`, and `http_query_pair` — and bumped the default client `User-Agent` to `izel-http/0.115.0`.
- **LSP Completions, WASM Playground & Runnable Example**: Registered all 12 new `std/json` and `std/http` signatures in `crates/izel_lsp/src/lib.rs`, rebuilt `tools/playground/pkg/izel_playground_bg.wasm` to `v0.115.0`, added `examples/everyday_json_http_workflow.iz` (verified live in JIT), and expanded `docs/book/12-everyday-izel-cookbook.md`.

### Benchmarks & Verification
- **Live 14-Domain Benchmarks**: **12/14 #1 overall** (14/14 vs C++20/Go/Python, 13/14 vs Rust, 12/14 vs C); `fib32` stripped AOT **`14,480 B` (14.14 KiB)** in **`42.53 ms`** (**8.13× lighter** than Blood's published `115 KiB` reference); **100/100 sample apps passing** in `2.607 s`.
- **Coverage & Hygiene**: Verified **literal 100.0000% F/B/L/R** workspace nightly coverage, zero clippy warnings, and all 15 release manifests synced to `0.115.0`.

## [0.114.0] - 2026-12-31

### Added
- **Everyday Language Ergonomics (`izel_parser`, `izel_ast_lower`, `izel_typeck`, `izel_mir`, `izel_opt`)**:
  - Added zero-argument closure syntax (`bind || expr`) in `izel_parser::parse_bind_expr`.
  - Added struct literal field shorthand (`Point { x, y }`) and `is` operator lowering (`TokenKind::Is` -> `BinaryOp::Eq`) in `izel_ast_lower`.
  - Added slice element type inference for `each` loops and `Pattern::Or`, `Pattern::Slice`/`Rest`, and `Pattern::Struct` bindings in `izel_typeck`.
  - Skipped unreachable `dead_bb` lowering for `PatternMatch::Never | Unsupported` in `izel_mir` and preserved `body.instr_spans` during reverse-order DSE removals in `izel_opt`.
- **Everyday String, Path, Filesystem & Environment Standard Library (`sys_runtime.rs`, `izel_codegen`, `std/*.iz`)**:
  - Added 6 C-ABI string intrinsics (`izel_str_slice`, `izel_str_concat`, `izel_str_trim`, `izel_str_replace`, `izel_str_to_lower`, `izel_str_to_upper`) wired across LLVM IR, JIT global mappings, and the WASM playground.
  - Added `slice`, `concat`, `trim`, `replace`, `to_lower`, `to_upper`, `str_free`, `last_index_of`, `count_substr`, `strip_prefix_offset`, and `strip_suffix_len` to `std/str.iz`.
  - Added string-returning `path_join`, `path_basename`, `path_dirname`, `path_ext`, `path_stem`, and `path_free_str` to `std/path.iz`.
  - Added `strmap_cap` to `std/collections.iz`, `fs_line_count` to `std/fs.iz`, and `env_get_or` to `std/env.iz`; fixed `izel_fs_remove_dir_all` to remove the validated trimmed path.
- **Codegen, Package Manager, LSP, Installers & Book (`izel_codegen`, `izel_pm`, `izel_lsp`, `install.sh`, `install.ps1`, `docs/book/`)**:
  - Added `nounwind`/`willreturn` to `zone_arena_new`, `alwaysinline` to `zone_arena_alloc`, and `nounwind` + param `readonly`/`nocapture` attributes to `simd_f64x4_dot_off` and `simd_f64x4_dot_at`; fixed swapped `DebugEmitter::new` test arguments.
  - Added `izel init [--bin | --lib | --workspace]` to `izel_pm`, registered all new everyday stdlib signatures in `izel_lsp`, added `--uninstall` / `-Uninstall` to `install.sh` and `install.ps1`, and added `docs/book/12-everyday-izel-cookbook.md` + `examples/everyday_text_pipeline.iz`.

## [0.113.0] - 2026-12-31

### Added
- **Type Checker Exhaustiveness & Pattern Soundness (`izel_typeck`)**:
  - Tracked `scroll_variants` per `scroll` definition and bound variant payload patterns during `branch` arm checking.
  - Added `check_branch_guard` (enforcing `bool` guard expressions) and `check_branch_exhaustiveness` for `bool` and `scroll` scrutinees.
  - Restricted `Anonymous <-> Param` lifetime compatibility to immutable references only.
- **MIR Optimizer & Dominator-Based LICM (`izel_mir`, `izel_opt`)**:
  - Upgraded `Licm` with dominator-tree (`simple_fast`) natural loop detection, self-loop back-edge handling (`tail != header`), preheader-reaching `outer_defs` analysis, and transitive fixed-point hoisting (`hoisted_locals`).
  - Added width-aware shift purity checks and 2-round `Inline::run_module` inlining.
- **LLVM 17 Codegen & Zone Arena Performance (`izel_codegen`)**:
  - Attached `alwaysinline`/`nounwind`/`willreturn` attributes to memory and `f64` intrinsics.
  - Upgraded `zone_arena_new` to a 32-byte header with 64-byte aligned slabs, size-thresholded `zone_arena_alloc`, and `zone_arena_free`.
  - Added a runtime 64-byte alignment fast-path to `simd_f64_dot`, gated `set_merge_functions`, and preserved user `_x` locals in DWARF debug info.
- **Standard Library & Runtime (`sys_runtime.rs`, `std/*.iz`)**:
  - Added `izel_net_udp_recv_hex` / `net_udp_recv_bytes` in `std/net.iz`, `csv_field_get_int_or` in `std/csv.iz`, and `http_header_value_offset` in `std/http.iz`.
  - Enforced RFC 3629 UTF-8 validation in `std/str.iz` and `std/json.iz`, trimmed `is_safe_remove_dir_target`, documented DJB2a XOR hashing in `std/collections.iz`, and added a `limit < 2` guard in `examples/sieve_primes.iz`.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`, `tools/bootstrap/`)**:
  - Added `/* ... */` block comment lexing, `eprintln` stderr emission, standalone `println_f64`/`print_f64` runtime declaration marking (`st[5] = 1`), and `IZEL_CC` override support (Stage-3 == Stage-4 == Stage-5 fixed-point + 60/60 `stage3_suite.sh` PASS).

### Fixed
- **Benchmarks & Blood Challenger (`benchmarks/`)**: Diverging `left=1.0` log-scale chart (`#fca5a5` loss coloring, right-aligned labels), POSIX `fork/execvp/wait4` fallback, `compile_metric_note`, and `c_O3` rename; live `v0.113.0` benchmarks hit **12/14 #1 overall** (14/14 vs C++20/Rust/Python, 13/14 vs GCC/Go; `14.14 KiB` binary in `37.15 ms`; `100/100` sample apps in `1.787 s`).
- **Package Manager, Linter, Formatter & Driver (`izel_pm`, `izel_lint`, `izel_fmt`, `izel_driver`)**: Canonical git cache `.git` non-symlink + `origin` verification (`lockfile.rs`), shared `is_bad_toml_token` + no-op removal check (`izel_pm`), recursive `DeadImportLint` (`izel_lint`), comment-preserving `last_token` in `Formatter` (`izel_fmt`), and `llvm, ir` `--emit` error listing + `require_cached_ast` (`izel_driver`).
- **LSP, Grammar & WASM Playground (`izel_lsp`, `tools/grammar/`, `tools/playground/`)**: Quoted `"std/..."` & `::` resolution, `"mut"` identifier handling, `run_playground` `"ok":false` error payloads, updated `tree-sitter-izel`, `#format`/`#lint` + `?preset=` + bundled icon in playground, and rebuilt `tools/playground/pkg/` with `wasm-bindgen 0.2.118`.
- **CI, Packaging & Docs**: Pinned `cargo-llvm-cov 0.9.4` & `cargo-fuzz 0.13.2`, ran `release.yml` manifest checks on `workflow_dispatch` with Windows LLVM 3-attempt retry, added `Invoke-WithRetry` to `install.ps1`, pinned `flake.nix` to `nixos-25.05`, and sustained literal **100.0000% F/B/L/R** nightly coverage (`41,114 R / 2,456 F / 39,951 L / 8,996 B`, 0 missed across all 58 files).

## [0.112.0] - 2026-12-31

### Added
- **LLVM 17 Codegen & SIMD Breakthroughs**:
  - Single-pass algebraic interior `v8f64` folding in `simd_f64_conv1d4` (eliminates 4× overlapping unaligned loads and per-element FMAs in the hot loop — `conv1d_2m_simd` jumps to **#1 overall** at `8.83 ms`, beating GCC `11.47 ms` and Rust `11.99 ms`).
  - Constant-shift fast-path in `BinOp::Shl` / `BinOp::Shr` (emits bare shifts for in-range constants and direct folds for out-of-range constants — `xorshift_10m` takes **#1 overall** at `16.07 ms`).
  - `alwaysinline`, `nounwind`, `willreturn`, `mustprogress` on `f64_sqrt`/`f64_ceil`/`f64_floor` and `speculatable`/`nounwind`/`willreturn` on LLVM math intrinsics (`fp_sqrt_10m` drops to `15.75 ms`, beating Rust, C++20, and Go).
  - `noalias` return attributes on `zone_arena_new` / `zone_arena_alloc` and `target_cpu == Some("native")` host CPU/feature resolution.
- **Standard Library & Runtime Hardening**:
  - `net_is_valid_handle(handle: int) -> bool` helper in `std/net.iz`.
  - Per-resource-kind `free_ids` pools in `NetRegistry` and `SyncRegistry` (`sys_runtime.rs`) to prevent cross-type stale-handle aliasing; `MAX_TIMEOUT_MS` clamping in `tcp_write_checked`; early completion check before deadline in `tcp_write_loop`.
  - Overflow-safe pool growth checks (`klen > kcap - used`) in `std/collections.iz` and pre-multiplication overflow guards in `std/time.iz` (`time_mul_1000_sat`).

### Fixed
- **Type Checker Soundness (`izel_typeck`)**: Transactional rollback of `effect_var_levels` across `Type::Static`, `Type::Function`, `EffectSet::Row`, and `occurs_check_and_adjust_levels`; `prune` before `PrimType::Void` pointer checks; recursive `substitute_type` arms for `Type::Static`, `Type::BuiltinWitness`, and `Type::Assoc`.
- **MIR Optimizer (`izel_mir`)**: Non-NaN `OperandKey::FloatBits(u64)` and `ValueKey::Cast` deduplication in `Gvn`; same-block loop-local single-def copy propagation in `Sroa`.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`)**: Removed invalid `free_str` on empty/missing `-m` module static string and updated `tools/bootstrap/bootstrap_sources.sha256`.
- **CLI, Linter, Doc, Formatter & Driver**: Project name sanitization (`\`, `#`, control chars), `~N` major-only SemVer upper bound, comment-safe section parsing in `remove_dependency_from_section`, dry-run guard + `EXE_SUFFIX` in `run_izel_with_args`, and full item recognition in REPL (`izel_pm`); skip self-recursive calls in `OverSpecifiedEffectLint` (`W0011`); backtick-count-matched nested code fences in `izel_doc`; empty-source formatting in `izel_fmt`; safe fingerprint slicing in `izel_driver`.
- **LSP, VS Code Extension & Playground**: All 9 missing compound/shift/logical operators in `is_operator_token`, `Dual`/`Echo`/`Static` declaration & semantic token kinds, multi-error CST diagnostics (`collect_error_spans`), visibility-prefixed `forge` export counting in hover, and literal/module filtering on member completion (`izel_lsp`); untitled-file LSP activation, `isize` highlighting, and quote/backtick auto-closing pairs (`vscode-izel`); `blood_challenger.py` parity (`xorshift_10m`, `fp_sqrt_10m`, `collatz_100k`) and `run_benchmarks.py` Rust `-C opt-level=3` footprint parity.
- **CI, Docs & Spec**: Added Dependabot ecosystems for `tree-sitter-izel`, `izel_lexer/fuzz`, and `tools/playground/wasm`; added `--retry 3` and `jq`/`python3` tag parsing in `install.sh`; updated `docs/spec/appendix-b-keywords.md` with all 51 reserved keywords; synced Book & Roadmap with live `v0.112.0` benchmarks (**11/14 #1 overall**, **100/100** sample apps in **2.01s**, literal **100.0000%** F/B/L/R coverage).

## [0.111.0] - 2026-12-31

### Compiler, Runtime & Performance
- **Typechecker (`izel_typeck`)**: Added transactional rollback of `substitutions`, `var_levels`, and `effect_substitutions` on failed compound `Type::Static`/`Type::Function` unification, and excluded `PrimType::ZoneAllocator` from `is_copy_type` to align with `izel_borrow`.
- **Borrow Checker (`izel_borrow`)**: Propagated `zone_allocations` through `Instruction::Phi` nodes and expanded `ZoneExit` unborrowed-alias checks to cover derived `ref_sources`.
- **MIR Optimizer (`izel_opt`)**: Allowed `DsePass` to eliminate dead pure constant shifts (`Shl`/`Shr` with `0..32` immediate counts) while retaining potentially trapping out-of-range shifts.
- **LLVM 17 Codegen (`izel_codegen`)**: Switched native target compilation to `Target::initialize_native`, attached `alwaysinline`/`willreturn`/`mustprogress` attributes to SIMD dot/conv1d helpers, and attached `nounwind`/`willreturn` to `llvm.sqrt.f64`.

### Benchmarks, Blood Challenger, Book & GitHub Pages
- **Benchmarks & Chart Automation (`benchmarks/`)**: Added `benchmarks/generate_chart.py` wired into `run_benchmarks.py` to regenerate `docs/assets/benchmark_chart.png` dynamically every wave; fixed `blood_challenger.py` parity for `loop_5m`, `tribonacci_26`, and `collatz_100k`, added `xorshift_10m` and `fp_sqrt_10m`, and attached computed Blood footprint ratios (`14.1 KiB` stripped AOT binary, ~8.13× lighter than Blood v0.0.17 `115 KiB` ref).
- **Documentation & Book (`docs/book/`, `docs/ROADMAP_TO_V1.md`, `README.md`)**: Fixed all 5 broken chapter links in `docs/book/README.md`, aligned `10-stdlib-and-tooling.md` with the exact 32 `std/*.iz` modules and 19 `izel` subcommands, updated `11-bootstrap-and-benchmarks.md`, refreshed `docs/reference/README.md`, restored missing `v0.109.0`/`v0.110.0` entries in `docs/ROADMAP_TO_V1.md`, and refreshed GitHub Pages (`gh-pages`) from `v0.29.0` to `v0.111.0`.

### Tooling, Playground & CI Hygiene
- **Linter, DocGen & PM (`izel_lint`, `izel_doc`, `izel_pm`)**: Fixed `DeadImportLint` wildcard deduplication (`draw foo` + `draw foo/*`) and routed `izel doc` through `DocGenerator::render_markdown_html` (Glacial Monograph HTML).
- **LSP, Grammars & WASM Playground**: Added `type` keyword completion, Izel-aligned `find_active_call` keywords, and VS Code-aligned CodeLens command IDs (`izel.runFile`/`izel.testFile`); added `draw_path` (`/` and `::`) to `tree-sitter-izel`, `"blockComment": ["/~", "~/"]` to `vscode-izel`, and rebuilt `tools/playground/pkg/` WASM for `v0.111.0`.
- **CI & Dependabot**: Added `llvm-sys` and `inkwell` semver-major ignore rules in `.github/dependabot.yml`, added workflow `concurrency` in `ci.yml`, aligned `nightly.yml` clang symlink, and closed/deleted all stale PRs and remote branches.

## [0.110.0] - 2026-12-31

### Performance & Binary Footprint
- **MIR Cross-Function Inlining & TCO (`izel_mir`, `izel_opt`)**: Fixed `Inline::run_module` skipping freshly lowered functions due to empty `entry -> Goto(header)` trampolines, added strict integer-width compatibility checks on inlined args/returns, ran `PassManager` before and after inlining, and extended `Tco::run_for_name` to optimize 2-instruction `given ... else ...` tail-call trampolines.
- **LLVM 17 Codegen & Linker (`izel_codegen`)**: Attached `nounwind` to external libc/runtime declarations, internalized non-`main` `_iz_*` helpers in AOT builds for aggressive IPO/DCE, marked AOT `izel_rt_shape_*` helpers `internal` + `alwaysinline`, added a constant-divisor fast-path in `BinOp::Div`/`Rem` for strength reduction and vectorization, switched `SyncRegistry` atomic lookups to `RwLock`, and enabled `-Wl,--gc-sections -Wl,--as-needed` (Linux) / `-Wl,-dead_strip` (macOS).
- **Live Benchmarks & Blood Competitor (`benchmarks/`)**: Added `benchmarks/blood_challenger.py` (supporting both `anomalyco/blood` and `jkindrix/blood`), added `binary_bytes` and `compile_ms` footprint metrics, fixed `REPO_ROOT` paths, fixed `sample_applications/022_open_addressing_hash_table.iz` (restoring **100/100** passing sample apps), and refreshed `benchmarks/results.json` & `benchmarks/RESULTS.md` (**14.1 KiB** stripped AOT binary, **35.28 ms** compile time, beating GCC 12 `-O3` & Rust 1.100.1 `-O3` on 12/14 workloads).

### Soundness, Tooling, Docs & CI
- **Type Checker (`izel_typeck`)**: Prevented local `let` generalization from re-quantifying enclosing rigid `Type::Param`s; stopped `add_single_effect` and `accumulate_effects` from silently dropping unhandled effects on `Concrete`/`Param` sets; treated `EffectSet::Param` as potentially impure in `effect_set_is_pure`.
- **MIR Lowering & AOT Shape Runtime (`izel_mir`, `izel_codegen`)**: Fixed `HirExpr::Given` result-type inference when `then_block` returns early; prevented `i32` wrap-around overflow in AOT `izel_rt_shape_alloc` via `i64` bounds checks and added per-shape `__izel_aot_shapes_lens` bounds verification in `izel_rt_shape_set`/`get`.
- **Self-Hosted Compiler (`compiler/izelc.iz`)**: Fixed `\0` string escape emitting ASCII `'0'` instead of `i8 0`, added `\a`/`\b`/`\f`/`\v`/`\'` escapes, and refreshed `tools/bootstrap/bootstrap_sources.sha256`.
- **Package Manager, LSP, Docgen & Grammars**: Shared `read_optional_lockfile` in `verify_project_lockfile_with_manifest` to honor `require_lockfile = false`; handled trailing `#` comments on section headers in `upsert_dependency`; preserved `sort_text` priority in LSP completion filtering; preserved fenced code `class="language-..."` in `izel_doc`; added `draw_path` (`/` and string paths) to Tree-sitter grammar, `bind` keyword to VS Code TextMate grammar, and `blockComment` (`/~ ... ~/`) to `language-configuration.json`.
- **CI & Installers**: Pinned `RUSTUP_TOOLCHAIN: nightly` at job level in `.github/workflows/nightly.yml` and `ci.yml` (`branch-coverage`), added `/usr/lib/llvm-17/bin` to `$GITHUB_PATH` in `nightly.yml`, and fixed `install.ps1` null `$EnvKey` fallback to preserve User `PATH`.
- **Izel Book & Docs**: Updated `docs/book/` (standardized ```` ```iz ```` fences, refreshed TOC & Chapter 09, added Chapters 10 & 11 covering stdlib/tooling, Stage-3 bootstrap, and `v0.110.0` benchmarks vs Blood).

## [0.109.0] - 2026-12-31

### Fixed
- **Typechecker & Borrow Checker Soundness (`izel_typeck`, `izel_borrow`)**: Guarded witness erasure behind `allow_promotion` so function parameters stay invariant under `Witness<T>`/`BuiltinWitness`, enforced `int_fits_prim` range checks on `let` integer literals (including negated literals), added `live_in_origin` tracking for loop-carried borrows, and detected unborrowed reference-holding zone locals escaping `ZoneExit`.
- **MIR Optimizer & Const Lowering (`izel_mir`)**: Blocked hoisting `Rvalue::Ref`, `Rvalue::Array`, and `Operand::Move` in `Licm`, bailed out of `Tco` when a parameter is address-taken, and fixed unsigned `Div`/`Rem` constant folding in `MirLowerer::eval_hir_const_int`.
- **Self-Hosting Compiler (`compiler/izelc.iz`)**: Added 64-bit wide hex (`0x...`) and binary (`0b...`) literal handling via `@.i64.<tok>`, supported `izelc <in.iz> <out.ll> -o <bin>`, returned `-1` on missing/empty `-m` modules, bumped `str_base` stride to `200000`, and updated `tools/bootstrap/bootstrap_sources.sha256`.
- **Linter & Package Manager (`izel_lint`, `izel_pm`)**: Stopped `UnusedVariableLint` scanning past shadowing `let` bindings, hardened `parse_bin_path_from_manifest` for `[[ bin ]]` whitespace and TOML string values, and rejected unexpected `izel run` arguments without `--`.
- **LSP Diagnostics & Signatures (`izel_lsp`)**: Added `bind` to `is_valid_identifier_name`'s keyword denylist, skipped comments and string literals in local `forge` signature extraction, and computed UTF-16 columns for `draw` lines.
- **LLVM Codegen & Runtime Guards (`izel_codegen`)**: Emitted branchless exact mixed-signedness integer comparisons (`Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge`), and added null-pointer, `waitpid`, `fwrite`, and `fclose` checks in `native_link_ll` and `emit_native_file_write`.
- **Docs, Benchmarks, Grammars & Release Supply Chain (`izel_doc`, `docs/reference/README.md`, `benchmarks/`, `tools/grammar/`, `flake.nix`, `release.yml`, `install.sh`, `install.ps1`)**: Rendered `Dual` generic parameters and parenthesized `Raw`/`Tide`/`Cascade`/`Given` const expressions in `izel_doc`, synced `docs/reference/README.md` with `izel tree` and all 32 `std/*.iz` modules, guarded `zig`/`ldc2` independently and removed duplicate JSON keys and dead fuzz targets, fixed Tree-sitter block comments / `r##`–`r###` raw strings / `highlights.scm` / VS Code `&~|` operators, added `git` to `flake.nix` `nativeCheckInputs`, enabled `$PSNativeCommandUseErrorActionPreference = $true` in `release.yml`, replaced `sed | head` with `awk` in `install.sh`, and preserved `REG_EXPAND_SZ` in `install.ps1`.


## [0.108.0] - 2026-12-31

### Fixed
- **Borrow Checker & Typechecker Soundness (`izel_borrow`, `izel_typeck`)**: Propagated borrow and reference-source aliasing across `Rvalue::Unary`, `Rvalue::Cast`, and `Rvalue::Array`, hoisted `blocks_reachable_from` out of the `ZoneExit` loop while fixing same-block `ZoneExit` liveness checks, and extended `TypeChecker::substitute_expr` to recursively substitute `Path`, `Unary`, `Cast`, `Call`, `Member`, `Index`, `Array`, and `ArrayRepeat`.
- **MIR Iterator Fusion Pass (`izel_opt`)**: Wired `IterFusePass::run` to `izel_mir::optim::PipelineFusion::run_changed` instead of a no-op stub.
- **Self-Hosting Lexer Keyword Matching (`compiler/izelc.iz`)**: Verified every byte in `classify_word` for `continue`, `println`, `eprintln`, `Witness`, `println_int`, and `print_int`, and updated `tools/bootstrap/bootstrap_sources.sha256`.
- **Driver & Diagnostics (`izel_driver`, `izel_diagnostics`)**: Added `E-ENS-0` to `DIAGNOSTIC_CATALOG` with dynamic `E-REQ-<n>`/`E-ENS-<n>` normalization in `lookup_code`, rejected `--run` combined with `--test`, and preserved non-zero `label.file_id` values in `anchor_diagnostic_to_file`.
- **Formatter & LSP (`izel_fmt`, `izel_lsp`)**: Added missing brace-block and statement newline node kinds plus `bind` keyword and `&~` generic-close spacing in `izel_fmt`, and surfaced parser CST syntax errors (`E0101`, source `izel_parser`) in LSP diagnostics.
- **Runtime & Stdlib Hardening (`izel_codegen`, `std/collections.iz`, `std/README.md`)**: Guarded `str_byte_at` against null pointers and negative indices, aligned `izel_time_sleep_ms` negative-duration error handling (`-1` + `io_last_status`) with a 60s clamp, clamped `vec_push_grow` capacity growth up to `536870909`, and synced `std/README.md`.
- **Benchmark Harness & CI/Release Supply Chain (`benchmarks/run_benchmarks.py`, `.github/workflows/*`, `tools/ci/*`, `install.sh`, `install.ps1`)**: Normalized `"expected_output"` in benchmark verification, restored explicit `toolchain: nightly` in CI/nightly workflows, enforced `--locked` release builds and strict 4-asset `SHA256SUMS.txt` verification in `release.yml`, preserved test failure diagnostics in `check_coverage.sh`, quoted `$cmd` in `check_system_deps.sh`, and resolved `latest` to concrete `vX.Y.Z` tags in installers.

### Added
- **Doc Generator & Reference Docs (`izel_doc`, `docs/reference/README.md`)**: Rendered `WitnessNew`, `Raw`, `Tide`, `Cascade`, and `Given` const expressions, escaped `'` in HTML output, included `flow`, variadics, default params, shape invariants, and weave parents/associated types in generated docs, and documented `lint`, `doc`, `doc-html`, and `query-stats` `--emit` targets.
- **Editor & Tree-sitter Grammars (`tree-sitter-izel`, `vscode-izel`)**: Added `char`, `byte`, `interpolated_string`, `pure`/`comptime` modifiers, scoped `pkg(path)` visibility, variadic `..ident` macro parameters, synced `highlights.scm` and corpus tests, and enabled recursive block-comment nesting in `izel.tmLanguage.json`.

## [0.107.0] - 2026-12-31

### Fixed
- **Typechecker Diagnostic Catalog Alignment (`izel_typeck`)**: Replaced unregistered 3-digit codes (`E301`, `E302`) and miscategorized lexer code (`E0001`) on `given`/`while` conditions, return type mismatches, array literal mismatches, and array-repeat checks with cataloged `E0301` (`Type mismatch`) and `E0305` (`Return type mismatch`) so `izelc --explain` resolves every emitted typechecker code.
- **MIR Const-Int Cast Folding (`izel_mir`)**: Extended `MirLowerer::eval_hir_const_int` for `HirExpr::Cast` to fold `bool` and finite `float` literals into width-normalized integers for array-repeat length expressions, aligning with `izel_parser::eval`.

### Added
- **Const-Eval Single-Segment Path Lookup (`izel_parser`)**: Supported single-segment `Expr::Path` lookups in `eval_expr` when no generic arguments are present.
- **Richer Const Expression Docs (`izel_doc`)**: Extended `format_const_expr_prec` to render `Call` (positional and labeled args), `Member`, `Index`, and `StructLiteral` expressions instead of `_`.
- **Tree-sitter Grammar Corpus (`tree-sitter-izel`)**: Added `Shape, scroll, and weave declarations` corpus test.

## [0.106.0] - 2026-12-31

### Added
- **Const Evaluation (`crates/izel_parser/src/eval.rs`, `crates/izel_mir/src/lower.rs`)**: Added primitive `Expr::Cast` evaluation to `izel_parser::eval` (width-normalized signed/unsigned integers, finite floats, and `fcmp une`-aligned `bool` casts) and `HirExpr::Cast` integer folding to `MirLowerer::eval_hir_const_int` for array-repeat length expressions.
- **Doc Generator (`crates/izel_doc/src/lib.rs`)**: Rendered `Expr::Path` (with optional turbofish generic args), `Expr::Array`, and `Expr::ArrayRepeat` in `format_const_expr_prec` instead of falling back to `_`.
- **Tree-sitter Corpus (`tools/grammar/tree-sitter-izel/test/corpus/basics.txt`)**: Added corpus test coverage for array literals, array repeats, and `as` cast expressions.

### Fixed
- **Driver Diagnostics (`crates/izel_driver/src/main.rs`)**: Switched drawn-module syntax error code from unregistered `E001` to cataloged `E0101` (`Unexpected token`) so `izelc --explain E0101` resolves cleanly.
- **Roadmap (`docs/ROADMAP_TO_V1.md`)**: Synchronized milestone rows, theme header, and detailed tracking entries for `v0.100.0`–`v0.106.0`.

### Changed
- **Dependencies & CI**: Updated `libc` (`0.2.191` -> `0.2.192`), `tokio` (`1.54.2` -> `1.55.0`), `dtolnay/rust-toolchain`, and `softprops/action-gh-release` (`v3.1.0`).

## [0.105.0] - 2026-12-30

### Fixed
- **Driver (`izelc`)**: Surface CST syntax errors (`E001`) and body type diagnostics from drawn modules anchored to the drawn module's file path (including unlabelled diagnostics from `izel_typeck`), instead of silently swallowing them or falling back to the entry file.
- **Standard Library (`std/*.iz`)**: Removed 84 spurious trailing semicolons from bodyless `@intrinsic` `forge` declarations across 15 stdlib modules (`args`, `crypto`, `datetime`, `fs`, `glob`, `http`, `ip`, `net`, `process`, `regex`, `semver`, `sync`, `thread`, `toml`, `uuid`) surfaced by the new drawn-module parse-error check.

### Added
- **Driver Tests**: Added unit test `find_first_error_span_finds_nested_or_returns_none` and CLI integration tests `test_v01050_drawn_module_parse_error_reports_module_file` and `test_v01050_drawn_module_body_type_error_reports_module_file`.
- **Tree-sitter Corpus**: Added a `draw` + `@requires` test case to `tools/grammar/tree-sitter-izel/test/corpus/basics.txt`.

### Documentation
- **Standard Library (`std/url.iz`)**: Documented that RFC 3986 validation is ASCII-only (no IDNA/Punycode or WHATWG URL normalization).

## [0.104.0] - 2026-12-30

### Fixed
- **Codegen (`crates/izel_codegen/src/lib.rs`)**: Add runtime JIT edge-value test (`test_v01040_cast_to_bool_runtime_edge_values`) verifying `0`, `0x100`, `-0.0`, `NaN`, `null`, and non-null pointer casts to `Bool`.
- **Driver CLI (`crates/izel_driver/tests/test_driver_cli.rs`)**: Add two-file CLI JSON diagnostic test verifying drawn-module filename attribution (`bad.iz`).
- **Standard Library (`std/collections.iz`)**: Document unseeded 32-bit FNV-1a hash-flooding caveat on `StrMap`.
- **Docs Gen (`crates/izel_doc/src/lib.rs`)**: Include body item count summary on `Echo Block` headings.
- **Grammar (`tools/grammar/tree-sitter-izel/test/corpus/basics.txt`)**: Add baseline tree-sitter corpus regression file covering `static`, `bind`, and `seek`/`catch`.
- **Spec & Docs (`docs/spec/appendix-a-grammar.md`, `README.md`)**: Add EBNF productions for control-flow statements, `branch_expr`, `type`, and `pattern`, and mark the `v0.29.0` benchmark section as a historical snapshot.

## [0.103.0] - 2026-12-30

### Fixed
- **Standard Library (`std/collections.iz`)**: Guard combined `4 + c * 5 + kcap > 536870911` in `strmap_alloc` to prevent signed `i32` `total_slots * 4` overflow; move the `kcap >= c * 16` default floor into `strmap_new` so `strmap_put_grow` scales cleanly above `cap = 16,777,215`.
- **Installer (`install.sh`)**: Gate `.old` binary rollback restoration on `SWAPPED_BINS` (matching `install.ps1`) so a partial backup failure cannot overwrite an intact binary.
- **MIR Lowering (`crates/izel_mir/src/lower.rs`)**: Normalize `rv` alongside `lv` in `eval_hir_const_int` and return `None` for narrow signed `MIN / -1` and `MIN % -1` to match `i128` checked semantics.
- **Codegen Tests (`crates/izel_codegen/src/lib.rs`)**: Assert emitted LLVM IR predicates (`fcmp une`, `icmp ne i64`, `icmp ne ptr`) for `Float`/`Int`/`Ptr -> Bool` casts.
- **Package Manager (`crates/izel_pm/src/resolve.rs`)**: Scrub inherited `GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`, `GIT_DIR`, `GIT_WORK_TREE`, `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY`, and `GIT_INDEX_FILE` in `hardened_git_command()` with direct unit tests.
- **Docs & LSP (`crates/izel_doc`, `crates/izel_lsp`)**: Format `UnaryOp::Deref`/`Ref` and `Item::Static` initializers in `izel_doc`; add `comptime`, `for`, `bind`, `self`, `Self` and classify `true`/`false`/`nil` as `CONSTANT` in LSP completions.
- **Grammar & Spec (`tools/grammar/tree-sitter-izel/grammar.js`, `docs/spec/appendix-a-grammar.md`)**: Make `static_decl` initializer optional, add `bind_expr`, renumber `binary_expr` precedence contiguously, add `~?` to spec `static_decl`, and document `path` separators.

## [0.102.0] - 2026-12-30

### Fixed & Improved (Tracks 1–10)
- **Track 1 (`izel_parser`)**: Replaced independent `paren_depth`/`bracket_depth` counters in `has_closing_angles_from` with a delimiter stack (rejecting interleaved `([b)>` mismatches), added `(scan, needed_gt)` memoization across `has_closing_angles_from` / `is_shr_at` to eliminate exponential backtracking on unclosed chained `>>`, and added AST/lookahead assertions to the regression test.
- **Track 2 (`izel_mir`)**: Added width-aware `normalize_const_int` masking and sign-extension across `Neg`, `BitNot`, `Add`, `Sub`, `Mul`, `Div`, `Rem`, `BitAnd`, `BitOr`, `BitXor`, `Shl`, and `Shr` in `eval_hir_const_int`.
- **Track 3 (`izel_codegen`)**: Fixed `Int -> Bool` casts to emit `icmp ne x, 0` (`cast_itobool`) instead of LSB truncation, fixed `Ptr -> Bool` casts to emit `is_not_null` (`cast_ptrtobool`) instead of `ptrtoint i1`, updated `Float -> Bool` from `ONE` to `UNE` (`NaN` is truthy), and included `PrimType::Char` in unsigned integer classification helpers.
- **Track 4 (`izel_query`, `izel_driver`)**: Extracted `IncrementalCache::validate_root` and enforced it across `lookup_inner()`, `store()`, `entry_count()`, and `clear()`; added `resolve_diagnostic_file` so multi-module `--error-format json` type-check and borrow-check diagnostics attribute errors to the originating file in `source_map`.
- **Track 5 (`izel_pm`)**: Added `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_ATTR_NOSYSTEM=1`, `transfer.fsckObjects=true`, and `fetch.fsckObjects=true` to `hardened_git_command()`, and tightened pinned git `rev` minimum length from 4 to 12 hex characters.
- **Track 6 (`std/collections.iz`)**: Separated bucket-capacity (`cap`) and key-pool (`kcap`) growth ceilings/doubling in `strmap_put_grow`, and propagated `strmap_put` failure instead of discarding `_ok`.
- **Track 7 (`izel_doc`, `izel_lsp`)**: Updated `izel_doc::format_const_expr_prec` to emit `"not"` for `UnaryOp::Not`, and expanded `izel_lsp` keyword completion items with the remaining core v1.0 keywords.
- **Track 8 (`install.ps1`)**: Initialized `$InstalledBins = @()` before staging and gated `.old` rollback restoration on `$SwappedBins -contains $Exe` to prevent stale backups from overwriting live binaries.
- **Track 9 (`tools/grammar`, `tools/playground`)**: Fixed `tree-sitter-izel` `seek_expr` to match `seek <block> (catch <ident>? <block>)?` (removing invalid binary `catch`), added `??`, compound assignments, comparisons, shifts, `&&`/`||`, and `~` to `izel.tmLanguage.json`, and updated `tools/playground/README.md` to reflect in-browser WASM execution.
- **Track 10 (`docs/spec`, `README.md`)**: Added `static_decl`, `extern_decl`, and `seek_expr` to `docs/spec/appendix-a-grammar.md`, separated `impl_decl`/`draw_decl` from attribute/visibility prefixes, and corrected `README.md` examples link count from 100 to 35.

## [0.101.0] - 2026-12-30

### Fixed & Hardened (Tracks 1–10 Mega-Wave)
- **Parser (`izel_parser`)**: Split `paren_depth` and `bracket_depth` in `has_closing_angles_from` and extracted `is_shr_at(idx, needed_gt)` so chained `>>` right-shifts inside nested generic arguments and bracketed expressions parse unambiguously.
- **Type Checker & MIR (`izel_typeck`, `izel_mir`)**: Added deferred `Copy` verification (`deferred_copy_checks` + `flush_deferred_copy_checks`) for `[val; N]` (`N > 1`) when `val` initially infers as `Type::Var(_)`, and made `eval_hir_const_int` enforce integer-width shift bounds (`0..bits`) with logical unsigned `Shr`.
- **Codegen (`izel_codegen`)**: Fixed `is_unsigned_rvalue` on `Rvalue::Cast` to inspect the target type's signedness, added explicit `Float -> Bool` lowering (`fcmp one 0.0`), and replaced the permissive `_ => val` cast fallback with a strict type-equality guard returning an error on unsupported mismatched casts.
- **Incremental Cache & Driver (`izel_query`, `izel_driver`)**: Rejected symlinked cache root directories in `IncrementalCache::store` before `create_dir_all`, and added the `"file"` field to lint, type-check, and borrow-check `--error-format json` diagnostics.
- **Package Manager (`izel_pm`)**: Added `GIT_CONFIG_NOSYSTEM=1` to `hardened_git_command()`, qualified tag/branch verification in `verify_checkout` as `refs/tags/<tag>^{commit}` and `refs/heads/<branch>^{commit}`, and ran `verify_checkout(&stage_dir)` before atomic rename on fresh clones.
- **Standard Library (`std/http.iz`, `std/collections.iz`, `std/json.iz`)**: Documented the NUL-terminated `str` body contract on `http_post` and `http_send_response`, prevented unnecessary bucket doubling in `strmap_put_grow` when only the key pool compacts, and extracted `json_find_key_value_unchecked`.
- **LSP & Doc Generator (`izel_lsp`, `izel_doc`)**: Fixed a UTF-8 byte-boundary panic in `filter_completion_items_for_position`, stopped single `:` type-annotation triggers from suppressing keywords, and aligned `izel_doc::format_binary_op` with canonical `and`/`or` keywords.
- **Installer, Grammars & Spec (`install.ps1`, `tree-sitter-izel`, `vscode-izel`, `appendix-a-grammar.md`)**: Extracted `Restore-IzelBinaries` rollback helper in `install.ps1`; aligned `grammar.js` (`??` left-associative, unary `not`/`~`, `@attr`, `bridge_decl`, `raw_expr`, `let sole`), `izel.tmLanguage.json` (raw/byte strings, uppercase radix prefixes, integer-mantissa scientific notation), and Appendix A EBNF (`dual_decl`, `macro_decl`, `bridge_decl`).

## [0.100.0] - 2026-12-30

### Fixed
- **Parser (Track 1)**: Unified generic-argument `>>` shift lookahead into shared `Parser::is_shr_in_generic_args` with expanded expression-start token coverage (`*`, `&`, `!`, `~`, `[`, `true`, `false`, `nil`, `none`, `char`, `byte`, `bytestr`, `ident`); tracked `paren_depth` and `bracket_depth` separately in `is_lt_cmp_after_cur` and skipped inner `>>` shifts inside nested generic angle brackets.
- **Type Checker & MIR (Track 2)**: Allowed unresolved inference variables (`Type::Var`) during `ArrayRepeat` `Copy` checks in `izel_typeck` so generic/inferred repeat elements are not prematurely rejected; expanded `MirLowerer::eval_hir_const_int` to parity with parser `eval_expr` (`BitNot`, `BitAnd`/`BitOr`/`BitXor`, `Shl`/`Shr` with `0..128` shift guard, and wrapping `Neg`/`Add`/`Sub`/`Mul`).
- **LLVM Codegen (Track 3)**: Implemented explicit LLVM cast instructions in `gen_rvalue` for `Rvalue::Cast` (`zext`/`sext`/`trunc`, `fptrunc`/`fpext`, `uitofp`/`sitofp`, `fptoui`/`fptosi`, `ptrtoint`/`inttoptr`, and `Void` handling) instead of pass-through values; upgraded empty array slice dangling pointer alignment to 16-byte aligned `inttoptr(16)`.
- **Driver & Query Cache (Track 4)**: Simplified `restore_artifact_on_meta_err` cleanup in `izel_query`; extracted infallible `emit_stdout` helper in `izel_driver` used by both `emit_output` and incremental cache-hit stdout output (eliminating discarded `let _ = emit_output(...)`).
- **Package Manager & Stdlib (Tracks 5–6)**: Extracted shared `hardened_git_command()` across all git invocations in `izel_pm`; documented `net_tcp_write` 30-second default timeout, `write_all` + `flush`, and NUL-terminated `str` semantics in `std/net.iz`; bumped `std/http.iz` `User-Agent` to `izel-http/0.100.0`.
- **Formatter & LSP (Track 7)**: Tracked `last_was_generic_args_close` in `izel_fmt` for unambiguous binary `-` spacing after closing generic args; wired `Backend::filter_completion_items_for_position` into `LanguageServer::completion` in `izel_lsp` to filter path (`::`) vs member (`.`) completions.
- **Installers, Grammars & Spec (Tracks 8–10)**: Deduplicated binary rollback logic into `rollback_binaries()` in `install.sh`; fixed Tree-sitter P0 grammar regression (`$._type` -> `$.type_expr`, `$._expression` -> `$.expr`) and added `"pkg"` to `visibility`; synchronized the 15-level Operator Precedence table in `docs/spec/appendix-a-grammar.md` 1-to-1 with `crates/izel_parser/src/expr.rs`.

## [0.99.0] - 2026-12-29

### Fixed
- **Parser (Track 1)**: Added arbitrary-depth `has_closing_angles_from` lookahead so `>>` right-shift inside nested generic arguments (e.g., `Foo<Bar<N >> 1>>`) parses without prematurely closing outer generics while preserving `Bar<Vec<i32>> - 1`; fixed `<<` double-incrementing `angle_depth` in `is_lt_cmp_after_cur`.
- **Type Checker & MIR (Track 2)**: Restricted `ArrayRepeat` `Copy` checks to reject mutable pointers (`*sole T`) and unresolved type variables (`Type::Var`); added compile-time integer constant evaluator `eval_hir_const_int` for `ArrayRepeat` MIR lowering without runtime traps; recorded tail expression spans in `lower_block` and remapped `instr_spans` in `Inline::run_module`; excluded `Rvalue::Array` heap allocations from `Licm` hoisting.
- **LLVM Codegen (Track 3)**: Fixed `is_unsigned_rvalue` on `Rvalue::Cast` to inspect source operand signedness so `i8 -> u64` emits `sext` and `u8 -> i64` emits `zext`; hardened `Rvalue::Array` codegen with non-null aligned dangling pointer (`inttoptr(8)`) for empty slices and `llvm.umul.with.overflow.i64` overflow trap (`arr_oom`) before `malloc`.
- **Driver & Query Cache (Track 4)**: Hardened `write_file_atomic` with `OpenOptions::create_new(true)` + `sync_all()` before rename; cleaned up newly written artifact in `restore_artifact_on_meta_err` when backup restoration fails; rejected self-loop dependency edges (`dependent == dependency`) in `Database::record_dependency`.
- **Package Manager & Stdlib (Tracks 5–6)**: Sorted dependency resolution order deterministically in `resolve_dependencies_with_registry`; hardened `git` invocations with `-c core.hooksPath=/dev/null -c core.fsmonitor=false` and verified clean working trees (`git status --porcelain`) in `verify_checkout`; bumped `std/http.iz` `User-Agent` to `izel-http/0.99.0`.
- **Formatter & LSP (Track 7)**: Preserved binary `-` spacing after closing generic angle brackets (`<T> - 1`) and space after `;` inside `[value; count]` array repeat expressions; aligned LSP completion trigger character to single-char `":"` per LSP 3.17.
- **Installers, WASM Playground, Grammars & Spec (Tracks 8–10)**: Replaced silent `|| true` rollback handlers in `install.sh` with stderr warnings; trimmed trailing semicolons before appending to `PATH` in `install.ps1`; aligned WASM playground `ArrayRepeat` bound to `0..=256` and re-read receiver writeback before `Vec` check in `push`/`pop`; expanded VS Code TextMate grammar (`/~ ... ~/`, octal/floats, missing keywords, split `forge` captures), Tree-sitter grammar (`echo_decl`, `macro_decl`), `docs/spec/02-syntax.md`, and `docs/spec/appendix-a-grammar.md`.

## [0.98.0] - 2026-12-29

### Fixed
- **Frontend (`izel_parser`)**: Track nested angle-bracket depth (`angle_depth` + `closed_outer`) in `is_lt_cmp_after_cur` so nested generic arguments like `Foo<Map<K, V>>`, `Foo<Map<K, Vec<V>>, i32>`, and `Foo<a < b, c < d>` parse accurately, and gate `>>` shift parsing inside generic arguments on `generic_arg_depth == 1` so `Bar<Vec<i32>> - 1` parses as closing `>` tokens followed by subtraction.
- **Static Analysis & MIR (`izel_typeck`, `izel_mir`)**: Evaluate `ArrayRepeat` counts through constant-expression evaluation (`0..=256`), reject non-`Copy` element types when repeat count `> 1`, preserve existing `instr_spans` via `.entry().or_insert(lo)` in `lower_block`, and preserve `instr_spans` when `LICM` hoists loop-invariant instructions.
- **Codegen (`izel_codegen`)**: Reject heterogeneous `Rvalue::Array` element types with an explicit codegen error, clamp zero-byte ZST array allocations to 1 byte (avoiding `malloc(0)` UB), and emit an OOM null check branching to `llvm.trap` on failed heap slice allocation.
- **Driver & Query Cache (`izel_query`, `izel_driver`)**: Open shared cache lock files read-only (`read(true)` without `create`/`write`) to support read-only cache mounts, retry `flock` on `EINTR`, clean up partial `.bak` files on `copy_checked` failure, and make `emit_output` / `restore_cached_artifact` writes atomic via sibling temp files + `rename`.
- **Package Manager (`izel_pm`)**: Execute `git checkout --quiet --detach <rev>` inside the staging directory before atomically renaming into the cache, perform case-insensitive `rev` prefix checks and cached `tag`/`branch` `HEAD` verification, and tolerate concurrent clone rename races when the destination passes verification.
- **Stdlib, Tooling, Packaging, WASM & Spec**: Capture and preserve `probe_status` in `std/http.iz` `http_read_bounded` / `http_read_bounded_hex` (preventing timeout/reset errors from being masked as `0`), traverse `Stmt::Assign.target` in `izel_lint`, declare explicit `[$.array_expr, $.index_expr]` conflict resolution in `tree-sitter-izel/grammar.js`, add `Write-Warning` diagnostics to `install.ps1` rollback and cleanup catch blocks, gate WASM `push`/`pop` live-receiver re-reads on `Value::Vec(_)` (with rebuilt `tools/playground/pkg/` at `0.98.0`), and update `docs/ROADMAP_TO_V1.md` and `docs/spec/appendix-a-grammar.md`.

## [0.97.0] - 2026-12-29

### Fixed
- **Frontend (`izel_parser`, `izel_ast_lower`)**: Allow `>>` right-shift inside generic arguments when followed by an expression-start token (`Foo<N >> 1>`), extend generic-arg lookahead for `::` paths (`Foo<M::C + 1>`) and `<` comparisons (`Foo<a < b>`), and reject malformed `[val; count, extra]` repeat expressions during AST lowering.
- **Static Analysis & MIR (`izel_typeck`, `izel_borrow`, `izel_mir`, `izel_opt`)**: Validate `ArrayRepeat` constant integer bounds (`0..=256`) in typeck, emit an explicit assert instead of a length-1 array on invalid repeat counts in MIR lowering, carry target `Type` on `Rvalue::Cast(Operand, Type)`, roll back `effect_substitutions` on failed two-part effect unification, and preserve `MirBody.instr_spans` across multi-block lowering and optimizer passes.
- **Codegen (`izel_codegen`)**: Back non-empty `Rvalue::Array` literals with heap-allocated slice buffers and zero-alloc `{ null, 0 }` for empty `[]` (eliminating dangling stack-pointer UB and loop stack growth), use target-type signedness on `Rvalue::Cast`, and reject implicit `f64 -> f32` narrowing without an explicit cast.
- **Driver & Query Cache (`izel_query`, `izel_driver`)**: Add shared reader locking (`LOCK_SH`), `O_NOFOLLOW`, and checked `flock` results on cache locks; use unique backup temp names with copy fallback; enforce `--run` conflicts with `-o`/`--emit`, respect `--quiet` on `--bench`, propagate cache-hit `emit_output` errors, and create parent output directories automatically.
- **Package Manager (`izel_pm`)**: Reject plaintext `http://` and bare local-dir git URLs, verify cached git checkout `origin` URL and `HEAD` revision on cache hits, clone atomically via sibling staging directory, and reject extraneous `[[package]]` entries in `Izel.lock`.
- **Stdlib, Tooling, Packaging, WASM & Spec**: Preserve `io_last_status == 0` on exact 4 MiB `std/http.iz` responses, add `Array`/`ArrayRepeat` traversal to `UnreachableAfterGiveLint`/`BooleanComparisonLint`/`UnusedVariableLint`, add `array_expr` to `tree-sitter-izel`, enable `doCheck = true` in `flake.nix`, log rollback warnings in `install.ps1`, reject invalidated nested receivers and temporary `Vec` mutations in the WASM playground (with rebuilt `pkg/`), and document array literals/repeats in `docs/spec/`.

## [0.96.0] - 2026-12-28

### Fixed
- **Parser & AST/HIR Lowering (`izel_parser`, `izel_ast_lower`, `izel_hir`, `izel_lint`)**: Terminated expression parsing at `>` inside `parse_generic_args` (`generic_arg_depth > 0`) and switched `parse_generic_args` to `Precedence::None` (removing dead `AndAnd`/`OrOr` checks); introduced `ast::Expr::ArrayRepeat` and `HirExpr::ArrayRepeat` end-to-end so `[val; count]` repeat literals no longer mis-lower as 2-element `Expr::Array`.
- **Type Checker (`izel_typeck`)**: Enforced `E0001` diagnostics on heterogeneous `Expr::Array` elements and non-integer `Expr::ArrayRepeat` counts; enforced bidirectional invariant effects (`unify_effects(e1, e2) && unify_effects(e2, e1)`) on `Type::Function` when `!allow_promotion`.
- **MIR, Borrow Checker & Optimizer (`izel_mir`, `izel_borrow`, `izel_opt`)**: Added `Rvalue::Cast(Operand)` and `Rvalue::Array(Vec<Operand>)` across MIR lowering, MIR optimizer, borrow checker, and `copy_prop`/`dse`/`jump_thread`/`sccp` passes; fixed `HirExpr::Each` to borrow (`Rvalue::Ref(l, false)`) non-Copy `Operand::Move(l)` iterators.
- **Codegen (`izel_codegen`)**: Mapped `Type::Slice(_)` to `{ ptr, i64 }` in `llvm_type_static`, lowered `Rvalue::Array` and `Rvalue::Cast`, guarded `assign_trunc` to reject implicit non-constant integer narrowing unless `Rvalue::Cast(_)` or integer constant, and added `f32 -> f64` `opt_fext` widening in `Optional`/`Cascade` payload wrapping.
- **Driver, Query Cache, Package Manager & Lint (`izel_session`, `izel_driver`, `izel_query`, `izel_pm`, `izel_lint`)**: Added `-q`/`--quiet` CLI flag wired into `is_quiet_logs(session)` to suppress `--- MIR ---`/`--- LLVM IR ---` stdout banners; hardened `IncrementalCache::store` with `fs::symlink_metadata`, per-fingerprint Unix `flock`, and same-directory `fs::hard_link` + atomic `fs::rename` rollback; capped `.git/config` reads at 1 MiB with Windows reparse-point guards; eliminated duplicate `W0007` diagnostics when both statements and a tail expression follow `give`.
- **Installer & WASM Playground (`install.ps1`, `tools/playground/wasm`, `tools/playground/pkg`)**: Matched 2-field archive filename first and rejected duplicate entries fail-closed in `install.ps1`; added `Expr::ArrayRepeat` evaluation (capped at 10,000) and live receiver slot re-reads (`read_resolved_target`) in `Vec::push`/`pop` to fix `v.push(v.pop())` clobbering, and rebuilt `tools/playground/pkg/`.

## [0.95.0] - 2026-12-28

### Fixed
- **Parser & AST Lowering (`izel_parser`, `izel_ast_lower`, `izel_hir`, `izel_mir`, `izel_typeck`, `izel_lint`, `tools/playground/wasm`)**: Validated `,` vs `;` repeat-literal syntax in `ArrayExpr` (emitting `NodeKind::Error` on malformed forms); fixed `is_ident_expr` to check `Bar`, adjacent `Lt`/`Lt` shift tokens, and comparison/logical operators without breaking nested generics (`Vec<Option<i32>>`); wired `NodeKind::ArrayExpr` end-to-end as `ast::Expr::Array` → `HirExpr::Array` → MIR / `Type::Slice` / lint / WASM `Value::Vec`.
- **Type Checker (`izel_typeck`)**: Enforced contravariant effect subtyping (`unify_effects(e2, e1)`) for `Type::Function`; threaded `allow_promotion` through all `Witness`/`BuiltinWitness` arms; enforced `unify_invariant` on `Type::Static` fields and nested `Optional`/`Cascade`; capped outer `Optional`/`Cascade` promotion to a single level.
- **Codegen & Runtime (`izel_codegen`)**: Treated `UnOp::Neg` as signed in `is_unsigned_rvalue`; unified `Type::Cascade(_)` with `Type::Optional(_)` across `llvm_type_static`, `gen_instruction`, and nil-comparison folding; rejected silent `opt_trunc` narrowing with an explicit error; serialized per-handle TCP writes with `tcp_write_locks`, saved/restored socket write timeouts, and checked write deadlines before final `flush()`.
- **Query Cache, Driver & Package Manager (`izel_query`, `izel_driver`, `izel_pm`)**: Hardened `IncrementalCache::store` rollback with `O_NOFOLLOW` backup snapshots, atomic restore, and `had_existing_meta` preservation; respected `--quiet` on incremental cache-hit banners in `izel_driver`; hardened legacy `.git/config` reads with `O_NOFOLLOW | O_NONBLOCK` + regular-file verification and quote-aware `unescape_git_config_value`.
- **Lint & Docgen (`izel_lint`, `izel_doc`)**: Added `Pattern::Variant` binding traversal in `UnusedVariableLint`, reported `W0007` on unreachable trailing block expressions after `give`, and aligned `MacroDecl` Markdown spacing with `Echo`.
- **Release, Installers, Packaging, Playground & Docs (`.github/workflows/release.yml`, `install.sh`, `install.ps1`, `packaging/update_checksums.py`, `tools/playground/wasm`, `docs/ROADMAP_TO_V1.md`, `README.md`)**: Accepted hyphenated SemVer 2.0.0 prerelease identifiers in `verify-version`; enforced strict 2-field/anchored SHA-256 matching and duplicate rejection in `install.sh` and `install.ps1`; normalized optional `./` prefixes in `parse_sha256sums`; resolved unambiguous `::method_name` `i64` parameter widths before evaluating pipeline `lhs` and eliminated double-evaluation / non-`Ident` write-back failures on `Vec::push`/`pop` in WASM playground; fixed `v0.93.0` ordering in `docs/ROADMAP_TO_V1.md` and `Stage-1 → Stage-5` wording in `README.md`.

## [0.94.0] - 2026-12-28

### Fixed
- **Parser (`izel_parser`)**: Added lookahead in `parse_generic_args` so const-generic expressions (`Foo<N + 1>`) parse as expressions rather than splitting on the identifier; added `ensure_progress` stall guards to both `@attr(...)` and `#[attr(...)]` loops; added `NodeKind::ArrayExpr` parsing for `[e1, e2]` and `[val; len]` array literals.
- **Type Checker (`izel_typeck`)**: Enforced `unify_invariant` for `Type::Slice`, immutable non-void `Type::Pointer`, and `Type::Function` return types so layout-incompatible optional promotions are rejected.
- **Codegen (`izel_codegen`)**: Derived Optional integer payload widening signedness from the source operand (`is_unsigned_rvalue`) instead of the destination inner type, and folded `PrimType::None == nil` to `true`.
- **Query Cache & Driver (`izel_query`, `izel_driver`)**: Snapshotted and restored existing cache artifact bytes when a metadata overwrite fails; shared a single `is_quiet_logs(session)` helper across `main()` and `emit_output()`, routed incremental cache-hit stdout through `emit_output`, and guarded `deps` and `--test` status lines under `--error-format json`.
- **Package Manager (`izel_pm`)**: Replaced architecture-specific hardcoded `O_NOFOLLOW` constants with `libc::O_NOFOLLOW`, rejected `[[remote "origin"]]` via `strip_prefix`/`strip_suffix`, and added git-config value unescaping in `parse_git_origin_url`.
- **Runtime & Stdlib (`izel_codegen`, `std/net.iz`, `izel_std`)**: Exposed `net_tcp_write_bytes` across LLVM IR declarations, intrinsic lowering, JIT global mappings, and `std/net.iz`; enforced total write deadlines across partial `write()` calls in `tcp_write_checked`.
- **Lint & Docgen (`izel_lint`, `izel_parser`, `izel_ast_lower`, `izel_doc`)**: Recursed into `Expr::Return(inner)` in `UnreachableAfterGiveLint`, excluded shadowed `Bind` parameters in `collect_expr_idents`, recursively inspected destructuring `let` patterns (`Tuple`/`Slice`/`Struct`/`Or`) in `UnusedVariableLint`, and added `MacroDecl.attributes` lowering and `@doc` rendering in `izel_doc`.
- **Release, Packaging, Playground & Self-Hosting (`.github/workflows/release.yml`, `packaging/update_checksums.py`, `tools/playground/wasm`, `compiler/izelc.iz`)**: Implemented full SemVer 2.0.0 prerelease precedence in `semver_key`; enforced strict regex parsing in `parse_sha256sums` and rejected duplicate Homebrew/Winget asset entries; evaluated `lhs` before `receiver_expr` in WASM `eval_pipeline` and enabled `Vec::push`/`pop` write-back on `Member`/`Index` receivers; aligned Stage-2/Stage-3 header comment in `compiler/izelc.iz`.

## [0.93.0] - 2026-12-28

### Fixed
- **Parser (`izel_parser`)**: Saved and reset `generic_arg_depth` inside `[T; N]` array length expressions and macro invocations so `>>` shift tokens inside generic arguments parse accurately; added `ensure_progress` stall guards to macro invocation and `parse_call` loops.
- **Type Checker (`izel_typeck`)**: Preserved `allow_promotion` invariance for immutable `Type::Pointer` pointees and `Type::Function` return types in `unify_inner`; replaced `is_integer_literal_expr` with checked constant evaluation (`integer_literal_value`) and target-width bounds validation (`int_fits_prim`) in `coerce_literal_arg`.
- **Codegen & Optimizer (`izel_codegen`, `izel_opt`)**: Returned an explicit error on mismatched `Type::Optional` payload assignment instead of emitting an invalid LLVM store (with `module.verify()` coverage), lowered `Pointer == nil` / `!= nil` via `build_is_null` / `build_is_not_null`, added a type-mismatch error guard on `pending_phis` incoming values, and changed SCCP `wrap_int` to return `Option<i128>` rejecting negative `u128` values.
- **Driver & Query Engine (`izel_driver`, `izel_query`)**: Passed `quiet_logs` consistently to `store_incremental_file`, guarded `println!("Wrote ...")` and `emit_output` status lines on `!quiet_logs` under `--error-format json`, and preserved pre-existing valid cache artifacts when overwriting metadata fails.
- **Package Manager (`izel_pm`)**: Hardened legacy git cache `.git` / `.git/config` reads against symlinks (`symlink_metadata` + `O_NOFOLLOW` on Unix) and upgraded `.git/config` parsing to handle case-insensitive sections/keys, quoted values, inline `#`/`;` comments, and effective last-wins `url` entries.
- **Standard Library & Runtime (`std/json.iz`, `sys_runtime.rs`)**: Added UTF-16 surrogate pair decoding to 4-byte UTF-8 in `json_key_matches`, and added NUL-safe, configurable-timeout `izel_net_tcp_write_bytes` with `i32` length overflow validation.
- **Developer Tooling (`izel_lint`, `izel_doc`)**: Added recursion into `Raw`, `Tide`, `Cast`, `Bind`, `Cascade`, and `Stmt::Assign` targets in `W0007`/`W0008`/`W0009`, stopped `collect_expr_idents` from treating member field names as variable identifiers, and added `Echo`, `Macro`, and `Draw` item rendering in `izel_doc`.
- **Packaging, Release CI & WASM Playground (`packaging/update_checksums.py`, `.github/workflows/release.yml`, `tools/playground`)**: Rejected duplicate filenames in `parse_sha256sums`, used unique temp directories in Windows release smoke tests, enforced ascending SemVer milestone order in `verify-version`, evaluated method receivers before arguments with value-based receiver resolution in `eval_call`/`eval_pipeline`, and deduplicated free-function `i64` width handling.

## [0.92.0] - 2026-12-28

### Fixed
- **Parser (`izel_parser`)**: Saved and reset `generic_arg_depth` inside `parse_call`, `parse_struct_literal_expr`, and `parse_block_inner` so nested calls, blocks, and struct literals inside generic argument lists do not mis-split `>>` shift tokens.
- **Type Checker (`izel_typeck`)**: Restricted `coerce_literal_arg` to integer literal expressions instead of coercing arbitrary integer expressions at call sites; propagated `allow_promotion` invariance through `Assoc`, `Static`, `Optional`, `Cascade`, `Slice`, `Witness`, and `BuiltinWitness` in `unify_inner`; added `ast::Expr::Branch` handling (with guard bool validation) to `check_discarded_expr`.
- **Codegen (`izel_codegen`)**: Guarded tagged Optional wrapping strictly to `Type::Optional(_)` locals, zero-extended unsigned/bool Optional payloads (`opt_zext`) with payload type validation, added pointer/int coercion in `pending_phis`, and guarded `opt_is_some` struct extraction.
- **Driver & Query Engine (`izel_driver`, `izel_query`)**: Propagated `emit_output` errors on stdout incremental cache hits, gated cache hit/miss stdout logs on `!quiet_logs`, included `IZEL_CC` in `BuildFingerprintInput`, and deferred `record_parent_dependency` until query success so failed or panicking child queries leave no dangling parent edges.
- **Package Manager (`izel_pm`)**: Failed closed on missing or unreadable `.git/config` in legacy git cache validation, scoped remote URL matching to `[remote "origin"]`, stripped `#...` ref fragments from expected URLs, and accepted compact `url=...` syntax.
- **Standard Library (`std/json.iz`, `std/http.iz`)**: Added RFC 8259 UTF-16 surrogate pair validation in `json_parse_string_end` (accepting valid high+low pairs while rejecting lone surrogates), rejected leading `HTAB` after HTTP status codes, and allowed RFC 9112 `obs-text` bytes in HTTP reason phrases.
- **Developer Tooling (`izel_doc`, `izel_lint`)**: Supported `h1`–`h6` headings in `DocGenerator::render_markdown_html` and reset `heading_level` per `generate()` call; expanded recursive traversal in `UnreachableAfterGiveLint`, `BooleanComparisonLint`, and `UnusedVariableLint` (including `_`-prefixed binding initializers, `cond`/`iter`/`arm.guard`, `Member`, `Index`, and `StructLiteral`).
- **WASM Playground (`tools/playground`)**: Eliminated double-evaluation of nested base/index expressions in `assign_target`, added receiver-type-aware `i64` method width inference for direct and pipelined method calls, and rebuilt `tools/playground/pkg/` to `v0.92.0`.
- **Release CI & Roadmap Docs (`.github/workflows/release.yml`, `docs/ROADMAP_TO_V1.md`)**: Enforced 4-column Markdown table row validation in `verify-version`, repaired malformed `v0.90.0`/`v0.91.0` milestone rows, and restored chronological ascending order in Detailed Milestone Tracking.

## [0.91.0] - 2026-12-28

### Fixed
- **Parser & Const-Eval (`izel_parser`)**: Preserve generic `<...>` depth across nested `()`/`[]` delimiters in `expr.rs` and restore outer scopes after nested blocks in `eval.rs`.
- **Type Checker (`izel_typeck`)**: Unify and apply effect boundaries for `Type::Var` pipelines, make `Row` vs `Row` effect unification order-insensitive with `Pure` filtering, adjust effect variable levels in `check_and_adjust`, enforce `unify_invariant` on mutable pointers and function parameters, check indirect call arity/types/callability, resolve qualified `Expr::Path` overloads, check argument types with integer literal coercion in `apply_selected_call_with_tys`, and emit `given`/`else` and `branch` arm mismatch diagnostics.
- **MIR & Codegen (`izel_mir`, `izel_codegen`)**: Represent `Type::Optional(T)` as tagged `{ i1, T }` LLVM structs with `nil` tag extraction, track `block_exit_bb` across `Assert`-split `Phi` predecessors, coerce `pending_phis` integer widths, decode raw backtick string literals, distinguish `PatternMatch::Unsupported` from `Never`, guard TCO with `forge_def_id`/contracts/terminators, snapshot `HirExpr::Branch` scrutinees, guard `HirExpr::Seek` `try_end` terminators, and skip `StorageLive`/`StorageDead` locals in `Licm`.
- **Query Cache & Driver (`izel_query`, `izel_driver`)**: Key incremental cache lookups by `EmitKind` (`lookup_for_kind`) and emit cached stdout cleanly.
- **Package Manager (`izel_pm`)**: Use `splitn(4, '|')` for legacy advisories, accept trailing commas in `parse_semver_interval`, decode `\uXXXX`/`\UXXXXXXXX` escapes in `manifest.rs`, and verify legacy git lockfile remote URLs in `lockfile.rs`.
- **Linter & Doc Generator (`izel_lint`, `izel_doc`)**: Recurse into nested expressions/blocks for `W0007`/`W0008`/`W0009` and fix `heading_level` calculation in generated docs.
- **Standard Library (`std/http.iz`, `std/json.iz`)**: Accept RFC 9112 empty HTTP reason phrases (`"200 "`) while still rejecting double spaces, and reject lone UTF-16 surrogates (`\uD800`..`\uDFFF`) in JSON strings.
- **WASM Playground (`tools/playground/wasm` & `pkg/`)**: Support nested struct field and Vec index assignment targets, validate struct field existence on assignment, guard `UnaryOp::Neg` non-finite floats, evaluate pipeline LHS at callee `i64` parameter width, and rebuild `tools/playground/pkg/` for `v0.91.0`.

## [0.90.0] - 2026-12-28

### Fixed
- **MIR & Codegen (`izel_mir`, `izel_codegen`)**: Guard `Constant::Nil` equality/inequality against primitive types so `nil` never conflates with `0` or `0.0`, support `OperandKey::Nil` in GVN/CSE, make `Pattern::Literal(Literal::Nil)` type-aware, and keep `Pattern::Or` matching supported siblings while truncating dead instructions on `PatternMatch::Always`.
- **Type Checker (`izel_typeck`)**: Validate `BinaryOp::Pipeline` arity before accumulating callee effects and apply callee effect boundaries to `Type::Var` pipeline targets.
- **Package Manager & REPL (`izel_pm`)**: Fall back across `discover_izelc_candidates()` on `NotFound` in `eval_izel_source_with_izelc` and stop `check_advisory_db_raw` from dropping legacy pipe-delimited advisory lines containing `=`.
- **Linter & LSP (`izel_lint`, `izel_lsp`)**: Traverse `Item::Bridge` in `OverSpecifiedEffectLint` and `collect_impl_locations_in_items`.
- **WASM Playground (`tools/playground/wasm` & `pkg/`)**: Guard float `Add`/`Sub`/`Mul` with `is_finite()`, promote `i64` argument width in `eval_pipeline`, and rebuild `tools/playground/pkg/` for `v0.90.0`.
- **Const-Eval, Driver & Cache (`izel_parser`, `izel_driver`, `izel_query`)**: Guard `UnaryOp::Neg` on non-finite floats, propagate `emit_output` errors and align cache-hit banner casing (`MIR`/`LLVM IR`), bound `TempObjGuard::create_in` retries, and add bounded `AlreadyExists` retries in `IncrementalCache::write_atomic`.

## [0.89.0] - 2026-12-27

### Fixed
- **Typechecker (`izel_typeck`)**: Accumulate callee effects (with effect boundaries) on `BinaryOp::Pipeline` (`Type::Function` and `Type::Var` via fresh effect var) and skip RHS-to-LHS integer literal coercion on `Shl`/`Shr` so `1 << shift_u8` preserves `I32` width.
- **MIR & Codegen (`izel_mir`, `izel_codegen`)**: Introduce distinct `Constant::Nil` so `Literal::Nil` no longer collides with `Constant::Bool(false)`, and treat `Pattern::Or` containing any unsupported subpattern (without an `Always` wildcard) conservatively as `PatternMatch::Never`.
- **WASM Playground (`tools/playground/wasm`, `tools/playground/pkg`)**: Implement real `BinaryOp::Pipeline` invocation (`x |> f` and `x |> f(args...)`), add zero and non-finite float guards to `BinaryOp::Div`, and rebuild `tools/playground/pkg/` to `v0.89.0`.
- **Package Manager (`izel_pm`)**: Instantiate `ReplTempGuard` immediately after atomic `create_new(true)` before `write_all` (eliminating write-failure temp leaks) and add a bounded `AlreadyExists` retry loop.
- **Const Evaluator (`izel_parser`)**: Guard float `Add`, `Sub`, `Mul`, `Div`, and `Rem` with `is_finite()`, returning `ConstValue::Unknown` on `Inf`/`NaN`.
- **LSP (`izel_lsp`)**: Traverse `Item::Weave` methods in `collect_declared_type_names_for_var`.
- **Driver (`izel_driver`)**: Route incremental cache-hit `--emit mir`/`--emit llvm` stdout through `emit_output` for identical banner formatting.
- **Docs (`docs/ROADMAP_TO_V1.md`, `docs/ci_workflow_notes.md`)**: Align detailed roadmap heading (`Shipped` through `v0.88.0`; `v0.89.0` `In Release`) and list the 3 checksummed packaging manifests in `publish-release` notes.

## [0.88.0] - 2026-12-27

### Fixed
- **Type Checker Shifts, Non-Primitive Bitwise & Pipeline (`crates/izel_typeck/src/lib.rs`)**: Allow mixed-width integer shifts (`<<`/`>>`) returning the LHS integer type, reject non-primitive bitwise operands (`&`/`|`/`^`), and validate `|>` pipeline right-hand sides for callable `Type::Function` arity and parameter compatibility.
- **MIR Pattern Match Semantics (`crates/izel_mir/src/lower.rs`)**: Replace `Option<Operand>` with `PatternMatch::{Always, Cond, Never}` in `emit_pattern_match` so unsupported patterns (`Variant`/`Struct`/`Tuple`/`Slice`) emit an explicit jump to the next arm rather than silently matching unconditionally or collapsing `Pattern::Or` arms.
- **Package Manager REPL Temp Guard (`crates/izel_pm/src/main.rs`)**: Use atomic `create_new(true)` (`O_CREAT | O_EXCL`) with a monotonic sequence suffix and a `Drop`-backed `ReplTempGuard` so temporary REPL files cannot collide or leak on error.
- **LSP Static Declaration Traversal (`crates/izel_lsp/src/lib.rs`)**: Include `Item::Static` in `collect_declared_type_names_for_var` so hover and type-name resolution find user-defined types on `static` bindings.
- **Const Evaluator Completeness (`crates/izel_parser/src/eval.rs`)**: Add lexicographical `<`/`>`/`<=`/`>=` comparisons for `ConstValue::String`, reject non-finite float `%` results (`NaN`/`Inf`), and enforce `is_mut` mutability tracking for `Stmt::Assign` inside `eval_block`.
- **WASM Playground Float Remainder (`tools/playground/wasm/src/lib.rs`)**: Add `(Value::Float, Value::Float)` support to `BinaryOp::Rem` with zero-divisor and non-finite result guards.
- **Stage-3 Verification Suite & Packaging CLI (`tools/bootstrap/stage3_suite.sh`, `packaging/update_checksums.py`)**: Preserve exact non-zero exit codes in all four non-`timeout` fallback branches of `stage3_suite.sh` and anchor `update_checksums.py`'s default `--packaging-dir` off `Path(__file__).resolve().parent`.
- **Roadmap Timeline Integrity (`docs/ROADMAP_TO_V1.md`)**: Restore the missing `v0.86.0` milestone row/summary, align the `v0.87.0` theme and date, and record `v0.88.0`.

## [0.87.0] - 2026-12-27

### Fixed
- **MIR Branch Lowering (`crates/izel_mir/src/lower.rs`)**: Lower `HirExpr::Branch` through an explicit sequential pattern-match and guard decision chain supporting literal and `Or` patterns, real guard fallthrough to the next arm, and non-`Error`/non-diverging result type inference.
- **MIR Typed `SwitchInt` Folding (`crates/izel_mir/src/optim.rs`)**: Track single-definition constant locals in `ConstFold` so `SwitchInt` folding uses the discriminant local's declared integer width and signedness rather than inferring width solely from literal magnitude.
- **Type Checker Binary Operator Validation (`crates/izel_typeck/src/lib.rs`)**: Enforce primitive operator compatibility in `resolve_binary_op` (rejecting non-numeric arithmetic such as `bool + bool` or `str - str`) and emit diagnostics on invalid logical (`&&`/`||`) and bitwise/shift (`&`/`|`/`^`/`<<`/`>>`) operands.
- **LSP Dual & Bridge Traversal (`crates/izel_lsp/src/lib.rs`)**: Traverse `Item::Dual` in `collect_impl_locations_in_items` and both `Item::Dual` and `Item::Bridge` in `collect_declared_type_names_for_var`.
- **Driver Exclusive Temp Object Guard (`crates/izel_driver/src/main.rs`)**: Replace predictable temp object paths with `TempObjGuard` using `create_new(true)` (`O_CREAT | O_EXCL`) and `Drop` cleanup so partial `.o` files are never leaked on early emission or link errors.
- **WASM Playground Bytes Concatenation (`tools/playground/wasm/src/lib.rs`)**: Add `(Value::Bytes, Value::Bytes)` support to `BinaryOp::Add`.
- **Const Evaluator Completeness (`crates/izel_parser/src/eval.rs`)**: Support float `%` (with zero-divisor guard) and lexicographical `<`/`>`/`<=`/`>=` comparisons on `ConstValue::Bytes`.
- **Packaging Tests & Stage-3 Suite (`packaging/test_update_checksums.py`, `tools/bootstrap/stage3_suite.sh`)**: Anchor packaging test paths off `Path(__file__).resolve().parent` and propagate non-zero compile/run exit codes in the Stage-3 verification suite.

## [0.86.0] - 2026-12-27

### Fixed
- **WASM Playground `Value::Bytes` Operations (T7)**: Restored `len()`, `byte_at()`, ordering comparisons (`<`/`<=`/`>`/`>=`), and indexing (`b[i]`) for `Value::Bytes` literals in `tools/playground/wasm/src/lib.rs`, fixing the v0.85.0 regression on byte-string builtins.
- **Non-Clobbering Temporary Object Paths (T6)**: Replaced `<out>.o` temporary object paths in `crates/izel_driver/src/main.rs` (`--emit bin` and `-o`) with unique PID/counter temp files in `std::env::temp_dir()`, preventing `izelc app.iz -o app` from overwriting and deleting pre-existing user `.o` files.
- **Unified Const-Eval & `Bytes` Binary Ops (T1 + T2)**: Added `ConstValue::Bytes` `+`/`==`/`!=` support in `crates/izel_parser/src/eval.rs` and unified `crates/izel_typeck/src/eval.rs` by re-exporting `izel_parser::eval::{eval_expr, ConstValue}`, eliminating the divergent eager-eval duplicate.
- **Linter `bridge` Traversal (T4)**: Added `ast::Item::Bridge(b) => visit_items(&b.items, f)` in `crates/izel_lint/src/lib.rs`, eliminating false-positive unused-import warnings for types referenced inside `bridge` blocks.
- **IPv4 Octet Overflow Guard (T5)**: Moved the `digits > 3` rejection inside the `url_is_valid_ipv4_span` digit loop in `std/url.iz` before `val * 10`, preventing integer overflow on 10+ digit octets.
- **Packaging Checksum Hardening & Workflow Docs (T9)**: Made Homebrew `sha256` replacement case-insensitive and validated all 3 expected Homebrew platform URLs in `packaging/update_checksums.py`, expanded `packaging/test_update_checksums.py`, and updated `docs/ci_workflow_notes.md` (`lint-and-test` steps and 8 release assets).
- **Stage-3 Suite Timeout Diagnostics & CI Budget (T8 + T10)**: Distinguished exit code `124` timeouts from compile/runtime failures in `tools/bootstrap/stage3_suite.sh` and raised CI's outer `stage3_suite.sh` timeout from `300s` to `480s` to cover `t10`'s internal `360s` budget.

## [0.85.0] - 2026-12-27

### Fixed
- **MIR Constant Folding (T3)**: Guarded `BinOp::Lt`, `BinOp::Le`, `BinOp::Gt`, and `BinOp::Ge` on untyped `Constant::Int` to `0..=127` in `crates/izel_mir/src/optim.rs`, preventing narrow/signed width miscompilations.
- **Lossless `ByteStr` Eval & WASM (T1 + T7)**: Added `ConstValue::Bytes(Vec<u8>)` in `crates/izel_parser/src/eval.rs` and `crates/izel_typeck/src/eval.rs` and `Value::Bytes(Vec<u8>)` in `tools/playground/wasm/src/lib.rs`, preserving raw `0x80..=0xff` bytes without `from_utf8_lossy` corruption.
- **Lossless `ByteStr` Doc Rendering (T4)**: Replaced lossy UTF-8 rendering in `crates/izel_doc/src/lib.rs` with explicit byte-escaping (`\x{:02x}` for non-printable/non-ASCII bytes).
- **Nested & Mutable-Downgrade Pointer Method Lookup (T2)**: Updated `method_lookup_targets` in `crates/izel_typeck/src/lib.rs` to walk arbitrarily nested `Type::Pointer` layers and include immutable `*T` fallbacks for `*~T` receivers.
- **HTTP Short-Write Status Preservation (T5)**: Set `io_last_status(-1)` on short writes (`w >= 0 && w < len`) in `std/http.iz` `http_write_step`, and added a live loopback integration test for `http_raw_request`.
- **Lazy Borrow-Check `SourceMap` Init (T6)**: Deferred `read_loaded_sources` and `build_diagnostic_source_map` in `crates/izel_driver/src/main.rs` so they run only when emitting human-mode borrow diagnostics.
- **Bootstrap & CI Timeout Diagnostics (T8 + T10)**: Wrapped Stage-3 smoke verification blocks and `clang` link steps in `tools/bootstrap/self_host_bootstrap.sh` with `run_stage`, added explicit exit-code `124` timeout reporting to both `self_host_bootstrap.sh` and `.github/workflows/ci.yml`, and added a 300s timeout to `stage3_suite.sh` in CI.
- **Packaging Checksum Assertions & CI Tests (T9)**: Asserted non-zero match counts in `packaging/update_checksums.py` (`populate_homebrew`, `populate_winget`), added `packaging/test_update_checksums.py`, and wired it into CI `lint-and-test`.

## [0.84.0] - 2026-12-26

### Fixed
- **Raw byte-string representation (`izel_parser`, `izel_ast_lower`, `izel_mir`, `izel_codegen`)**: Added `ast::Literal::ByteStr(Vec<u8>)` and `izel_mir::Constant::Bytes(Vec<u8>)` so `\x80`–`\xFF` escapes in `b"..."` literals preserve exact single raw bytes through AST, MIR, and LLVM IR instead of UTF-8-encoding them as 2-byte characters.
- **Slice/pointer method keys & `draw` `trait_impls` merge (`izel_typeck`)**: Disambiguated `method_target_name` for `Type::Slice(inner)` (`[T]`) and `Type::Pointer(inner, is_mut, _)` (`*T` / `*~T`) with auto-deref fallback in `method_lookup_targets`, and merged non-colliding drawn `trait_impls` instead of dropping valid `impl LocalWeave for DrawnShape` entries.
- **Width-invariant MIR `Eq`/`Ne` folding (`izel_mir`)**: Guarded `ConstFold` `BinOp::Eq`/`Ne` on `Constant::Int` to `0..=127` so out-of-range constants are never mis-folded across narrow integer widths (e.g., `256 == 0` or `-1 == 255` as `u8`).
- **DocGen `Static` & `Bridge` rendering (`izel_doc`)**: Rendered `ast::Item::Static` (with `~` mutability marker) and `ast::Item::Bridge` (with optional ABI and nested FFI `forge` items) in `DocGenerator::generate_item`.
- **HTTP raw-request short-write guard (`std/http.iz`)**: Routed `http_raw_request` through `http_write_step` so zero-byte or partial TCP writes fail instead of waiting on a truncated request.
- **Borrow-check source-mapped diagnostics (`izel_driver`)**: Emitted human-mode borrow-check errors through `build_diagnostic_source_map` and `izel_diagnostics::emit` (with error codes, file paths, and spans), and hardened `build_diagnostic_source_map` against `id == 0` underflow, duplicate IDs, and poisoned-lock unwraps.
- **Playground clipboard fallback (`tools/playground/main.js`)**: Fell back to `document.execCommand("copy")` when `navigator.clipboard.writeText` rejects instead of returning early with `"Copy failed"`.
- **Bootstrap & CI per-stage timeouts (`tools/bootstrap/self_host_bootstrap.sh`, `.github/workflows/ci.yml`)**: Wrapped Stage-1 through Stage-5 bootstrap compilations with configurable `timeout` guards and failure log tails.
- **Release packaging checksum automation (`packaging/update_checksums.py`, `.github/workflows/release.yml`)**: Added `packaging/update_checksums.py` and wired `publish-release` to attach checksum-populated Homebrew (`izel.rb`), Winget (`VoxDroid.Izel.yaml`), and Scoop (`izel.json`) manifests alongside `SHA256SUMS.txt`.

## [0.83.0] - 2026-12-26

### Fixed
- **Byte-string escape decoding (`izel_ast_lower`)**: Decoded standard (`\n`, `\r`, `\t`, `\0`, `\\`, `\"`, `\'`) and `\xNN` hex escapes in non-raw `b"..."` literals in `decode_byte_str_literal` while preserving raw `br#*"..."#*` payloads verbatim.
- **Draw `trait_impls` & slice-method isolation (`izel_typeck`)**: Added `impl_target_key` (covering `slice`/pointer targets alongside `Prim`/`Path`) and snapshotted/restored `trait_impls` across colliding `draw` imports.
- **Typed `i128` constant folding (`izel_mir`)**: Added explicit `Some(PrimType::I128)` arms to `ConstFold` for `Div`, `Rem`, and `Shr` so signed 128-bit negative constants continue folding while untyped `_ =>` remains guarded.
- **Weave `impl` doc rendering (`izel_doc`)**: Rendered `## Impl: {weave} for {target}` when `ast::Impl::weave` is present.
- **HTTP short-write guard (`std/http.iz`)**: Rejected `w < 0 || w < http_raw_str_len(chunk)` in `http_write_step` so zero-byte or partial writes fail cleanly while empty chunks still succeed.
- **Git selector exclusivity & multi-file diagnostics (`izel_pm`, `izel_resolve`, `izel_driver`)**: Rejected specifying more than one of `tag`, `branch`, or `rev` in `fetch_git_dependency`, and registered imported module sources by `SourceId` in `build_diagnostic_source_map`.
- **Playground copy guard & Stage-3 compile timeouts (`tools/playground`, `tools/bootstrap`)**: Added clipboard feature-detection, `.catch` error handling, fallback copy, and debounced timer cleanup in `tools/playground/main.js`, plus configurable `STAGE3_COMPILE_TIMEOUT`/`STAGE3_SELFHOST_TIMEOUT` and stderr tails on mismatch in `tools/bootstrap/stage3_suite.sh`.
- **CI concurrency & docs (`ci.yml`, `docs/ci_workflow_notes.md`)**: Serialized `publish-coverage-badge` with a `concurrency` group (`cancel-in-progress: false`) and updated `docs/ci_workflow_notes.md` to match the 5-job CI split.

## [0.82.0] - 2026-12-26
### Fixed
- **AST Lowering (`izel_ast_lower`)**: Lower `Char`, `Byte`, and `ByteStr` literal patterns in `lower_pattern_inner` using shared literal decoders instead of falling through to `ast::Pattern::Wildcard`.
- **Type Checker (`izel_typeck`)**: Snapshot and restore `method_env` entries across colliding `draw` imports so drawn `impl` blocks cannot leak methods onto local types.
- **MIR Optimizer (`izel_mir`)**: Guard `ConstFold` untyped fallback arms for `Div`, `Rem`, and `Shr` against negative operands where signed and unsigned semantics diverge.
- **Linter & Doc Generator (`izel_lint`, `izel_doc`)**: Assign synthetic prefixes to non-`Path`/`Prim` `impl` blocks in `OverSpecifiedEffectLint` to prevent flat top-level effect collisions, and emit `## Impl:` sections in `DocGenerator`.
- **Standard Library (`std/http.iz`)**: Preserve non-zero `io_last_status` from the 1-byte overflow probe on exact-4 MiB reads instead of unconditionally resetting status to `0`.
- **Package Manager (`izel_pm`)**: Enforce `4..=64` hex length bounds on `validate_git_ref("rev", ...)`.
- **Playground & Bootstrap (`tools/playground`, `tools/bootstrap`)**: Guard `sendJson` against already-sent/ended/destroyed responses, catch unhandled `handleRuntimeRequest` errors, add `Allow: GET, HEAD` on static `405`, serve `/izel_icon.png`, wire the `copySrc` button, expand `server.test.js`, and add per-test timeouts and stderr capture to `stage3_suite.sh`.
- **Docs & CI (`.github/workflows`)**: Fix `Detailed Milestone Tracking` heading drift in `docs/ROADMAP_TO_V1.md`, enforce it in `release.yml` `verify-version`, and split `gh-pages` coverage badge publishing into a separate least-privilege job in `ci.yml`.

## [0.81.0] - 2026-12-26

### Fixed
- **Parser Pattern Literals (`crates/izel_parser`)**: Handled `Char`, `Byte`, and `ByteStr` literals (terminated and unterminated) in `parse_pattern_inner`, emitting `NodeKind::Error` for unterminated literals instead of silently dropping tokens.
- **Typeck Colliding `draw` Side-Table Isolation (`crates/izel_typeck`)**: Removed drawn `shape_layouts`, `derived_weaves`, `shape_invariants`, and `weaves` entries when a colliding local item existed without those attributes, and snapshotted/restored `custom_error_types` across colliding `scroll` draws.
- **MIR `ConstFold` Unsigned Comparison Guard (`crates/izel_mir`)**: Stopped `ConstFold` from folding sign-ambiguous negative relational comparisons (`Lt`/`Le`/`Gt`/`Ge`) on untyped `Constant::Int(i128)` values so `u128` comparisons with the MSB set are never miscompiled.
- **Effect Linter Member Calls & Slice `impl`s (`crates/izel_lint`)**: Prefixed `Expr::Member` method calls in `collect_block_calls` so receiver method calls no longer collide with unrelated local pure forges to emit false-positive `W0011`, and collected non-`Path`/`Prim` `impl` blocks in `collect_scoped` to match `check_scoped`.
- **HTTP Content-Length Status & 4 MiB Truncation Guard (`std/http.iz`)**: Updated `http_content_length` to distinguish absent headers (`io_last_status == 0`) from malformed/smuggled/overflow headers (`io_last_status == -1`), and added bounded 4 MiB read helpers (`http_read_bounded`, `http_read_bounded_hex`) that set `io_last_status == -2` and return `""` instead of silently truncating oversized responses.
- **Package Manager Git Ref & Lockfile Version Validation (`crates/izel_pm`)**: Verified `pkg.version == spec.ref_label()` for Git dependencies in `verify_project_lockfile_content`, and tightened `validate_git_ref` to reject internal dot/lock path segments (`a/.b`, `a./b`, `a.lock/b`) and non-hex `rev` values.
- **Playground Server & Live HTTP Tests (`tools/playground`)**: Distinguished `PAYLOAD_TOO_LARGE` (`413`) from general stream errors (`400`) with a `headersSent`/`writableEnded`/`destroyed` guard, returned `405` (`Allow: POST`) for non-`POST` `/api/run` requests, accepted default port `:80` in `isAllowedLocalHost`, and expanded `server.test.js` coverage for `413` headers/JSON, `405`, `400` non-string `source`, and rejected runner promise cleanup.
- **Docs & Release CI Hardening (`docs/`, `.github/workflows/`)**: Fixed stale `ROADMAP_TO_V1.md` milestone header theme, documented `server.test.js` in `docs/ci_workflow_notes.md`, tightened `release.yml` `verify-version` to enforce roadmap header/table theme parity, and pinned all GitHub Actions in `ci.yml`, `nightly.yml`, and `release.yml` to commit SHAs.

## [0.80.0] - 2026-12-26

### Fixed
- **Standard Library (`std/http.iz`)**: Restored `i32::MAX` (`214748364` / `d > 7`) overflow guard in `http_content_length` to match its 32-bit `int` (`PrimType::I32`) accumulator and return type, preventing silent 32-bit wraparound on values `>= 2147483648` (with runtime overflow regression tests).
- **Playground Server & Tests (`tools/playground/server.js`, `server.test.js`)**: Fixed `readRequestBody` to pause instead of synchronously destroying the socket on `> MAX_BODY_BYTES`, flushing HTTP `413` with `Connection: close` before socket teardown; tightened `isAllowedLocalHost` against path/query/fragment suffixes; added injectable runner and deterministic tests for `413`, `HEAD`, `405`, and `MAX_CONCURRENT_RUNS` `429` saturation.
- **Parser (`izel_parser`)**: Split unterminated string literals (`terminated: false`) in `parse_bridge_after_keyword` and `parse_pattern` into `NodeKind::Error` nodes.
- **Typechecker (`izel_typeck`)**: Snapshotted and restored bare-name companion side-tables (`weaves`, `shape_layouts`, `derived_weaves`, `shape_invariants`) across colliding `Draw` imports.
- **Linter (`izel_lint`)**: Added `resolve_qualified` in `OverSpecifiedEffectLint::check_forge` so relative qualified calls (e.g., `Inner::leaf()`) resolve against the enclosing `prefix` stack instead of being treated as opaque.
- **Package Manager (`izel_pm`)**: Unified `is_valid_git_ref_label` with `resolve::validate_git_ref` (accepting `HEAD` and validated `tag=`/`branch=`/`rev=` labels while rejecting `//`, whitespace/control chars, `.lock`, and invalid prefixes).
- **CI & Docs (`.github/workflows/ci.yml`, `docs/ROADMAP_TO_V1.md`)**: Moved `gh-pages` coverage-badge auth from `git -c` argv to `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_0`/`GIT_CONFIG_VALUE_0` environment variables and aligned `ROADMAP_TO_V1.md` milestone summary ranges and wording.

## [0.79.0] - 2026-12-26

### Fixed
- **T1 (`izel_parser`)**: Emit `NodeKind::Error` in `parse_primary` when lexed `Str`, `InterpolatedStr`, `Char`, `Byte`, or `ByteStr` tokens have `terminated: false`.
- **T2 (`izel_typeck`)**: Key `handled_modules` by canonical path + draw prefix so re-drawing the same module under a new alias registers its prefix, and snapshot/restore non-`Forge` items (`shape`, `dual`, `scroll`, `weave`) on colliding draws.
- **T4 (`izel_lint`)**: Track a namespace prefix stack for nested `ward`/`dual`/`impl`/`weave` items in `OverSpecifiedEffectLint` and resolve unqualified sibling calls in enclosing scopes before top-level `local_forge_effects`.
- **T5 (`std/http.iz`)**: Preserve `io_last_status` across `http_raw_str_free` in `http_post` and `http_write_host_header`, and widen `http_content_length` overflow guard from `i32::MAX` to 64-bit `i64::MAX`.
- **T6 (`izel_pm`)**: Allow valid `/` git ref labels (e.g., `branch=release/v1`) in `resolve_cached_git_dir` so canonical SHA-256 cache directories are hashed cleanly.
- **T7/T8 (`tools/playground/server.js`, `.github/workflows/ci.yml`)**: Enforce exact `application/json` media-type check, localhost `Host` validation, concurrency cap (`MAX_CONCURRENT_RUNS = 4`), explicit public static file allowlist, and run automated `tools/playground/server.test.js` in CI.
- **T9/T10 (`docs/ROADMAP_TO_V1.md`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`)**: Align roadmap baseline (`v0.21.0`) and shipped checkboxes, switch `gh-pages` badge push to `http.extraheader` auth, scan all release docs for C1 control bytes, and verify unique roadmap version rows.

## [0.78.0] - 2026-12-26

### Fixed
- **T1 (`izel_lexer`)**: Guarded `lex_char` and `lex_byte_literal` against `\r` (CRLF) line breaks and flagged unmatched `}` at `brace_depth == 0` in `lex_interpolated_string`.
- **T2 (`izel_resolve`, `izel_typeck`)**: Recorded canonical `draw_target_paths` when re-drawing an already-loaded module scope (`Some(sym) if sym.is_module`) and prevented multi-directory leaf aliases from overwriting earlier bindings in `TypeChecker`.
- **T4 (`izel_lint`, `izel_ast_lower`)**: Checked `qualified_forge_effects` before builtin effect heuristics to prevent shadowing on qualified calls, keyed `Impl` targets by full path (`segs.join("::")`), and accepted `NodeKind::PathExpr` parent weaves in `lower_weave`.
- **T5 (`std/http.iz`)**: Preserved `io_last_status` across `http_raw_str_free` in `http_send_response`.
- **T6 (`izel_pm`)**: Added failed-state memoization to `solve_backtrack` and moved already-selected fast-path checks ahead of step-budget decrements.
- **T7 (`tools/playground/server.js`)**: Wrapped `spawn` in temp-dir cleanup `try/catch`, attached an `'error'` listener to Windows `taskkill`, enforced `fs.realpathSync` symlink containment in `safeResolveStaticPath`, and enforced `Content-Type: application/json` + localhost `Origin` checks on `POST /api/run`.
- **T9/T10 (`docs/ROADMAP_TO_V1.md`, `.github/workflows/release.yml`)**: Synced `ROADMAP_TO_V1.md` subtitle and ASCII escapes, added C1 control-byte and `In Release` row guards to `verify-version`, and switched `upload-artifact` to `if-no-files-found: error` using `matrix.archive`.

## [0.77.0] - 2026-12-25
### Fixed
- **Resolver / Typeck / Driver (`crates/izel_resolve`, `crates/izel_typeck`, `crates/izel_driver`)**: Recorded per-`draw` canonical target paths (`draw_target_paths`) and wired `ast_modules_by_path` into `TypeChecker` to isolate multi-directory same-basename modules without namespace conflation, and replaced unchecked map indexing in `izel_driver`.
- **Stdlib HTTP (`std/http.iz`)**: Reset `http_raw_set_io_last_status(-1)` before `http_send_response`'s validation early return.
- **Package Manager (`crates/izel_pm`)**: Upgraded `compute_package_checksum` to SHA-256 (`sha256:<64-hex>`), added `compute_artifact_checksum`, rejected extraneous locked packages in `verify_lockfile_integrity`, and added visited-state memoization plus a step budget to `solve_backtrack`.
- **Playground Server (`tools/playground/server.js`)**: Spawned child runs in a detached process group killed cleanly on timeout/limit, capped `stdout`/`stderr` at 1 MB, and guarded temp-dir setup and `/api/run` with `try/catch`.
- **Lexer (`crates/izel_lexer`)**: Allowed `\{`, `\}`, and `` \` `` escapes in interpolated strings, resynchronized recovery on multi-char/multi-byte `'ab'`/`b'ab'` literals, and rejected `\x80..\xFF` in Unicode string/char literals.
- **Linter (`crates/izel_lint`)**: Narrowed `! alloc` `mem_*` matching to allocating primitives (`mem_alloc`/`mem_calloc`/`mem_realloc`/`mem_free`), aligned `alloc`/`malloc` matching with `is_known_builtin_effect_call`, and qualified `Type::method()` effect lookups.
- **Bootstrap & Release Gates (`tools/bootstrap/stage3_suite.sh`, `.github/workflows/release.yml`, `docs/ROADMAP_TO_V1.md`)**: Printed failure log tails and `cmp`/`diff -u` context before temp cleanup in `stage3_suite.sh`, synced `ROADMAP_TO_V1.md` milestone rows, and enforced roadmap table presence in `release.yml`'s `verify-version`.

## [0.76.0] - 2026-12-25
### Fixed
- **Incremental Query Cache (T6)**: Replaced hardcoded Unix architecture `O_NOFOLLOW | O_NONBLOCK` octal constants in `izel_query/src/cache.rs` with portable `libc::O_NOFOLLOW | libc::O_NONBLOCK` across all Unix targets.
- **Codegen (T3)**: Aligned `BinOp::Shl | BinOp::Shr` signedness in `MirCodegen::gen_rvalue` with `is_unsigned_rvalue` (independent LHS/RHS operand signedness) and emitted 128-bit `Constant::Int` literals via `const_int_arbitrary_precision` instead of truncating to 64 bits.
- **Lexer (T1)**: Enforced ASCII/byte validation for nested `b"..."`, `b'...'`, and `br#"..."#` literals inside interpolated strings and for top-level `br#"..."#` raw byte strings.
- **Resolver & Driver (T2)**: Recorded module aliases on cache hits in `izel_resolve` and preserved distinct same-basename modules across directories in `loaded_module_paths` / `izel_driver` instead of last-writer-wins overwrites.
- **Linter (T4)**: Merged `OverSpecifiedEffectLint` local forge effects across same-named `ward`/`dual`/`impl`/`weave` methods, recognized `mem_*`/`realloc`/`calloc` under `! alloc`, and excluded non-allocating `str_len`/`str_byte_at`.
- **Stdlib & JIT Tests (T5)**: Reset `io_last_status` to `-1` before validation early returns in `std/http.iz` (`http_raw_request`, `http_get`, `http_get_hex`, `http_post`) and added `izel_io_set_last_status` to `v0292_all_jit_maps`.
- **Playground Server, Installer & Bootstrap Suite (T7–T9)**: Converted `runIzelSource` in `tools/playground/server.js` to non-blocking `spawn` with timeout/kill, added `try/catch` and body-less `HEAD` support in `serveStatic`, moved post-swap `.old` cleanup outside the rollback `try/catch` in `install.ps1`, and added explicit `[FAIL]` diagnostics for compile and `t10` fixed-point errors in `tools/bootstrap/stage3_suite.sh`.

## [0.75.0] - 2026-12-25
### Fixed
- **Codegen (T3)**: Fixed regression where `(u32_local, const)` comparisons/div/rem emitted signed `SLT`/`SDIV` by inferring unsignedness for non-negative integer constants paired with unsigned locals, and fixed `is_unsigned_rvalue` to use LHS signedness for `Shl`/`Shr` shifts.
- **Linter (T4)**: Fixed regression where `box_*` and `free` triggered false-positive `W0011` warnings under `! alloc`, and updated `OverSpecifiedEffectLint` to collect nested `forge` items inside `Dual`/`Ward` via `visit_items`.
- **Runtime & Stdlib (T5)**: Added `@intrinsic("io_set_last_status")` and `http_close_preserving_status` in `std/http.iz` so `http_last_status()` is no longer clobbered by socket cleanup on write/read failure; recycled reserved thread handle IDs on `izel_thread_spawn_add` failure.
- **Incremental Query Cache (T6)**: Fixed Linux `aarch64`/`arm` `O_NOFOLLOW` constant (`0o100000` instead of x86_64 `0o400000`) in `izel_query/src/cache.rs` so symlink protection is not silently bypassed on ARM64.
- **Playground Server (T7)**: Moved `new URL(req.url, ...)` validation to the top of `http.createServer` in `tools/playground/server.js` so malformed URLs cleanly return `400 Bad Request` instead of throwing an unhandled rejection.
- **Lexer & Lowering (T1)**: Propagated `terminated` status from nested literals inside `{...}` in `lex_interpolated_string`, rejected `\u{...}` and non-ASCII characters in byte strings/literals, and strengthened `izel_ast_lower` escape value assertions.
- **Driver & Resolver (T2)**: Added canonical `loaded_module_paths` tracking in `izel_resolve` and keyed `izel_driver` memoized AST lookups by canonical `PathBuf` instead of full source text.
- **Bootstrap, Installer, Release Gate & Roadmap (T8–T10)**: Reported failing stage-3 binary ID/name explicitly in `stage3_suite.sh`, pre-cleaned stale `$StdOld` before swap in `install.ps1`, expanded `.github/workflows/release.yml` `verify-version` checks for `ROADMAP_TO_V1.md` and `SECURITY.md`, and synced `docs/ROADMAP_TO_V1.md` through `v0.75.0`.

## [0.74.0] - 2026-12-25

### Fixed
- **Typechecker & Driver (`izel_typeck`, `izel_driver`)**: Restored caller `overload_env` and `effect_boundaries` unconditionally after `draw` even when `prev_env` is `None`; reused memoized `ast_mod_path:{mod_key}` ASTs from `query_db` when populating `typeck.ast_modules` to avoid duplicate lowering and basename collisions.
- **Lexer & AST Lowering (`izel_lexer`, `izel_ast_lower`)**: Wired `eat_escape -> bool` across all 5 literal lexers so invalid or truncated escapes set `terminated: false`; validated Unicode scalar values (`<= 0x10FFFF`, non-surrogate, max 6 hex digits, no leading `_`); fixed unterminated `Char`/`Byte` literal prefix stripping and added `\xHH`/`\u{...}` escape decoding in AST lowering.
- **Codegen Signedness (`izel_codegen`)**: Required both operands to be unsigned (`&&`) for mixed signed/unsigned `Lt`/`Le`/`Gt`/`Ge` comparisons and in `is_unsigned_rvalue` (`Rvalue::Binary` widening).
- **Runtime Handle Recycling & HTTP Helpers (`izel_codegen`, `std/http.iz`)**: Added `free_ids` handle recycling pools to `NetRegistry` and `SyncRegistry` on close/free/join; added `http_last_status()` and `http_is_ok(resp)` in `std/http.iz` to distinguish transport/validation errors from valid responses.
- **Query Cache & Package Manager (`izel_query`, `izel_pm`)**: Added BSD `O_NOFOLLOW | O_NONBLOCK` target constants (`ios`, `freebsd`, `openbsd`, `netbsd`, `dragonfly`); classified empty candidate lists `Some(&[])` as `missing_pkg` in `solve_backtrack`.
- **Linter & Doc Generator (`izel_lint`, `izel_doc`)**: Expanded `OverSpecifiedEffectLint` builtin allowlist (`alloc`/`malloc`/`free`/`vec_`/`map_`/`str_`/`box_`) and tracked module-local `forge` effects to avoid opaque-call over-suppression; added `###` headings, inline `` `code` `` HTML rendering, generic parameters, `requires`/`ensures` contracts, and `Scroll` variant payloads in `izel_doc`.
- **Formatter, Grammar & Playground (`izel_fmt`, `tree-sitter-izel`, `tools/playground`)**: Reset `last_was_generic_close` and `last_token` on `Comment` tokens and stopped inserting a space before `[` after generic `>`; allowed chained `call_expr` and raw/byte strings in `grammar.js`; rejected NUL bytes and guarded `new URL(...)` in `tools/playground/server.js`.
- **Bootstrap, Installers & Roadmap (`stage3_suite.sh`, `install.sh`, `install.ps1`, `docs/ROADMAP_TO_V1.md`)**: Preserved `\n` line boundaries for multiline assertions in `stage3_suite.sh`; kept `.old` binary backups until after `std.new -> std` succeeds and tracked newly installed binaries on rollback in `install.sh` and `install.ps1`; normalized `ROADMAP_TO_V1.md` metrics and updated `Detailed Milestone Tracking`.

## [0.73.0] - 2026-12-25

### Fixed
- **Standard Library (`std/collections.iz`)**: Fixed `strmap_update_existing` initial bucket computation to use `map_hash_bucket(h1, cap)` consistently with all other `StrMap` operations, and documented `vec_reserve` vs `vec_push_grow` OOM ownership semantics.
- **Documentation (`docs/ROADMAP_TO_V1.md`)**: Restored the `v0.71.0` milestone row, added a distinct `v0.72.0` summary row, and added `v0.73.0`.
- **Driver & Type Checker (`izel_driver`, `izel_typeck`)**: Wired canonical `PathBuf`-keyed `loaded_csts_by_path` into driver incremental fingerprinting and HIR module lowering; guarded `overload_env` insertion on `if let Some(drawn_ov)` and synchronized `env`/`overload_env`/`effect_boundaries` restoration in `Item::Draw`.
- **Optimizer & Codegen (`izel_opt`, `izel_codegen`)**: Validated multiplier constants with `matches_dst_width` in `BinOp::Mul` strength reduction to prevent signed `1 << 63` overflow; stopped promoting mixed signed/unsigned `Div`/`Rem` to `udiv`/`urem`.
- **Package Manager & Query Cache (`izel_pm`, `izel_query`)**: Enabled backtracking past candidate branches that depend on missing registry packages; added `O_NONBLOCK` alongside `O_NOFOLLOW` and bounded `.meta` reads (`64 KiB` cap) in `IncrementalCache::lookup`.
- **Lexer & AST Lowerer (`izel_lexer`, `izel_ast_lower`)**: Stripped `b`/`br`/`#`/`"` delimiters when lowering `TokenKind::ByteStr` and returned validity status from `eat_escape` for unknown/truncated escapes.
- **Diagnostics (`izel_diagnostics`)**: Replaced remaining raw `lower.contains(...)` checks with word-bounded `has_phrase(...)` and restricted `has_using_call` whitespace skipping to horizontal spaces and tabs.
- **Formatter & Grammar (`izel_fmt`, `tree-sitter-izel`)**: Tracked explicit `last_was_generic_close` state with `OpenBracket` spacing in `Formatter`, and added `$.call_expr` to `deref_lhs` in `grammar.js`.
- **Bootstrap & Installers (`self_host_bootstrap.sh`, `install.sh`, `install.ps1`)**: Required regular files (`-f`) for `CLANG_BIN` and preserved line boundaries in `normalize_ws`; removed `|| true` on `.old` binary backup with pre-existing binary tracking in `install.sh` and wrapped each rollback step in `try/catch` in `install.ps1`.

## [0.72.0] - 2026-12-25

### Fixed
- **Lexer (`izel_lexer`)**: Added top-level raw byte string (`br"..."` / `br#"..."#`) support in `lex_ident_or_keyword` matching `lex_interpolated_string`, and gated backslash escape skipping in `lex_interpolated_string` on `brace_depth == 0`.
- **Resolver & Type Checker (`izel_resolve`, `izel_typeck`)**: Added canonical `PathBuf`-keyed `loaded_csts_by_path` alongside `loaded_csts` so distinct directories with identical module basenames do not overwrite each other; stopped inserting empty `overload_env` entries on non-overloaded `draw` forges and decoupled `prev_overloads`/`prev_boundary` restoration from `prev_env`.
- **MIR Optimizer (`izel_opt`)**: Enforced operand signedness matching on `BinOp::Mul` strength reduction and guarded `width == 0` in `AlgebraicSimplification::simplify_rvalue`.
- **Diagnostics (`izel_diagnostics`)**: Replaced decoupled `using` + `using(` matching with adjacent word-bounded call scanning, tightened `zone` escape/converge matching to explicit inflected words, and word-bounded `"not found"` / `"unknown identifier"` inference.
- **Standard Library (`std/collections.iz`)**: Fixed `strmap_put_grow` silent insert drops on cap/OOM by returning `nil` (freeing the old buffer), added single-pass `strmap_update_existing` for existing-key updates, fixed `vec_push_grow` old-buffer leak on `vec_reserve` failure, and aligned the `map_hash_str_key2` doc comment.
- **Package Manager & Query Cache (`izel_pm`, `izel_query`)**: Replaced greedy BFS in `resolve_dependency_graph` with a deterministic recursive backtracking solver; hardened `ArtifactCache::lookup` with `O_NOFOLLOW` single-descriptor reads, `u64` size parsing, and unknown `.meta` key rejection; cleared pre-existing dependencies unconditionally on `QueryDatabase::execute` entry.
- **Formatter & Grammar (`izel_fmt`, `tree-sitter-izel`)**: Preserved spaces after generic close (`>` / `>>`) before `Self`, `self`, `&`, and `*`, and added recursive `deref_lhs` support for nested pointer dereference assignments (`**p = 1`).
- **Bootstrap, Installers, CI & Docs**: Validated explicit `IZEL_CC` in `self_host_bootstrap.sh --dry-run` with a POSIX `pwd -P` canonicalization fallback; staged `izelc`/`izel` binaries as `.new` before atomic swap with rollback in `install.sh` and `install.ps1`; anchored `release.yml` `verify-version` doc regexes; aligned `docs/ci_workflow_notes.md` and `tools/grammar/tree-sitter-izel/README.md` with actual CI behavior.

## [0.71.0] - 2026-12-25

### Fixed
- **Lexer (`izel_lexer`)**: Recognized `br"..."` and `br#"..."#` raw byte strings inside `{...}` interpolated-string expressions.
- **Name Resolution & Type Checker (`izel_resolve`, `izel_typeck`)**: Cached loaded module scopes by canonical `PathBuf` instead of raw relative name to eliminate cross-directory collisions; qualified drawn `overload_env` entries, cleared leaked unqualified `overload_env`/`effect_boundaries` when restoring shadowed caller functions, and replaced `.expect("collected forge scheme")` with safe `if let Some`.
- **Optimizer & Codegen (`izel_opt`, `izel_codegen`)**: Checked signedness coherence in `AlgebraicSimplifyPass::matches_dst_width` for non-constant operands; generalized the `bw > 64` signed `Div`/`Rem` `MIN` constant array in `izel_codegen`.
- **Diagnostics (`izel_diagnostics`)**: Added `"unresolved"` to `E0306` field/shape/variant lookup classification, required a word boundary before `"using("` for `E0307`, and converted remaining substring checks (`"expects"`, `"undefined"`, `"unresolved"`, `"escap*"`, `"converge*"`) to word-bounded matching.
- **Standard Library (`std/collections.iz`)**: Added overflow guards in `strmap_new` (`cap > 16777215`) and `strmap_put_grow` (`cap > 33554431 || kcap > 134217727`), and short-circuited existing-key updates before growing.
- **Package Manager & Query Engine (`izel_pm`, `izel_query`)**: Filtered stale queued edges immediately after `queue.pop_front()` in `resolve_dependency_graph`; parsed `{ version = "..." }` inline table dependencies and rejected invalid inline table keys in `manifest.rs`; preserved active ancestor dependencies during type-mismatch eviction in `Database::invalidate_dependents`; rejected duplicate `.meta` keys, control characters in `emit_kind`, and mismatched artifact sizes before `fs::read` in `IncrementalCache::lookup()`.
- **Formatter & Tree-Sitter (`izel_fmt`, `tree-sitter-izel`)**: Handled `TokenKind::Shr` (`>>`) inside `GenericParams`/`GenericArgs` and preserved spacing after closing generic `>` before identifiers/keywords (`impl<T> Foo`); restricted deref assignment targets, disallowed consecutive `::<...>::<...>` turbofish segments, and added `self`/`Self`/`pkg`/`sole` path prefixes in `grammar.js`.
- **Bootstrap, Installers, Release Gate & Docs (`tools/bootstrap`, `install.sh`, `.github/workflows/release.yml`, `docs/`)**: Gated `with_llvm_env.sh` re-exec on `DRY_RUN == false`, guarded empty `CLANG_CANDIDATE`, and used a portable `realpath`/`readlink` resolver in `self_host_bootstrap.sh`; cleaned up `std.new` if `install -m 755` fails in `install.sh`; verified `packages[""].version` in `package-lock.json` plus `CHANGELOG.md`, `README.md`, `docs/SPEC_CONFORMANCE_MATRIX.md`, and `docs/book/00-intro.md` in `release.yml`; updated `ROADMAP_TO_V1.md`, `docs/ci_workflow_notes.md`, `README.md`, and `SECURITY.md`.

## [0.70.0] - 2026-12-25

### Fixed
- **Codegen (`izel_codegen`)**: Fixed `i128` signed `Div`/`Rem` overflow guard to compute exact `i128::MIN` via arbitrary-precision constants instead of `1u64 << 63` (`+2^63`).
- **Optimizer (`izel_opt`)**: Routed all remaining 7 `u128` SCCP sites (`wrap_lattice_for_local`, `Rem`, `BitAnd`, `BitOr`, `BitXor`, `Shl`, `Shr`) through `wrap_const`; added integer range checks to `AlgebraicSimplifyPass::matches_dst_width`.
- **Diagnostics (`izel_diagnostics`)**: Fixed `E0302` (`"not found"`) masking `E0306` on field/shape/variant lookup errors; treated `_` as a word character in `has_word` to prevent `snake_case` false positives; converted remaining substring classifiers to whole-word matching.
- **Type Checker (`izel_typeck`)**: Snapshotted `env`, `overload_env`, and `effect_boundaries` per-module in `Item::Draw` so overloaded `forge` items are not clobbered, and restored overloads/boundaries independently of `prev_env`.
- **Name Resolution (`izel_resolve`)**: Drained `pending_modules` before returning on non-module final `draw` segments, and cached loaded modules in `root_scope`.
- **Query Engine & Cache (`izel_query`)**: Recorded parent dependencies after pre-compute type-mismatch eviction so active parent dependencies are not clobbered, incremented `stats.invalidations`, validated `emit_kind` in `store()` and prior to artifact reads in `lookup()`, and checked `symlink_metadata` + key validity in `entry_count()`.
- **Package Manager (`izel_pm`)**: Filtered stale queued edges from superseded package versions, preserved multiple constraints per `(origin, package)` pair, and required `Path::is_dir()` for local git URLs.
- **Formatter & Tree-Sitter (`izel_fmt`, `tree-sitter-izel`)**: Scoped generic angle spacing suppression to direct `GenericParams`/`GenericArgs` delimiters only (preserving spacing for nested comparisons); added turbofish `::<...>`, deref assignment (`*p = ...`), and index/paren callees to `grammar.js`.
- **Bootstrap & Installers (`tools/bootstrap`, `install.sh`, `install.ps1`)**: Replaced raw CR/LF bytes in `normalize_ws()` with escaped `\r\n`, asserted exact sieve output in `stage1-smoke.log`, aligned `stage3_suite.sh` normalization, and staged `std.new` with failure cleanup before overwriting binaries.
- **Release Gate & Docs (`.github/workflows/release.yml`, `docs/ROADMAP_TO_V1.md`)**: Updated stale `ROADMAP_TO_V1.md` header, expanded `release.yml` `verify-version` to cover remaining docs and tooling manifests, and anchored installer version regexes.

## [0.69.0] - 2026-12-25

### Fixed
- **Type System, Resolver, Optimizer & Codegen (`izel_typeck`, `izel_resolve`, `izel_opt`, `izel_codegen`)**:
  - Preserved local `env`/overload/`effect_boundaries` coherence in `Item::Draw` (eliminating split-brain signature vs boundary mismatches and replacing unchecked `env[0]` indexing with `env.last()`).
  - Staged intermediate unresolved `draw` segments in `resolve_draw_decl` so failing paths never pollute `current_scope` with phantom empty stub modules.
  - Guarded `SccpPass::wrap_const` against negative `i128` representations for `u128` values exceeding `i128::MAX` (returning `Lattice::Overdefined`).
  - Added LLVM IR `Div`/`Rem` guards for `rhs == 0` and signed `INT_MIN / -1`, and preserved sign-bit fill (`ashr(l, bw - 1)`) on signed `Shr` out-of-range shifts.
- **Query Engine, Package Manager, Diagnostics & Formatter (`izel_query`, `izel_pm`, `izel_diagnostics`, `izel_fmt`)**:
  - Evicted stale `storage`/`revisions` and dependents on type-mismatch recompute misses in `Database::execute`, verified `emit_kind` presence in `IncrementalCache::lookup`, cleaned orphaned `.artifact` files on `.meta` write failure, and counted only paired entries in `entry_count`.
  - Pruned `seen_edges` entries for removed/pruned origins in `resolve_dependency_graph` so re-expansion never drops transitive dependencies.
  - Tightened `aliased`, `weave`, `return`/`returns`, and `duplicate`/`duplicates` to whole-word matching in `infer_error_code`, and prioritized name-resolution (`E0302`) before `immutable`/`effect` buckets.
  - Tracked `GenericParams`/`GenericArgs` nesting in `izel_fmt` so `<` and `>` inside generic parameter/argument lists are not padded with spaces.
- **Grammar, Bootstrap, Installers & Release (`tools/grammar/`, `tools/bootstrap/`, `install.sh`, `install.ps1`, `.github/workflows/release.yml`)**:
  - Added `paren_expr`, `unary_expr`, `field_expr`, `index_expr`, non-identifier `assign_stmt`/`call_expr` targets, and separate `|>`/`??`/`catch` precedence tiers in `tree-sitter-izel/grammar.js`.
  - Replaced fragile `tr | xargs` normalization in `tools/bootstrap/self_host_bootstrap.sh` with `normalize_ws` and added a non-empty stdout check for `stage1-smoke.log`.
  - Made `std/` replacement atomic with rollback in `install.sh` and `install.ps1`.
  - Synced `SECURITY.md`, `tools/grammar/vscode-izel/README.md`, and `tools/playground/package-lock.json` to `0.69.0`, and expanded `.github/workflows/release.yml` `verify-version` to validate download URLs, `SECURITY.md`, `std/http.iz`, `vscode-izel/README.md`, and `package-lock.json`.

## [0.68.0] - 2026-12-24

### Fixed
- **MIR & Optimizer (`izel_mir`, `izel_opt`)**:
  - Guarded `Sroa` copy propagation against `Move(dst)` (preventing use-after-move of `src`), `StorageDead(src)`, and `Terminator::Return(Some(Move(...)))`.
  - Added raw-constant range and operand-width compatibility checks to `SccpPass::eval_unary`, and rejected negative raw constants for `u128` in `SccpPass::const_fits`.
- **Frontend & Type System (`izel_resolve`, `izel_typeck`)**:
  - Prevented `resolve_draw_decl` from merging the parent scope when a module symbol has `module_scope: None` or fabricating empty module stubs when `load_module` returns `None`.
  - Added qualified `ast::Expr::Path` callee lookup in `apply_boundaries_for_callee`, isolated `Item::Draw` effect boundaries under qualified module paths, and prevented ward-local `forge`/`static` schemes from clobbering or leaking into global `env`.
- **Codegen, Query, Diagnostics, PM & Formatter (`izel_codegen`, `izel_query`, `izel_diagnostics`, `izel_pm`, `izel_fmt`)**:
  - Guarded `BinOp::Shl`/`BinOp::Shr` against out-of-range shift amounts before truncation and after extension, eliminating silent wraparound and negative-shift LLVM poison.
  - Cleared `computed_keys` on `Database::invalidate`, `Err`, and panic unwind, and invalidated dependents on cached downcast type mismatch in `Database::execute`.
  - Tightened `arity` and `trait` matching in `infer_error_code` to whole-word boundaries.
  - Deduplicated queued dependency edges in `resolve_dependency_graph` so dense acyclic graphs never trigger false iteration-limit errors.
  - Added spacing for `|`, `*=`, `/=`, and `%=` in `izel_fmt`, and treated prefix `&` like prefix `-`/`*`.
- **Grammar, Bootstrap & Release (`tools/grammar/`, `tools/bootstrap/`, `.github/workflows/release.yml`)**:
  - Synced `tools/grammar/tree-sitter-izel/queries/highlights.scm` (removing deleted `"return"` and adding current keywords/nodes) and split `grammar.js` `binary_expr` into tiered precedence levels, added `*=`/`/=`/`%=` to `assign_stmt`, and disallowed `~ ~` in `let_stmt`.
  - Added exact stdout assertions for all remaining stage-2/stage-3 smoke binaries in `tools/bootstrap/self_host_bootstrap.sh` and moved `release.yml` version verification into a pre-build `verify-version` job checking `Cargo.toml` (`[workspace.package]`) and packaging manifests.

## [0.67.0] - 2026-12-24

### Fixed
- **Typeck (`izel_typeck`)**: Always move ward-scoped `effect_boundaries` to qualified keys and restore any pre-existing top-level `effect_boundaries` entry in `collect_ward_signature`.
- **Borrow Checker (`izel_borrow`)**: Replace the longest-stack heuristic in `compute_definite_init` with an order-independent predecessor common-prefix intersection for `zone_stacks`.
- **Resolver (`izel_resolve`)**: Import only the target leaf symbol on non-module `draw` paths instead of merging the entire parent module into `current_scope`.
- **MIR / Opt (`izel_opt`, `izel_mir`)**: Guard non-comparison SCCP binary ops against out-of-range raw constants (`wrap_int(c, bits, signed) != c`) and exclude moved `src` locals from SROA copy rewriting.
- **Codegen (`izel_codegen`)**: Match shift amount `r` to `l`'s bit width for `BinOp::Shl`/`BinOp::Shr` instead of widening `l` to `r`'s width.
- **Query & Diagnostics (`izel_query`, `izel_diagnostics`)**: Clear recorded dependencies on panic unwind in `Database::execute` and on transitive eviction in `invalidate_dependents`; tighten `E0303` matching to whole-word `arg`/`args`.
- **Package Manager (`izel_pm`)**: Skip stale queued `(origin, dep, req)` entries from pruned origins, add a cycle/iteration bound in `resolve_dependency_graph`, and require an explicit top-level `version` in `Izel.lock`.
- **Doc, Formatter & Grammar (`izel_doc`, `izel_fmt`, `tree-sitter-izel`)**: Split `Equality` (4) vs. `Comparison` (5) precedence in `izel_doc::binary_op_prec`, add `+=`/`-=`/`??` spacing in `izel_fmt`, and sync `tools/grammar/tree-sitter-izel/grammar.js` with compiler syntax.
- **Bootstrap & Release (`self_host_bootstrap.sh`, `release.yml`, docs)**: Assert exact expected stage-2 smoke outputs (`5050 2550`, `832040 21 42`), add a portable `sha256sum`/`shasum -a 256` helper, verify release tag vs. `Cargo.toml` version in `release.yml`, and sync `docs/ci_workflow_notes.md`, `docs/ROADMAP_TO_V1.md`, `SECURITY.md`, and all versioned manifests to `0.67.0`.

## [0.66.0] - 2026-12-24

### Fixed
- **Type Checker (`izel_typeck`)**: Isolate `#[effect_boundary(...)]` registration in `collect_ward_signature` so ward-scoped boundaries do not leak into sibling wards with the same function name.
- **Borrow Checker (`izel_borrow`)**: Join predecessor zone ordinal stacks across CFG merges in `compute_definite_init` instead of picking an arbitrary first predecessor, and skip de-initializing unrelated ordinals on unmatched `ZoneExit`.
- **MIR Optimizer (`izel_opt`, `izel_mir`)**: Guard `SccpPass::eval_binary` against mixed operand/destination `(bits, signed)` mismatches and out-of-range raw constant comparisons; restrict `Sroa` copy propagation to `Operand::Copy`.
- **Codegen (`izel_codegen`)**: Use `lhs_unsigned` for `BinOp::Shr` shift signedness and remove duplicate integer pre-extension in `gen_rvalue`.
- **Diagnostics & Query (`izel_diagnostics`, `izel_query`)**: Roll back recorded dependencies when `Database::execute` returns `Err`, prune empty `dependents` sets, and use whole-word matching for `"immutable"`, `"effect"`/`"effects"`, `"give"`, `"field"`/`"fields"`, `"shape"`, and `"variant"`.
- **Package Manager (`izel_pm`)**: Prune unreachable transitive dependency origins on version switches in `resolve_dependency_graph`, reject unknown keys in git/path inline tables, and reject unsupported `Izel.lock` schema versions.
- **Doc Generator (`izel_doc`)**: Align `Expr::Cast` precedence (`11` vs `Product` `10` and `Unary` `12`) with `izel_parser`.
- **Playground WASM (`tools/playground/wasm`)**: Support `"isize"` in integer/float-to-integer casts.
- **Bootstrap (`tools/bootstrap/self_host_bootstrap.sh`)**: Allow `--dry-run` preview without `clang` installed and canonicalize `CLANG_BIN` before creating the `clang` shim symlink.

## [0.65.0] - 2026-12-24

- **Lexer (`izel_lexer`)**: Dispatched raw strings (`r"..."`, `r#"..."#`) inside `{...}` interpolations in `lex_interpolated_string` while preserving identifier-suffix quotes.
- **Borrow & Type Checkers (`izel_borrow`, `izel_typeck`)**: Replaced `.expect("matching zone ordinal")` with `.unwrap_or(depth)` to prevent panics on asymmetric diamond `ZoneExit`, sorted `compute_zone_enter_ordinals` by block index, and registered qualified `effect_boundaries` (`<prefix>::<name>`) for ward `forge` declarations.
- **Codegen, Diagnostics & Query (`izel_codegen`, `izel_diagnostics`, `izel_query`)**: Passed per-operand `(lhs_unsigned, rhs_unsigned)` signedness into `gen_bin_op_with_sign`, switched `infer_error_code` `"moved"` detection to whole-word matching, and cleared stale dependency edges in `Database::set`.
- **Package Manager (`izel_pm`)**: Rejected empty non-trailing comma segments, conflicting `tag`/`branch`/`rev` selectors, and malformed/combined `path`+`git` inline tables in `manifest.rs`; rejected singular `[package]` headers in `lockfile.rs`; scoped `resolve_dependency_graph` constraints by origin and pruned orphaned transitive packages.
- **Linter, Docgen, WASM Playground, Docs & Bootstrap**: Walked `Expr::Cast` target types in `izel_lint::collect_expr_idents`, formatted `Expr::Cast` in `izel_doc::format_const_expr_prec`, added `"usize"` saturating float-to-int cast in `tools/playground/wasm`, resolved `IZEL_CC` via `command -v` and deferred Stage-1 builds past `DRY_RUN` in `self_host_bootstrap.sh`, and synced `SECURITY.md` (`0.65.x`), `docs/ci_workflow_notes.md`, and `docs/ROADMAP_TO_V1.md`.

## [0.64.0] - 2026-12-23
### Fixed
- **Lexer, HIR, Type Checker & Codegen (`izel_lexer`, `izel_hir`, `izel_typeck`, `izel_codegen`)**: Skipped `//` line comments and `/~ ... ~/` block comments inside `{...}` interpolation expressions in `lex_interpolated_string`; recursively registered nested `<outer>::<inner>::<member>` ward paths and qualified `overload_env` entries for ward `forge` overloads in `izel_typeck`; preserved declared function effects in `HirLowerer::lower_ast_type` via shared `Effect::from_name`; promoted `bool` (`i1`) operands in mixed float binary ops via `uitofp` instead of `sitofp` in `izel_codegen`.
- **Borrow Checker (`izel_borrow`)**: Widened `may_hold_ref` to include `Type::Function`, `Type::Param`, `Type::Var`, and `Type::Error`; tracked per-entry zone ordinals and propagated active zone stacks across CFG blocks in `compute_initialized_sets` so cross-block nested zones and sibling shadowed zones resolve distinct `ZoneAllocator` locals.
- **PM, WASM Playground, Bootstrap & Docs (`izel_pm`, `tools/playground/wasm`, `tools/bootstrap`, `docs`)**: Rejected `[section]`/`[[section]]` table-array collisions, embedded `[` in section headers, and empty inline-table values in `Izel.toml`; switched WASM playground float-to-int casts to direct saturating casts per target integer width; rejected unknown CLI flags in `self_host_bootstrap.sh`, added a temporary `clang -> ${CLANG_BIN}` PATH shim for `IZEL_CC`/`clang-17`-only hosts, and synced Stage-5 dry-run/progress messaging; aligned `docs/ci_workflow_notes.md` and `docs/ROADMAP_TO_V1.md` with `v0.64.0` and live `ci.yml` job names.

## [0.63.0] - 2026-12-23
### Fixed
- **Lexer, HIR, Type Checker & Codegen (`izel_lexer`, `izel_hir`, `izel_typeck`, `izel_codegen`)**: Registered qualified `<ward>::<member>` schemes for `forge` and `static` items inside `ward` declarations in `izel_typeck`; Skipped quoted string (`"..."`) and char (`'...'`) literals inside `{...}` interpolation expressions in `lex_interpolated_string`; lowered `ast::Type::Function` to `Type::Function` in `HirLowerer::lower_ast_type`; emitted `fcmp one` (`FloatPredicate::ONE`) instead of `fptoui` when converting `FloatValue` to `i1` (`bool`) in `Instruction::Assign`.
- **Borrow Checker (`izel_borrow`)**: Widened `may_hold_ref` to include `Type::Witness`, `Type::BuiltinWitness`, and `Type::Assoc`; indexed `find_zone_allocator_local` by zone nesting depth so shadowed `ZoneAllocator` locals are initialized and de-initialized independently without conflation.
- **PM, WASM Playground, Bootstrap & CI (`izel_pm`, `tools/playground/wasm`, `tools/bootstrap`, `.github/workflows/ci.yml`, `docs`)**: Rejected empty `[   ]` single-bracket headers and singleton table names (`package`, `dependencies`, `dev-dependencies`, `registry`, `workspace`) in `[[...]]` array headers; aligned WASM playground `int as f32` rounding, rejected `bool as float` and unsupported non-primitive cast targets, and upgraded CI to `cargo test --manifest-path tools/playground/wasm/Cargo.toml`; upgraded `self_host_bootstrap.sh` to `--release` Stage-1 builds, `CLANG_BIN` discovery, fixed `tr '\n' ' '` quoting, and Stage-5 fixed-point verification; updated `docs/ci_workflow_notes.md`, `SECURITY.md`, and `docs/ROADMAP_TO_V1.md`.

## [0.62.0] - 2026-12-23
### Fixed
- **Codegen & HIR (`izel_codegen`, `izel_hir`)**: Emitted LLVM `sitofp`/`uitofp`/`fptosi`/`fptoui`/`ptrtoint`/`inttoptr` conversions in `Instruction::Assign`, guarded mixed float/pointer operands in `gen_binary`, and preserved `Pointer`/`Optional`/`Cascade`/`Slice` target types in `HirLowerer::lower_ast_type`.
- **Borrow Checker (`izel_borrow`)**: Broadened call `ref_sources` propagation and zone allocation tracking via `may_hold_ref` (`Pointer`/`Adt`/`Slice`/`Optional`/`Cascade`/`Static`), checked `zone_allocations` on `Terminator::Return`, and scoped `ZoneEnter`/`ZoneExit` initialization/de-initialization to the innermost matching `ZoneAllocator` local.
- **Frontend & Diagnostics (`izel_diagnostics`, `izel_lexer`, `izel_resolve`, `izel_typeck`)**: Classified `"return reference to local"` as `E0402`, tracked `{}` nesting in `lex_interpolated_string`, tracked generic/tuple delimiter depth in `resolve_bind_expr`, and tagged invalid cast diagnostics with `E0301`.
- **MIR Opt, PM, Playground, CI & Docs**: Switched `Tco::run_for_name` writebacks to `Operand::Move`, allowed trailing `#` comments on quoted `Izel.lock` values, trimmed/validated `[[section]]` headers in `Izel.toml`, added integer-width coercion and invalid-cast errors in `tools/playground/wasm`, kept `IZEL_MIN_COVERAGE=99.9` for stable LCOV alongside literal 100.00% nightly F/B/L/R with a WASM `cargo check` in CI, and synced `SECURITY.md` and `docs/ROADMAP_TO_V1.md`.

## [0.61.0] - 2026-12-23
### Fixed
- **Type Checker & HIR (`izel_typeck`, `izel_hir`, `izel_mir`)**: Added cast-legality validation on `Expr::Cast` (rejecting invalid casts such as `str as i64` and `Adt as bool`), preserved cast target types via `HirExpr::Cast(Box<HirExpr>, Type)`, and lowered `HirExpr::Cast` into typed MIR temporaries.
- **Resolver & Lint (`izel_resolve`, `izel_lint`)**: Fixed `resolve_bind_expr` to resolve type annotations after `:` in `|x: MyType|` instead of defining them as local variables; walked `arm.guard` expressions in `walk_expr_children`.
- **Optimizer, PM & Tooling (`izel_mir`, `izel_opt`, `izel_pm`, `flake.nix`, `tools/playground`, `SECURITY.md`)**: Skipped inserting non-copyable entries into MIR GVN; enforced `matches_dst_width` on algebraic self-cancel and annihilator arms; stripped inline `#` comments on `Izel.lock` `version` and trimmed `Izel.toml` section headers before duplicate checks; added `clang`/`lld` to `flake.nix` devShell, added cast coercion in the WASM playground evaluator, and updated `SECURITY.md` to `< 0.61.0`.

## [0.60.0] - 2026-12-23

- **Frontend & Resolution (T1–T2)**: Lowered `as` casts to `ast::Expr::Cast` across `izel_parser`, `izel_ast_lower`, `izel_hir`, `izel_typeck`, `izel_lint`, and `tools/playground/wasm`; extended `is_naming_ident` to use-sites and `impl`/`zone`/`bind` scopes, latched `resolve_named_decl`, and gated `resolve_draw_decl` on `saw_draw`.
- **MIR, Optimizer & Runtime (T3–T4)**: Excluded `PrimType::Str` from GVN `is_copy_type`, skipped untyped `dst_ty == None` GVN entries, restricted `AlgebraicSimplifyPass::matches_dst_width` to `Constant::Int`; added handle-overflow checks to `izel_rt_vec_new`, `izel_rt_shape_alloc`, and `izel_rt_tide_spawn` plus saturating `i32::try_from` in `izel_rt_zone_depth`.
- **Stdlib & Package Manager (T5–T6)**: Removed dead `http_hex_val`, stripped IPv6 brackets via `http_connect_host`, and bumped `izel-http/0.60.0` in `std/http.iz`; unified inline-table parsing and rejected bare/duplicate keys & duplicate `[section]` headers in `Izel.toml`, isolated TOML vs `|` advisory parsing & deduplicated findings, and supported `#` header comments plus duplicate `[[package]]` rejection in `Izel.lock`.
- **Tooling, CI & Docs (T7–T10)**: Completed `walk_expr_children` AST coverage in `izel_lint`, fixed `!-x` spacing in `izel_fmt`, registered `E-REQ-0` and whole-word `zone` matching in `izel_diagnostics`, added `llvm-config-17` PATH fallback in `check_system_deps.sh`, added `clang`/`lld` to `flake.nix`, fixed `ROADMAP_TO_V1.md` ordering, and bumped all manifests to `0.60.0`.

## [0.59.0] - 2026-12-23

### Fixed
- **Frontend (`izel_parser`, `izel_ast_lower`, `izel_lexer`)**: Parse `as` cast RHS via `parse_type()` so compound types (`?T`, `*T`, `[T]`) parse cleanly; require `args.len() == 1 && trailing_args.len() == 1` before lowering `std::Witness`/`Witness`; peek `#*"` before entering `lex_raw_string` so `r#foo` does not swallow `#` into `TokenKind::Unknown`.
- **Resolver (`izel_resolve`)**: Guard `TokenKind::Tilde` with `!found_binding` in `resolve_let_stmt` so `let x = ~y` creates a new shadowed binding rather than reusing outer `x`; use `is_naming_ident` uniformly across `let`, named decls, params, `ward`, and `draw`.
- **MIR & Optimizer (`izel_mir`, `izel_opt`)**: Replace `Gvn`'s `Type::Adt`-only check and `format!("{:?}")` string key with a recursive `is_copy_type` allowlist (defaulting to `false`) and direct `Option<Type>` key; verify operand integer width in `algebraic` `same_local` and identity folds.
- **Runtime & HTTP (`izel_codegen`, `std/http.iz`)**: Return `-1` on `izel_rt_map_new` handle overflow via `next_rt_handle`; reject bare CR/LF inside HTTP headers before `hdr_end` and reject `%` in `Host` headers (RFC 9110 §7.2 / RFC 9112 §2.2).
- **Package Manager (`izel_pm`)**: Route inline-table and path values through `unquote_manifest_value`, enforce EOL/comment on section headers and reject duplicate keys in `Izel.toml`, deduplicate malformed advisory field findings across dependencies, and reject empty `name`/`version`, unknown sections, and unknown keys in `Izel.lock`.
- **Diagnostics, Formatter, Linter & CI (`izel_diagnostics`, `izel_fmt`, `izel_lint`, `check_system_deps.sh`)**: Prioritize `zone` + `escape`/`converge` -> `E0404` ahead of generic move/borrow/immutable checks; fix prefix unary `-`/`*` spacing, missing binary operator spacing, and block-item newlines in `izel_fmt`; recurse into nested blocks/control flow in `EmptyZoneLint` and `SelfAssignLint`; track `found_lld17`/`found_clang17` booleans in `tools/ci/check_system_deps.sh`.
- **Docs & Release Hygiene**: Sync `E0301` in `docs/SPEC_CONFORMANCE_MATRIX.md`, align Stage-3 control-flow keyword wording in `README.md`, and bump all 20 versioned files to `0.59.0` (`SECURITY.md` `0.59.x`).

## [0.58.0] - 2026-12-23

### Fixed
- **T1 (`izel_ast_lower`, `izel_parser`, `izel_lexer`)**: Required `trailing_args.len() == 1` before lowering `Witness`/`std::Witness` so extra generic arguments are not silently truncated; ordered `Precedence::Cast` below `Precedence::Unary` so `-x as i64` parses as `(-x) as i64`; handled empty `()` without emitting an `Error` CST node; added uppercase radix prefixes (`0X`/`0B`/`0O`) and scientific-notation float literals (`[eE][+-]?[0-9_]+`).
- **T2 (`izel_resolve`)**: Replaced the node-wide `has_struct_or_variant` depth-0 skip in `define_pattern_bindings` with uniform neighbor-token checks so flattened tuple/mixed patterns bind their variables and `local_saw_tilde` resets on `:`/`::` and skipped idents.
- **T3 (`izel_mir`, `izel_opt`)**: Replaced unrestricted string concatenation in `PipelineFusion` with an explicit whitelist of supported fused callees; invalidated `Operand::Move` locals and checked copyability before `Gvn` CSE copy rewrites; guarded `AlgebraicSimplifyPass` annihilators and self-sub/xor against dropping `Operand::Move` operands.
- **T4 (`izel_codegen/src/sys_runtime.rs`)**: Reset `set_io_last_status(0)` on successful `izel_net_tcp_accept`; propagated `set_read_timeout` errors from `DeadlineRead::set_read_deadline_timeout` and inside the `izel_net_udp_recv` `EINTR` retry loop.
- **T5 (`std/http.iz`)**: Removed redundant `http_has_crlf(status_line)` in `http_send_response` (and aligned `>= 127` checks) so HTAB in HTTP reason-phrases is reachable; rejected colon-less header lines in `http_has_invalid_header_name_ws`.
- **T6 (`izel_pm`)**: Rejected unescaped interior quotes in `manifest::unquote_manifest_value`; returned `Result<String, String>` from `parse_toml_string_value` and surfaced malformed advisory fields as findings in `izel audit`; rejected duplicate keys inside `[[package]]` sections of `Izel.lock`.
- **T7 (`izel_diagnostics`, `izel_doc`)**: Mapped non-convergent zone/reference flow errors to `E0404` in `infer_error_code`; parenthesized nested same-kind unary expressions (`-(-x)`, `!(!x)`, `~(~x)`) in `izel_doc`.
- **T8 (`tools/ci/check_system_deps.sh`)**: Probed `17.*` when selecting between unversioned and `-17` `llvm-config`, `ld.lld`, and `clang` under `${llvm_prefix}/bin`.
- **T9–T10 (Docs & Release Sync)**: Updated stale `docs/ROADMAP_TO_V1.md` header metadata and added the `v0.58.0` milestone row; synced `SECURITY.md`, `CHANGELOG.md`, `Izel.toml`, lockfiles, and all versioned manifests to `0.58.0`.

## [0.57.0] - 2026-12-22

### Fixed
- **AST Lowering & Lexer (T1)**: Track trailing-segment generic args so `Outer<T>::Witness` is not mislowered as `ast::Type::Witness(T)`, extend (instead of overwrite) `args` in `lower_type`, and prevent empty char/byte literals (`''`, `b''`) from consuming the following token.
- **Name Resolution (T2)**: Guard `DoubleColon`-preceded identifiers at `brace_depth > 0` in `define_pattern_bindings` so inline `Mod::Val` paths are not bound as locals.
- **Sys Runtime (T4)**: Propagate `stream.set_nonblocking(false)`, `stream.set_write_timeout`, and `sock.set_read_timeout` errors via `izel_io_last_status` instead of discarding them.
- **Standard Library HTTP (T5)**: Allow HTAB in `http_has_valid_status_line`, tighten header-name validation to RFC 9110 §5.6.2 `tchar`, reject empty `content_type`, and reject non-ASCII bytes (`>= 127`) in `http_has_crlf`.
- **Package Manager (T6)**: Reject malformed lockfile lines without `=`, duplicate top-level `version`, unknown escapes, and trailing backslashes across `lockfile.rs` and `manifest.rs`; deduplicate `parse_toml_string_value` via `manifest::unquote_manifest_value`; reject git dependencies specifying both `tag` and `branch`.
- **Driver & Docgen (T7)**: Emit registered `E0401`–`E0404` diagnostic codes on JSON borrow errors via `izel_diagnostics::infer_error_code` and parenthesize nested `Expr::Binary` const generics by precedence in `izel_doc`.
- **CI Scripts (T8)**: Check both `llvm-config` and `llvm-config-17` for `17.*` in `with_llvm_env.sh` and `check_system_deps.sh` so a co-located non-17 `llvm-config` never shadows `llvm-config-17`.
- **Docs & Release Hygiene (T9–T10)**: Restore `v0.55.0` row and add `v0.56.0`/`v0.57.0` rows in `docs/ROADMAP_TO_V1.md`, fix `SECURITY.md` (`0.57.x`), and sync `Izel.toml` and `tools/playground/package-lock.json` to `0.57.0`.

## [0.56.0] - 2026-12-22

### Fixed
- **AST Lowering (`izel_ast_lower`)**: Recognize qualified `Witness<P>` paths (e.g., `std::Witness<T>`) in `lower_type_path` and accumulate multi-segment generic arguments via `extend` instead of overwriting earlier segments.
- **Name Resolution (`izel_resolve`)**: Skip inline struct, tuple, and qualified path constructors (`{`, `(`, `::`) inside struct patterns so nested constructor identifiers are not misbound as local variables.
- **Borrow Checker & Optimizer (`izel_borrow`, `izel_opt`)**: Stop propagating alias/reference taint across value-producing unary operations (`UnOp::Not`, `UnOp::Neg`), and align `DsePass` doc comments with all trapping rvalues (`UnOp::Neg`, `BinOp::Div`, `BinOp::Rem`, `BinOp::Shl`, `BinOp::Shr`).
- **Native Runtime (`izel_codegen`)**: Canonicalize `temp_dir` and `cwd` once in `is_safe_remove_dir_target`, avoid holding `listener_arc` across blocking Windows `accept()` calls so `izel_net_tcp_local_port` is never starved, and propagate `set_nonblocking(false)` restoration errors on Windows timed accepts.
- **HTTP Stdlib (`std/http.iz`)**: Allow `HTAB` in HTTP/1.x status reason phrases per RFC 9112 §4 and reject header field-names containing whitespace before `:` per RFC 9112 §5.1 in `http_content_length`.
- **Package Manager (`izel_pm`)**: Decode `\uXXXX` escapes in `Izel.lock` quoted values, scope top-level `version` parsing to before any section header, enforce symlink checks on `cache_dir/git` before the cache-hit fast path, and reject unclosed quotes while decoding `\n`/`\r`/`\t` in `Izel.toml` values.
- **Driver Diagnostics & Docs (`izel_driver`, `izel_doc`)**: Emit non-null function `name_span` locations in `E0300` JSON borrow diagnostics and format `ast::Expr::Binary` expressions inside const-generic doc signatures.
- **CI & Tooling**: Support `llvm-config-17` fallback in `tools/ci/with_llvm_env.sh` and sync `tools/playground/wasm/Cargo.lock` workspace crate versions to `0.56.0`.

## [0.55.0] - 2026-12-22

### Fixed & Hardened
- **Frontend (`izel_ast_lower`, `izel_parser`, `izel_resolve`)**: Route direct `NodeKind::PathExpr` nodes to `lower_type_path` before partial segment collection so 3+-segment paths never drop their final segment; restrict postfix `{` struct-literal parsing to `Ident` and `PathExpr` LHS nodes; strengthen `izel_resolve` paren-tilde pattern test to assert distinct outer/inner `DefId`s.
- **Middle-end (`izel_opt`, `izel_borrow`)**: Exclude potentially trapping `UnOp::Neg`, `BinOp::Shl`, and `BinOp::Shr` from pure dead-store elimination in `DsePass`; clear comparison `BinOp` (`Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge`) entries in `BorrowChecker::update_ref_sources` and assert clean borrow-check result in regression tests.
- **Runtime (`izel_codegen/src/sys_runtime.rs`)**: Canonicalize `cwd` in `is_safe_remove_dir_target`, propagate `io_status_from_error(&err)` on Unix `set_nonblocking` failure in `izel_net_tcp_listen`, and lock `listener_arc` / propagate `set_nonblocking(true)?` in non-Unix TCP accept paths.
- **Standard Library (`std/http.iz`, `std/url.iz`)**: Reject control bytes (`< 32` or `127`) in `http_status_code` reason phrases, require strict `\r\n` header delimiters in `http_has_transfer_encoding` and `http_content_length`, reject control/space/non-ASCII bytes in `url_host_offset`, and bump `User-Agent` to `izel-http/0.55.0`.
- **Package Manager (`izel_pm`)**: Expand `is_bad_pkg_segment` to reject `#`, `%`, `&`, and `:`; reject symlinked `cache_dir/git` directories before `create_dir_all`; properly unquote single-quoted literals and unescape `\"`/`\\` in double-quoted manifest values; reject stray non-`version` keys outside `[[package]]` in `parse_lockfile` and escape remaining control characters as `\uXXXX` in `render_lockfile`.
- **Driver, Docs, CI & Tooling (`izel_driver`, `izel_doc`, `.github/workflows/ci.yml`, `tools/`)**: Route typeck JSON diagnostics through `format_lint_diagnostic` (preserving severity and `span`), include `"span":null` on borrow JSON errors, eliminate `.unwrap()` in default executable link path, format `UnaryOp::BitNot` as `~` in `izel_doc`, add `trap` cleanup to `self-host-stage3`, support `llvm-config-17`/`ld.lld-17` in `check_system_deps.sh`, use `exec with_llvm_env.sh` in `self_host_bootstrap.sh`, and sync playground and tree-sitter versions to `0.55.0`.

## [0.54.0] - 2026-12-22

### Fixed
- **AST Lowering & Parser (`izel_ast_lower`, `izel_parser`)**: Recursively collect all segments of nested `PathExpr` type paths (`a::b::c`), preserve qualified `Type::Path` generic arguments in `lower_type`, allow contextual naming keywords after `::` in `parse_path_or_turbofish`, and add `ensure_progress` guard to `parse_struct_literal_expr`.
- **Name Resolution (`izel_resolve`)**: Reset `local_saw_tilde` on `(` / `)` boundaries in `define_pattern_bindings` so `~Some(x)` creates a fresh binding for `x`.
- **Borrow Checker & MIR Optimizer (`izel_borrow`, `izel_mir`)**: Propagate borrow origin aliases through `Instruction::Call` arguments while excluding boolean comparison `BinOp`s from spurious alias propagation; conservatively mark negative-constant `/ -1` and `% -1` as trapping in `rvalue_may_trap`.
- **Runtime (`izel_codegen`)**: Handle `set_nonblocking(true)` errors in `izel_net_tcp_listen`, guard non-Unix timed accepts with the listener mutex, and block `std::env::temp_dir()` itself in `is_safe_remove_dir_target`.
- **Standard Library (`std/http.iz`)**: Reject `%3a`/`%5b`/`%5d` in decoded host validation, require a `\r\n` terminator for `SP`-separated status lines in `http_status_code`, reject non-ASCII (`>= 127`) and `#` in `http_has_invalid_path`, and bump `User-Agent` to `izel-http/0.54.0`.
- **Package Manager (`izel_pm`)**: Escape special characters in `render_lockfile`, reject trailing garbage in `parse_quoted` and malformed quoted values in `parse_lockfile`, reject symlinked `cache_dir` roots in archive/cache/git-fetch paths, validate `fetch_package` with `is_bad_pkg_segment`, and handle `\"` escapes and single-quoted strings in manifest comment stripping.
- **Driver, Docgen, CI & Docs**: Emit `"span"` in lint JSON and suppress blank lines / stdout status messages in raw/JSON `emit_output`, render `Float`/`Nil`/unary const-generic args in `izel_doc`, add `trap` temp cleanup in CI/release scripts plus `llvm-config-17`/`ld.lld-17` fallbacks in `check_system_deps.sh`, and sync `SECURITY.md` to `0.54.x`.

## [0.53.0] - 2026-12-22

### Fixed
- **Frontend & Name Resolution (`izel_lexer`, `izel_parser`, `izel_ast_lower`, `izel_resolve`)**: Removed `TokenKind::SelfKw` from `TokenKind::is_naming_ident` (preserving `self` only in `parse_param`), flushed trailing struct-pattern fields at EOF, aligned `lower_type_path` with `is_naming_ident`, and reset `local_saw_tilde` on `{` / `}` in `izel_resolve`.
- **Borrow Checker & MIR (`izel_borrow`, `izel_mir`)**: Added `Instruction::Phi` propagation to `update_origin_aliases`, clamped origin-only borrows to end at the origin instruction when unused, and checked RHS local types in `rvalue_may_trap` when LHS is constant.
- **Runtime & Standard Library (`izel_codegen`, `std/http.iz`)**: Set Unix `TcpListener` nonblocking once in `izel_net_tcp_listen` and unified timed/blocking Unix accepts over `poll_fd_ready` with `Option<libc::c_int>` timeouts (eliminating per-call `set_nonblocking` races); rejected non-ASCII bytes, decoded forbidden `%`-escapes, bare CR/LF status terminators, and invalid ports/timeouts in `std/http.iz`, and bumped `User-Agent` to `izel-http/0.53.0`.
- **Package Manager, CLI & Doc Gen (`izel_pm`, `izel_driver`, `izel_doc`)**: Rejected symlinked cache roots in `resolve_cached_git_dir`, supported backslash escapes in `parse_quoted`, rejected whitespace and glob metacharacters (`*`, `?`, `[`, `]`) in `is_bad_pkg_segment`, reported invalid inline-table and missing path dependencies in `audit_deps_recursive`, silenced stdout logs/banners on `--emit lint --error-format json`, serialized actual diagnostic severities in `format_lint_diagnostic`, and formatted literal/identifier const-generic arguments in `izel_doc`.
- **CI, Packaging & Documentation (`tools/ci/check_system_deps.sh`, `.github/workflows/release.yml`, `README.md`, `CHANGELOG.md`, `docs/ROADMAP_TO_V1.md`)**: Resolved `${llvm_prefix}/bin/clang` and `clang-17` in `check_system_deps.sh`, wrapped Windows release smoke cleanup in `try { ... } finally { ... }`, clarified the `v0.29.0` benchmark baseline heading in `README.md`, added the missing `### Fixed` heading to `0.52.0` in `CHANGELOG.md`, and synced workspace manifests and docs to `0.53.0`.

## [0.52.0] - 2026-12-22

### Fixed
- **Frontend & Name Resolution (`izel_lexer`, `izel_parser`, `izel_ast_lower`, `izel_resolve`)**: Consolidated `is_naming_ident` into `TokenKind::is_naming_ident` (resolving the `SelfKw` divergence), added `TokenKind::Comma` field-flushing in `Lowerer::lower_pattern` so `Point { x, ~y }` preserves `x`, and reset `local_saw_tilde` on `TokenKind::Comma` in `Resolver::define_pattern_bindings`.
- **Borrow Checker & MIR (`izel_borrow`, `izel_mir`)**: Restored `aliases.insert(nxt)` cycle guard to prevent infinite loops on `Phi` cycles, removed the `def_counts <= 1` edge-dropping soundness hole in favor of flow-sensitive origin-block must-kill alias tracking, and updated `rvalue_may_trap` to inspect operand local types and allow unsigned `Div`/`Rem` by `-1`.
- **Runtime & Standard Library (`izel_codegen`, `std/http.iz`)**: Restored nonblocking `accept()` around the Unix `poll(2)` timed-accept path, rounded sub-millisecond poll timeouts up to `1` ms, rejected `POLLERR`/`POLLHUP`/`POLLNVAL` revents without `POLLIN`, aligned `http_has_invalid_host` with RFC 3986 host/% validation, rejected unterminated `"HTTP/1.1 200"` in `http_status_code`, and bumped `User-Agent` to `izel-http/0.52.0`.
- **Package Manager, CLI & Doc Gen (`izel_pm`, `izel_driver`, `izel_doc`)**: Rejected symlinked `<cache_dir>/git` directories in `resolve_cached_git_dir`, recorded explicit audit findings for symlinked path dependencies in `audit_deps_recursive`, honored `--error-format json` in `--emit lint`, and preserved generic arguments and `Witness` inner types in `izel_doc::format_type`.
- **CI, Packaging & Documentation (`.github/workflows/release.yml`, `tools/ci/check_system_deps.sh`, `docs/ROADMAP_TO_V1.md`)**: Enforced native command exit codes (`$PSNativeCommandUseErrorActionPreference = $true` + `$LASTEXITCODE`) in the Windows release archive smoke test, pinned `lld` and `clang` major version to `17` in `check_system_deps.sh`, and synced `docs/ROADMAP_TO_V1.md` and workspace versions to `0.52.0`.

## [0.51.0] - 2026-12-22

### Fixed
- **Parser, AST Lowering & Resolver (`izel_parser`, `izel_ast_lower`, `izel_resolve`)**: Stopped treating pipeline `|>` (`TokenKind::Pipe`) as an Or-pattern separator, preserved mutable shorthand bindings (`Point { ~x }`) during struct-pattern lowering, aligned `izel_resolve` pattern binding recognition with `is_naming_ident`, and reset `local_saw_tilde` after skipping `field:` labels.
- **MIR Optimizer & Borrow Checker (`izel_mir`, `izel_borrow`)**: Made `rvalue_may_trap` respect the exact integer bit width and signedness of `dest` across `I8`–`I128`/`U8`–`U128`, and restricted `copy_edges` in `infer_borrow_regions` to single-definition (SSA) locals so reassigned locals do not permanently over-extend borrows.
- **Runtime & Standard Library (`izel_codegen`, `std/url.iz`, `std/http.iz`)**: Replaced `O_NONBLOCK` toggling in timed Unix `izel_net_tcp_accept` with `libc::poll(2)`, retried `EINTR` in blocking `izel_net_tcp_accept`, preserved monotonic deadlines across `EINTR` retries in `izel_net_udp_recv`, rejected forbidden RFC 3986 host characters and malformed `%` escapes in `url_host_len`, restricted `http_status_code` to HTTP/1.0–1.1, and bumped `User-Agent` to `izel-http/0.51.0`.
- **Package Manager, Driver, CI, Installers & Docs (`izel_pm`, `izel_driver`, `with_llvm_env.sh`, `release.yml`, `install.sh`, `install.ps1`, `SECURITY.md`, `ROADMAP_TO_V1.md`)**: Shared `is_bad_pkg_segment` and `symlink_metadata` checks across `izel_pm` cache and recursive audit paths (including intermediate path components), kept `--error-format json` stderr pure JSON on borrow errors, enforced LLVM `17.*` even when `LLVM_SYS_170_PREFIX` is pre-set, pinned Windows LLVM 17.0.6 archive SHA-256 in `release.yml`, rejected `.`/`..` `IZEL_REPO` segments in both installers, and updated `SECURITY.md` and `docs/ROADMAP_TO_V1.md`.

## [0.50.0] - 2026-12-22

### Fixed
- **Resolver & AST Lowering (`izel_resolve`, `izel_ast_lower`)**: Reset `local_saw_tilde` after consuming a single pinned ident or sub-pattern so sibling bindings like `(~existing, new_var)` do not inherit pin semantics; use `is_naming_ident` for simple identifier patterns and guard `~` pattern lowering against non-identifiers and compound tails.
- **Borrow Checker & MIR Optimizer (`izel_borrow`, `izel_mir`)**: Propagate `Unary`, `Binary`, and reborrow (`Rvalue::Ref`) alias edges in `infer_borrow_regions`, report non-convergence when `compute_zone_and_ref_flow` hits `max_iters`, and guard `Licm::run_changed` with loop-exit dominance, zone-boundary exclusion, and `Neg`/`Shl`/`Shr` trap checks in `rvalue_may_trap`.
- **Runtime & Standard Library (`izel_codegen`, `std/url.iz`)**: Release the per-listener mutex and avoid `EINTR` busy-spinning in timed `izel_net_tcp_accept`, retry `ErrorKind::Interrupted` in `izel_net_udp_recv`, reject backslashes in unbracketed hostnames in `url_host_len`, and support IPv4-mapped IPv6 literals (`[::ffff:127.0.0.1]`) in `url_is_valid_ipv6_span`.
- **Package Manager, Driver, CI, Installers & Docs (`izel_pm`, `izel_driver`, `with_llvm_env.sh`, `install.sh`, `install.ps1`, `SECURITY.md`, `ROADMAP_TO_V1.md`)**: Share `is_bad_pkg_segment` (including `"."`) across version and Git dependencies, harden `project_cache_dir` and `audit_deps_recursive` with `symlink_metadata` and path-traversal checks, emit JSON lines for borrow-check errors under `--error-format json` while removing duplicate `escape_json_str`, pin LLVM `17.*` in `tools/ci/with_llvm_env.sh`, validate `IZEL_REPO` in both installers, and align `SECURITY.md` and `docs/ROADMAP_TO_V1.md`.

## [0.49.0] - 2026-12-22

### Fixed
- **Resolver & AST Lowering (`izel_resolve`, `izel_ast_lower`)**: Added `TokenKind::DoubleColon` to `has_struct_or_variant` in `define_pattern_bindings` so unit qualified patterns (`Mod::None`) do not bind path segments as locals, propagated `TokenKind::Tilde` inside nested patterns (`Some(~existing)`), and switched struct-pattern lowering to `is_naming_ident` so contextual keywords (`Self`, `type`, `flow`, `zone`) are preserved.
- **Borrow Checker (`izel_borrow`)**: Bounded the `compute_zone_and_ref_flow` fixpoint loop against unbalanced `ZoneEnter` cycles, unified `ref_sources` propagation across `Rvalue::Ref` (transitive), `Rvalue::Unary`, and `Rvalue::Binary` so zone-escape and spawn-escape checks cannot be bypassed, and enforced the live-borrow assignment check on empty `Phi` nodes.
- **Codegen Runtime & Driver (`izel_codegen`, `izel_driver`)**: Released the per-listener mutex before blocking `TcpListener::accept()` in `izel_net_tcp_accept` (preventing deadlock with concurrent `izel_net_tcp_local_port`), retried `ErrorKind::Interrupted` (`EINTR`) in timed TCP accept, skipped OS temp/cwd prefix symlinks in `is_safe_remove_dir_target`, and escaped all ASCII control characters (`< 0x20`) for both `code` and `message` in `--error-format json`.
- **Package Manager (`izel_pm`)**: Eliminated the `Izel.lock` double-read TOCTOU in `audit_izel_project` via `verify_project_lockfile_with_content`, rejected `"."` segments in cache resolution, and validated cached `.izpkg` files and `.git` checkouts with `symlink_metadata`.
- **Stdlib, VS Code, Installers & CI (`std/url.iz`, `vscode-izel`, `install.sh`, `install.ps1`, `check_system_deps.sh`, `SECURITY.md`)**: Rejected whitespace and ASCII control bytes in unbracketed hostnames in `std/url.iz`, fixed `cmd.exe` `shellQuote` backslash doubling before `%`/`!` expansion, pinned LLVM major version `17` and failed on unparseable versions in `check_system_deps.sh`, normalized bare/`V`-prefixed tags in `install.sh` plus API tag validation in `install.sh`/`install.ps1`, and updated `SECURITY.md` to `0.49.x`.

## [0.48.0] - 2026-12-21

### Fixed
- **Borrow Checker (`izel_borrow`)**: Aligned `check_all` with `compute_zone_and_ref_flow` on non-LIFO `ZoneExit`, removed exited zone allocations on `ZoneExit`, cleared `ref_sources` on empty `Phi` nodes, and keyed zone allocations by `(zone_name, stack_depth)` so shadowed same-name zones preserve outer allocations.
- **Parser & AST Lowering (`izel_parser`, `izel_ast_lower`)**: Parsed tuple arguments after `::` chains in `parse_pattern_inner` (`Mod::Some(x)`) and lowered unit qualified paths (`Mod::None`) to `Pattern::Variant` instead of `Pattern::Ident`.
- **Codegen & Runtime (`izel_codegen/src/sys_runtime.rs`)**: Hardened `is_safe_remove_dir_target` to walk all prefix components for symlinked parents and reject ancestors of `current_dir()`, and cloned the UDP socket before calling `local_addr()` in `izel_net_udp_local_port` so `NET_REGISTRY` is never held across the syscall.
- **Type Checker & Resolver (`izel_typeck`, `izel_resolve`)**: Emitted diagnostics on unresolved single-segment `Expr::Path` and invalid `Expr::Cascade` targets, and tracked nested struct pattern braces with `brace_depth: usize`.
- **Package Manager, LSP & Driver (`izel_pm`, `izel_lsp`, `izel_driver`)**: Replaced remaining `Izel.lock` `exists()` TOCTOU checks with direct `read_to_string` + `symlink_metadata` broken-symlink detection, replaced unguarded `&source[lo..hi]` slices in `izel_lsp` with UTF-8/bounds-safe `.get(..)` slicing, and switched `izel_driver` `loaded_csts` reads to poison-safe `PoisonError::into_inner`.
- **Stdlib, Tooling, Installers & Docs (`std/url.iz`, `vscode-izel`, `install.ps1`, `check_system_deps.sh`, `README.md`)**: Validated IPv6 syntax inside `[...]` and rejected port `0`/leading zeros in `std/url.iz`, hardened `cmd.exe` `shellQuote` against `
`/`
` and backslash-quote breakout in `vscode-izel`, normalized bare/uppercase version tags in `install.ps1`, guarded `extract_first_version` against `pipefail` aborts in `check_system_deps.sh`, and synced `README.md` (`99.9% LCOV floor`), `SECURITY.md`, `docs/ROADMAP_TO_V1.md`, and packaging manifests to `v0.48.0`.

## [0.47.0] - 2026-12-21
### Fixed
- **Runtime Networking (`izel_codegen`)**: Eliminated AB-BA lock-order deadlock between `NET_REGISTRY` and per-listener `TcpListener` mutexes in `izel_net_tcp_local_port` and `izel_net_tcp_accept`, and replaced ad-hoc IPv6 host validation in `is_invalid_net_host` with `std::net::Ipv6Addr::parse` plus stray bracket rejection.
- **Borrow Checker (`izel_borrow`)**: Handled `Instruction::Call` zone allocations and ref-source invalidation, `Instruction::StorageDead` ref-source cleanup, and nested `ZoneExit` lookup via `rposition` in `compute_zone_and_ref_flow`.
- **Type Checker, Resolver & AST Lowering (`izel_typeck`, `izel_resolve`, `izel_ast_lower`)**: Registered `Vec::new`, `HashMap::new`, and `BTreeMap::new` with distinct `Type::Adt` types instead of `Type::Error`, removed the unsound leaf-name fallback on unresolved multi-segment `Expr::Path`, skipped struct/variant path names and field labels in `define_pattern_bindings`, preserved module prefixes on qualified struct patterns, and prevented shorthand `_` from binding a field named `"_"`.
- **Standard Library & HTTP (`std/http.iz`, `izel_std`)**: Tightened `http_has_invalid_host` with IPv6 hextet group counting, strict IPv4-tail validation, and `::`/`[::]` support, bumped `User-Agent` to `izel-http/0.47.0`, and registered `http` in `izel_std::STD_MODULES`.
- **Package Manager (`izel_pm`)**: Guarded `is_numeric_ident` against empty strings and eliminated the `advisory_path.exists()` TOCTOU check in favor of direct `fs::read_to_string` plus `symlink_metadata` error inspection.
- **Tooling, Installers, CI & Docs (`vscode-izel`, `izel_lint`, `izel_fmt`, `izel_doc`, `install.sh`, `install.ps1`, `check_system_deps.sh`)**: Fixed `cmd.exe` `%`/`!` escaping in `shellQuote`, guarded source byte slicing in `izel_lint` and `izel_fmt`, attached `@doc` extraction across `Scroll`, `Weave`, `Alias`, `Dual`, and `Ward` in `izel_doc`, rejected unknown flags with exit code 2 in `tools/ci/check_system_deps.sh`, enforced 64-hex SHA-256 format checks in `install.sh`/`install.ps1` plus `Path` deduplication normalization in `install.ps1`, and synced `SECURITY.md`, `docs/ROADMAP_TO_V1.md`, and packaging manifests to `v0.47.0`.

## [0.46.0] - 2026-12-21
### Fixed
- **Borrow Checker (`izel_borrow`)**: Converted per-block zone and reference-source propagation in `check_all` to a fixpoint loop (catching loop-backedge escapes), made `active_zones` merge deterministic across sorted predecessors, switched `Phi` reference-source merges to per-edge `block_ref_sources_out` lookups, and cleared stale `Phi` initialization on partial-uninit edges.
- **Parser & Typechecker (`izel_parser`, `izel_typeck`)**: Added `field: pattern` and shorthand `field` struct pattern parsing in `izel_parser`, and resolved or diagnosed multi-segment `Expr::Path` expressions in `izel_typeck` instead of silently returning `Type::Error`.
- **Runtime & HTTP (`izel_codegen`, `std/http.iz`)**: Synchronized per-listener `TcpListener` access with `Arc<Mutex<TcpListener>>` in `izel_net_tcp_accept`/`izel_net_tcp_local_port` to eliminate concurrent `set_nonblocking` fd-flag races, and tightened `std/http.iz` IPv6 literal validation to reject `:::`, multiple `::`, single leading/trailing `:`, and >4-digit hex groups.
- **Package Manager (`izel_pm`)**: Propagated `izel-advisories.toml` read errors in `izel audit`, replaced `u64` prerelease parsing in `cmp_prerelease` with overflow-free numeric comparison, added whitespace-separated compound SemVer range support, and aligned `resolve.rs` `SemVer::parse` core validation with SemVer 2.0.0.
- **Tooling, Installers & CI**: Fixed interactive `cmd.exe` quoting in `tools/grammar/vscode-izel/extension.js`, mirrored strict prerelease regex and `*` binary-mode checksum matching in `install.ps1`, added CRLF and case-insensitive digest handling in `install.sh` and `tools/ci/check_commit_message.sh`, maintained `IZEL_MIN_COVERAGE=99.9` for stable LCOV alongside literal `100.00%` nightly F/B/L/R in `ci.yml`, and made `tools/ci/check_system_deps.sh` executable.

## [0.45.0] - 2026-12-21

### Fixed
- **Borrow Checker & MIR Optimizer (`izel_borrow`, `izel_mir`)**: Removed unconditional `initialized.insert(*dest)` on `Instruction::Phi` in `BorrowChecker::check_all` so same-block uses enforce `compute_definite_init`'s all-incoming invariant; scoped `active_zones`, `zone_allocations`, and `ref_sources` per CFG block from predecessors instead of leaking across sibling branches; and eliminated `petgraph::Graph::remove_edge` edge-index invalidation during multi-edge rewiring in `izel_mir/src/optim.rs`.
- **Type Checker (`izel_typeck`)**: Replaced remaining `current_effects.pop().unwrap()` and `encode_fn`/`decode_fn` `.expect(...)` calls with safe pattern matching and `unwrap_or(body_effects)`.
- **Runtime Networking & HTTP (`izel_codegen`, `std/http.iz`)**: Added `is_invalid_net_host` to reject pre-ported and unclosed-bracket hosts in `izel_net_tcp_connect_port` and `izel_net_udp_send_to_port`; restricted `http_has_invalid_path` to origin-form (`/`) or `*`; rejected non-hex multi-colon/bracketed hosts in `http_has_invalid_host`; and rejected control/HTAB bytes in `http_has_valid_status_line`.
- **Package Manager (`izel_pm`)**: Enforced strict SemVer character sets for build/prerelease identifiers and rejected leading zeros or `+` signs in core version numbers; propagated `Izel.lock` read/parse errors in `audit_izel_project` instead of swallowing them.
- **VS Code Extension, CI, Installer & Docs**: Added `disposed` guard against post-shutdown LSP restarts and escaped `%`/`!` in `cmd.exe` `shellQuote` in `extension.js`; added `.catch()` failure handling in `extension.test.js`; hardened `tools/ci/check_commit_message.sh` (rejecting whitespace-only descriptions and extra args, executable mode); tightened `install.sh` (`--dir` whitespace, strict prerelease regex, leading `*` stripping in `awk`); and updated `SECURITY.md`, `docs/ROADMAP_TO_V1.md`, and `docs/SPEC_CONFORMANCE_MATRIX.md` to `v0.45.0`.

## [0.44.0] - 2026-12-21

### Fixed
- **Borrow Checker (`izel_borrow`)**: Changed `ref_sources` from `FxHashMap<Local, Local>` to `FxHashMap<Local, FxHashSet<Local>>` to union all incoming `Phi` origins across `zone` exits, background flow spawns (`tide`/`thread_spawn`), and `Return` escapes; checked `active_borrows` on `Phi` destinations; required all incoming `Phi` branches to be definitely initialized; reused `instruction_uses_any` / `terminator_uses_any` in `used_after_exit_in_block`; and checked borrow conflicts per program point using `is_borrow_live_at` to eliminate false positives on sequential non-overlapping mutable borrows in the same basic block.
- **Type Checker & HIR (`izel_typeck`, `izel_hir`)**: Replaced the remaining 3 raw `span_to_def.read().unwrap()` sites in `crates/izel_typeck/src/lib.rs` with `lookup_span_def`, and added poisoned-lock recovery to `HirLowerer::get_def_id`.
- **Networking & HTTP (`izel_codegen`, `std/http.iz`)**: Applied `is_invalid_net_target` to `izel_net_tcp_listen`, `izel_net_udp_bind`, `udp_send_to_str`, and `izel_net_udp_send_to_port`; rejected pre-ported bracketed IPv6 and malformed bracketed hosts in `http_has_invalid_host`; and tightened `http_has_valid_status_line` to reject empty/whitespace-only reason phrases.
- **Package Manager (`izel_pm`)**: Stored `Vec<String>` per package name in `audit_izel_project` and audited all lockfile entries directly so duplicate or unwalked lockfile entries cannot hide vulnerable versions; tightened `parse_semver_version` to reject empty build metadata, empty prerelease identifiers, and leading zeros in numeric prerelease identifiers.
- **VS Code Extension, CI, Installer & Docs**: Serialized LSP `dispose`/`deactivate` on `restartChain`, translated executable paths with `toWslPath()` in `buildTerminalCommand`, tightened `validateRunnableDocument` to reject empty `languageId`, validated `--message` in `tools/ci/check_commit_message.sh`, added version/dir checks and exact `awk` checksum matching in `install.sh`, sorted `SHA256SUMS.txt` deterministically with `LC_ALL=C sort -k2` in `release.yml`, and updated `docs/SPEC_CONFORMANCE_MATRIX.md` to 32 standard library modules.

## [0.43.0] - 2026-12-21

### Fixed
- **Borrow Checker (`izel_borrow`)**: Propagated borrow aliases across `Instruction::Phi` merge nodes in `infer_borrow_regions` so references flowing through CFG joins cannot terminate early.
- **Name Resolution & Type Checker (`izel_resolve`, `izel_typeck`)**: Replaced remaining bare `.read().unwrap()` / `.write().unwrap()` lock sites with poisoned-lock recovery helpers (`lock_read`, `lock_write`, `lookup_span_def`).
- **Package Manager (`izel_pm`)**: Replaced endpoint sampling in advisory matching with true SemVer interval intersection (eliminating range-overlap false negatives and exclusive-bound false positives), preferred locked versions from `Izel.lock` during `izel audit`, and rejected malformed `vv` prefixes / empty prereleases.
- **HTTP & Runtime (`std/http.iz`, `izel_codegen`)**: Bracketed bare IPv6 literals in `Host` headers, rejected backslashes and pre-ported single-colon hosts, validated 3-digit status lines in `http_send_response`, rejected `Transfer-Encoding` + `Content-Length` conflicts and byte-0 `Content-Length` matches, and shared target whitespace/control-char validation across `tcp_connect_str`.
- **VS Code Extension (`tools/grammar/vscode-izel`)**: Serialized `restartLanguageClient` against async overlap, added `languageId`/`isDirty` guards, translated Windows paths for WSL shells, deferred module-load warnings to `activate()`, excluded `test/**` from `.vscodeignore`, and wired extension tests into CI.
- **CI, Dependencies, Installers & Docs**: Upgraded GitHub Actions (`checkout@v7`, `upload-artifact@v7`, `download-artifact@v8`, `codecov-action@v7`) and Cargo dependencies (`inkwell`, `codespan-reporting`, `winnow`, `rustc-hash`, `petgraph`) resolving open Dependabot PRs, wrote LF line endings for Windows `.sha256` files in `release.yml`, guarded `--min-lines` in `tools/ci/check_coverage.sh`, rejected flag-like values in `install.sh` and validated inputs in `install.ps1`, updated `SECURITY.md` tag verification to `v0.43.0`, and aligned `docs/spec/appendix-c-stdlib.md` with the 32 `std/*.iz` modules.

## [0.42.0] - 2026-12-21

### Fixed & Hardened
- **Runtime & Networking (`crates/izel_codegen/src/sys_runtime.rs`)**: Reset `io_last_status` to `0` on `izel_net_tcp_accept` success, rejected whitespace-only and ASCII control/DEL bytes in `izel_net_tcp_connect_port`, and applied a 30-second write timeout on `izel_net_tcp_write`.
- **Standard Library HTTP (`std/http.iz`)**: Added dedicated `http_has_invalid_host` rejecting authority delimiters (`/`, `?`, `#`, `@`), whitespace, and control bytes across `http_raw_request`/`http_get`/`http_get_hex`/`http_post`; appended `:port` to `Host:` headers for non-default ports; enforced strict RFC 9112 `DIGIT "." DIGIT` HTTP version syntax in `http_status_code`; and bumped `User-Agent` to `izel-http/0.42.0`.
- **Package Manager (`crates/izel_pm/src/main.rs`)**: Implemented SemVer 2.0 dot-separated numeric vs. alphanumeric prerelease comparison (`1.0.0-alpha.2 < 1.0.0-alpha.10`), prevented caret/tilde upper bounds from leaking prereleases of the next bumped version, evaluated all inclusive bounds on compound declared constraints (`>=1.0.0, <=1.5.0`), and added ``/`` TOML string escape decoding.
- **Compiler Core (`crates/izel_resolve/src/lib.rs`)**: Made `LoadingModuleGuard::drop` recover from poisoned `RwLock`s via `unwrap_or_else(|e| e.into_inner())` to avoid double-panic aborts during unwind.
- **Tooling, Installers & CI**: Added Git Bash/WSL/POSIX shell detection on Windows, active-terminal (`!exitStatus`) reuse, `izel.restartLsp` + configuration change restart, and automated Node tests (`npm test`) in `tools/grammar/vscode-izel`; guarded missing `--version`/`--dir` values in `install.sh`; replaced hardcoded `/izel/izel/` path splitting with `os.path.relpath` in `.github/workflows/ci.yml`; and restored the `v0.40.0` milestone row in `docs/ROADMAP_TO_V1.md`.

## [0.41.0] - 2026-12-21

### Fixed & Hardened
- **Runtime & Codegen (`crates/izel_codegen`)**: Bounded `tcp_connect_addrs` with a single shared deadline across all resolved addresses, reset `io_last_status` to `0` on connect success, rejected empty hosts in `izel_net_tcp_connect_port`, surfaced timeout status on partial TCP reads via `io_last_status`, and clamped Windows MSVC `_read`/`_write` counts to `i32::MAX`.
- **Standard Library HTTP (`std/http.iz`)**: Rejected empty/whitespace hosts in `http_get`/`http_get_hex`/`http_post`, validated the HTTP version token and stopped status-line scanning before CR/LF in `http_status_code`, and required a complete `\r\n\r\n` header terminator in `http_content_length`.
- **Package Manager (`crates/izel_pm`)**: Decoded standard TOML escapes (`\n`, `\r`, `\t`, `\\`, `\"`), added SemVer 2.0 prerelease ordering (`1.0.0-alpha < 1.0.0`), normalized declared dependency constraint operators before advisory matching, stripped inline comments on TOML section headers, and loaded `izel-advisories.toml` once per audit.
- **Compiler Core (`crates/izel_resolve`, `crates/izel_borrow`)**: Added an RAII `LoadingModuleGuard` for `loading_modules` cleanup and made `block_successors` exhaustive over `Terminator`.
- **Tooling, Installers & Docs**: Fixed VS Code Windows PowerShell invocation (`& '...'`) vs `cmd.exe` quoting, handled `client.start()` errors and terminal reuse in `tools/grammar/vscode-izel/extension.js`, made `install.ps1` fail closed on missing binaries, added `extract_dir` to Scoop `autoupdate`, removed silent `LICENSE` copy fallback in `release.yml`, closed the `SECURITY.md` version gap with full GPG fingerprint, and removed duplicate unnumbered `docs/book/` redirect stubs.

## [0.40.0] - 2026-12-21

### Fixed
- **Windows MCJIT Parity (`izel_codegen`)**: Mapped all 12 remaining `KNOWN_C_SYMBOLS` (`atoi`, `atol`, `strtol`, `strtod`, `sqrt`, `sin`, `cos`, `tan`, `pow`, `floor`, `ceil`, `fabs`) in `win_c_mappings`, disposed `cloned_mod` on `WindowsJitEngine::create` error, and clamped 64-bit `win_posix_write`/`win_posix_read` lengths to `c_uint::MAX`.
- **Networking Resilience (`sys_runtime`)**: Retried `ErrorKind::Interrupted` (`EINTR`) in `read_tcp_stream_with_deadline` while deadline remains, and iterated all resolved `SocketAddr`s in `tcp_connect_str` instead of only the first address.
- **HTTP Hardening (`std/http.iz`)**: Rejected NUL/control bytes in headers and whitespace/empty targets in `http_has_invalid_path`, enforced `100..=599` + trailing delimiter check in `http_status_code`, and short-circuited sequential TCP writes on error.
- **Package Manager Security (`izel_pm`)**: Hardened TOML advisory parser (escaped double quotes, single-quoted strings, inline `#` comments, `[section]` boundary isolation), added semver range matching (`<`, `<=`, `>`, `>=`, `^`, `~`, comma-separated ranges), and deduplicated audit findings.
- **Packaging, Installers & Tooling**: Fixed PowerShell `${ArchiveName}:` interpolation bug in `install.ps1`, added fail-closed binary check in `install.sh`, fixed nested `izel-windows-x86_64` zip paths in Scoop and Winget manifests, updated VS Code `shellQuote()` for Windows `cmd.exe` + PowerShell compatibility, and synced documentation and `SECURITY.md` release verification commands.

## [0.39.4] - 2026-12-21

### Fixed
- **Windows Release Build (`izel_codegen`)**: Switched benchmark JIT lookup (`measure_fn!`) from `execution_engine.get_function` to `execution_engine.get_function_address` + function pointer transmute so `WindowsJitEngine` compiles cleanly across all targets alongside `LLVMCodeModelLarge` MCJIT execution.

## [0.39.3] - 2026-12-21

### Fixed
- **Windows x86_64 MCJIT Relocation & POSIX Symbol Mapping (`crates/izel_codegen`)**: Switched Windows MCJIT initialization to `LLVMCreateMCJITCompilerForModule` with `LLVMCodeModelLarge` (preventing 32-bit `IMAGE_REL_AMD64_REL32` truncation access violations across 64-bit ASLR spans) and mapped remaining POSIX symbols (`write`, `read`, `open`, `close`, `lseek`, `_exit`, `getchar`, `system`, `fork`, `execvp`, `waitpid`).

## [0.39.2] - 2026-12-21

### Fixed
- **Windows Release Build (`crates/izel_codegen/Cargo.toml`)**: Added `libc = "0.2"` under `[target.'cfg(windows)'.dependencies]` so the Windows MCJIT C runtime symbol mappings (`win_c_mappings`) compile cleanly on `windows-msvc`.

## [0.39.1] - 2026-12-21

### Fixed
- **Windows MCJIT C Symbol Resolution (`izel_codegen`)**: Explicitly mapped standard C runtime symbols (`printf`, `snprintf`, `sprintf`, `puts`, `malloc`, `calloc`, `realloc`, `free`, `memcpy`, `fopen`, etc.) via `ExecutionEngine::add_global_mapping` on Windows MSVC so JIT execution (`izelc --run`) resolves UCRT/legacy stdio symbols cleanly without null-pointer access violations.
- **VS Code Extension Manifest (`tools/grammar/vscode-izel/package.json`)**: Restored `package.json` and bumped extension version to `0.39.1`.

## [0.39.0] - 2026-12-21

### Fixed
- **Cross-Platform Release & Packaging (`izel_codegen`, `packaging/`, `flake.nix`, `install.sh`, `install.ps1`)**:
  - Removed `#[cfg(unix)]` from `encode_unix_signal_exit` in `crates/izel_codegen/src/lib.rs`, unblocking `windows-latest (windows-x86_64)` builds in `release.yml`.
  - Aligned Homebrew, Scoop, and Winget package manifests with versionless release asset names (`izel-<target>.tar.gz` / `izel-windows-x86_64.zip`) and added `SHA256SUMS.txt` checksum metadata.
  - Updated `flake.nix` to install `std/` alongside binaries and expose `meta` and `devShells.default`, and added the `npm` ecosystem to `.github/dependabot.yml` for `tools/grammar/vscode-izel`.
- **VS Code Extension (`tools/grammar/vscode-izel`)**:
  - Fixed `shellQuote()` POSIX single-quote escaping (`'\''`) and hardened Windows quoting; documented `izel.lsp.enabled`, `izel.lsp.path`, and `izel.pm.path` in README.
- **Runtime, `std/http` & Package Manager (`sys_runtime`, `std/http.iz`, `izel_pm`)**:
  - Enforced total read deadlines in `sys_runtime` (`read_tcp_stream_with_deadline`), propagated hard TCP read errors instead of treating partial reads as success, and bracketed bare IPv6 literals in `format_host_port`.
  - Rejected CRLF header injection, checked all TCP write return values, rejected trailing non-whitespace junk in `http_content_length`, and bumped `User-Agent` to `izel-http/0.39.0` in `std/http.iz`.
  - Passed consistent `.izel-cache` directory across all `izel_pm` lock/verify/check/build/audit commands, aligned git cache resolution, descended into cached git dependency manifests in `audit_deps_recursive`, and allowed `|` inside TOML `[[advisory]]` summary strings.
- **Compiler Soundness & MIR Spans (`izel_ast_lower`, `izel_typeck`, `izel_mir`)**:
  - Changed `generate_roundtrip_test` fallback parameter type from `Type::Prim(shape_name)` to `Type::Path(vec![shape_name], vec![])`.
  - Tightened forward `verify_dual` in `izel_typeck` so `encode` returning `T?`/`T!` does not silently unify with an unwrapped `T` decode parameter.
  - Expanded `MirLowerer::stmt_span_lo` via `expr_span_lo` to extract source spans from `Call`, `Binary`, `Unary`, `Given`, `While`, `Branch`, `Each`, `Return`, `Raw`, `Tide`, and `Cascade` expression statements for DWARF debug info.

## [0.38.0] - 2026-12-21

### Fixed
- **Compiler Soundness (`izel_ast_lower`, `izel_typeck`, `izel_borrow`)**:
  - Fixed `generate_roundtrip_test` to take an `input` parameter and assert `decoded == input` instead of 0-arg `encode()` with `decoded == encoded`.
  - Added reverse-direction symmetry verification in `verify_dual` (`decode` return type unwrapped from `Cascade`/`Optional` must unify with `encode` input parameter).
  - Proof-gated `Witness<T> -> BuiltinWitness<K, T>` downcasting in `TypeChecker::unify`.
  - Made `BorrowChecker::instruction_uses_any` exhaustive across all MIR `Instruction` and `Rvalue` variants (`Ref`, `Phi`, etc.) so borrows cannot expire prematurely.
- **DWARF Debug Info & HIR Metadata (`izel_mir`, `izel_codegen`)**:
  - Added `MirBody::instr_spans` populated from real HIR statement spans during MIR lowering and replaced synthetic DWARF coordinates with real source line/column lookups.
  - Encoded `str` and `Type::Pointer` as DWARF pointer types in `debug_info.rs`, and wired `HirShape::field_types` and `HirScroll::variants` into `Codegen::collect_shapes_from_items`.
- **Runtime, Stdlib & Package Manager (`sys_runtime`, `std/net`, `std/http`, `izel_pm`)**:
  - Unified the 3-way git cache directory mismatch across `resolve.rs`, `lockfile.rs`, and `main.rs` via `git_cache_dir_for_source`.
  - Wired `audit_izel_project` to pass `.izel-cache` to lockfile verification, walk transitive path dependencies recursively, and parse real TOML `[[advisory]]` tables alongside legacy pipe format.
  - Looped `read_tcp_raw_bytes` in `sys_runtime.rs` until EOF, cap, or timeout; exposed `net_tcp_read_hex` in `std/net.iz`; added `http_get_hex`, `User-Agent: izel-http/0.38.0`, and overflow/duplicate `Content-Length` hardening in `std/http.iz`.
- **Tooling, CI, Packaging & Docs**:
  - Avoided clearing `analysis_cache` on no-op LSP `upsert_document` calls; shell-quoted VS Code terminal commands and removed duplicate config keys.
  - Tightened `IZEL_MIN_COVERAGE: 99` in CI alongside literal 100.00% F/B/L/R branch-coverage gate, added `.github/dependabot.yml`, expanded `SECURITY.md`, added Homebrew/Scoop/winget/Nix manifests, updated installer examples, and fixed `ROADMAP_TO_V1.md` / `README.md` version drift.

## [0.37.0] - 2026-12-21
- **Compiler Soundness (`izel_typeck`)**: Enforced parameter and return type checking on `impl` methods against `weave` signatures, type-checked `shape` invariants as `bool` with field bindings in scope, enforced `dual` encode/decode signature symmetry, and removed unsound `?T <-> T!` cross-unification.
- **Dual Elaboration (`izel_ast_lower`)**: Added real equality assertion in generated `dual` round-trip tests and preserved real parameter/return types in `derive_decode_from_encode` / `derive_encode_from_decode`.
- **HIR & Statement-Level NLL Borrow Checker (`izel_hir`, `izel_borrow`)**: Preserved typed fields in `HirShape` and variant definitions in `HirScroll`; upgraded `ActiveBorrow` with statement-level `last_use_in_block` NLL tracking.
- **Per-Instruction DWARF Debug Locations (`izel_codegen`)**: Wired `MirCodegen` to emit per-instruction and per-terminator DWARF `DILocation` metadata throughout function bodies.

## [0.36.0] - 2026-12-21
- **Stdlib Collections (`std/collections.iz`)**: Upgraded `StrMap` to store exact key bytes in an inline key pool for true collision-free string equality and added `strmap_put_grow` for automatic bucket/key-pool rehashing and tombstone compaction.
- **Networking & HTTP (`std/net.iz`, `std/http.iz`, `sys_runtime.rs`)**: Added binary-safe `net_tcp_read_hex` intrinsic without lossy UTF-8 replacement, raised HTTP/1.1 read cap to 4 MiB, updated `User-Agent: izel-http/0.36.0`, and added case-insensitive `http_content_length` parsing.
- **Package Manager (`izel_pm`)**: Upgraded `collect_izel_dep_paths` for transitive path + cached git dependencies with cycle detection, upgraded `compute_git_sha256_with_dir` to hash checked-out git directory trees, made `izel tree` recursive with cycle detection, and added structured `izel-advisories.toml` checks to `izel audit`.

## [0.35.0] - 2026-12-20
### Fixed
- **Unix Installer & Bundled `std/` Auto-Discovery (`install.sh`, `izel_resolve`, `release.yml`)**: Fixed `install.sh` target names to hyphenated format (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`) matching release archives, added `<exe_dir>/../std` and `<exe_dir>/std` auto-discovery in `resolve_std_module_path`, and added extracted-archive out-of-repo smoke tests in `release.yml`.
- **Security & CI Coverage Gate (`izel_pm`, `izel_resolve`, `ci.yml`)**: Enforced literal 100.00% Functions/Branches/Lines/Regions (0 missed) in CI `branch-coverage`, hardened `validate_git_ref` to a strict allowlist with `git checkout --detach`, and blocked `..`/absolute path traversal in `resolve_dep_module_path`.
- **LSP & VS Code Extension (`izel_lsp`, `vscode-izel`)**: Added per-document CST caching (`CstCache`) so unchanged sibling files skip re-parsing, fixed scoped rename so resolved symbols never leak onto unresolved same-name identifiers, and updated VS Code commands to honor `izel.lsp.path` and launch `izel repl`.
- **Live Reference Apps & Docs Truth (`sample_applications/projects/`, `README.md`, `ROADMAP_TO_V1.md`)**: Upgraded `cli_kv_processor` (`std/args`) and `http_json_service` (real loopback TCP `std/http` server+client + `http_body_offset`) and synced documentation metrics to `v0.35.0`.

## [0.34.0] - 2026-12-20
### Added
- **LSP Incremental Analysis Caching (`izel_lsp`)**: Added FNV-1a workspace snapshot hashing and `AnalysisCache` in `collect_analyzed_documents` with automatic cache invalidation on `upsert_document` and `remove_document`, plus `std/collections` (`vec_reserve`, `vec_push_grow`, `strmap_*`) hover signatures.
- **Multi-File Real-World Reference Projects (`sample_applications/projects/`)**: Added and CI-verified two multi-module Izel projects — `cli_kv_processor` (`Izel.toml`, `src/metrics.iz`, `src/main.iz`) and `http_json_service` (`Izel.toml`, `src/router.iz`, `src/main.iz`) — exercising `std/collections`, `std/json`, `std/http`, and local module imports.

## [0.33.0] - 2026-12-20
### Added
- **Growable Vec & 64-Bit Collision-Resistant StrMap (`std/collections.iz`)**: Added `vec_reserve` and `vec_push_grow` for dynamic heap-allocated vector growth, plus `strmap_new`/`strmap_put`/`strmap_get_or`/`strmap_contains`/`strmap_remove`/`strmap_len`/`strmap_free` backed by dual 32-bit FNV-1a + DJB2 hashes.
- **Native Package Manager Dependency Wiring (`izel_pm` + `izel_resolve`)**: `izel` now propagates `Izel.toml` path dependencies to `izelc` via `IZEL_DEP_PATHS`, enforces `--frozen` on native Izel `build` and `check`, and executes native `izel tree` and `izel audit` (SHA-256 lockfile + unpinned dependency checks) without falling back to `cargo`.
- **Higher Network I/O Cap (`izel_codegen`)**: Raised `MAX_IO_BYTES` in `sys_runtime` from 64 KiB to 4 MiB for TCP/UDP/HTTP reads.

## [0.32.0] - 2026-12-20

### Fixed
- **Typed `scroll` Variant Payloads (`izel_parser`, `izel_ast_lower`)**: Upgraded `parse_variant` to parse real `NodeKind::Field` nodes for struct variants (`Circle { radius: f64 }`) and `NodeKind::Type` nodes for tuple variants (`Point(f64, f64)`), and fixed `lower_variant` so variant names are preserved instead of overwritten by payload identifiers.
- **Type Checker Soundness (`izel_typeck`)**:
  - Removed unsound implicit unwrapping of `?T -> T` and `T! -> T` in `TypeChecker::unify` while preserving sound one-way promotion (`T -> ?T`, `T -> T!`).
  - Added parameter arity validation in `check_impl` comparing `impl` method signatures against their `weave` declarations.
  - Replaced `println!` side-effect in `verify_dual` with structural body verification diagnostics.
- **Dual Elaboration (`izel_ast_lower`)**: Generated non-empty `encode()` -> `decode(encoded)` roundtrip call statements in `generate_roundtrip_test`.

## [0.31.0] - 2026-12-20

### Added
- **Shell-Free Process Execution (`std/process.iz`, `izel_codegen`, `izel_lint`, `izel_lsp`)**: Added `izel_proc_spawn` C-ABI intrinsic and `proc_spawn` / `proc_spawn_ok` helpers invoking `Command::new(program)` directly without `/bin/sh -c` or `cmd.exe /C`.
- **Platform-Aware Linker Selection (`izel_codegen`)**: Added `IZEL_CC` override and Windows `clang` default in `CodeGen::link_executable` instead of hardcoding `cc`.
- **VS Code LSP Client Wiring (`tools/grammar/vscode-izel`)**: Wired `vscode-languageclient` to launch `izelc lsp` over stdio with `izel.lsp.enabled` and `izel.lsp.path` settings, synced to `0.31.0`.

### Fixed
- **Release & Installer Parity (`install.sh`, `install.ps1`, `.github/workflows/release.yml`, `nightly.yml`, `ci.yml`)**: Aligned Unix and Windows installer target triples to hyphenated release artifact names (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `windows-x86_64`), enforced fail-closed SHA-256 checksum verification in both installers, bundled `std/` inside release archives, added `examples/hello.iz --run` smoke tests, scheduled `nightly.yml` daily at `03:00 UTC`, and corrected stale `48/48` Stage-3 labels to `60/60`.
- **Security & LSP Hardening (`SECURITY.md`, `izel_pm`, `izel_lsp`)**: Fixed `SECURITY.md` contact email typo; added `validate_git_ref` in `izel_pm` to reject leading `-`, `..`, whitespace, and control characters in git `tag`/`branch`/`rev` before invoking `git`; eliminated unsafe raw-name fallback in `izel_lsp` `rename` so unrelated resolved symbols with the same name are never overwritten.
- **Documentation Accuracy**: Added `std/http.iz` and `proc_spawn` to `std/README.md`, updated `docs/book/00-intro.md`, corrected `docs/checklist.md` public registry status, fixed `v0.30.3` changelog date ordering, and updated `docs/ROADMAP_TO_V1.md`.

## [0.30.6] - 2026-12-20

### Changed
- **Wave 11 Complete 100.00% Workspace Coverage Closure (Batches 11A–11G)**:
  - Nightly workspace coverage (`cargo +nightly llvm-cov --workspace --all-features --branch`) reached **literal 100.00% across all four metrics with zero misses workspace-wide**:
    - **Functions**: **100.00%** (`1,798 / 1,798`, 0 missed)
    - **Branches**: **100.00%** (`6,534 / 6,534`, 0 missed; −12 missed vs. v0.30.5)
    - **Lines**: **100.00%** (`28,215 / 28,215`, 0 missed; −54 missed vs. v0.30.5)
    - **Regions**: **100.00%** (`28,737 / 28,737`, 0 missed; −197 missed vs. v0.30.5)
  - Closed every remaining uncovered line, branch, and region across all workspace crates (`izel_ast_lower`, `izel_borrow`, `izel_codegen`, `izel_driver`, `izel_fmt`, `izel_lexer`, `izel_lint`, `izel_lsp`, `izel_mir`, `izel_opt`, `izel_parser`, `izel_pm`, `izel_resolve`, and `izel_typeck`), eliminating dead guards, unifying `#[cfg(test)]` instantiation gates, and adding targeted unit/integration test suites.

## [0.30.5] - 2026-12-19

### Changed
- **Wave 10 Coverage Closure (Batches 10A–10E)**:
  - Nightly workspace coverage (`cargo +nightly llvm-cov --workspace --all-features --branch`): **100.00% Functions** (`1,737 / 1,737`, 0 missed), **99.82% Branches** (`6,490 / 6,502`, 12 missed; −73 missed branches vs. v0.30.4, an 85.9% reduction), **99.80% Lines** (`27,450 / 27,504`, 54 missed; −52 missed lines), and **99.29% Regions** (`27,611 / 27,808`, 197 missed; −62 missed regions).
  - Closed `izel_opt/src/passes/cfg_simplify.rs` (**100.00% L/B/R/F**), `izel_mir/src/optim.rs` (**100.00% B/F**), `izel_pm/src/lockfile.rs` (**100.00% L/B/F**), and `izel_pm/src/resolve.rs` (**100.00% L/B/F**).
  - Removed mathematically dead guards across `izel_parser`, `izel_lsp`, and `izel_codegen`, and closed split-instantiation (`rlib` + unit) branches across `izel_ast_lower`, `izel_borrow`, `izel_codegen`, `izel_driver`, `izel_lsp`, `izel_mir`, `izel_opt`, `izel_parser`, `izel_pm`, and `izel_typeck`.

## [0.30.4] - 2026-12-19

### Changed
- **Wave 9 Coverage Closure**:
  - Nightly workspace coverage (`cargo +nightly llvm-cov --workspace --all-features --branch`): **100.00% Functions** (`1,737 / 1,737`), **99.61% Lines** (`27,401 / 27,507`, −13 missed), **99.07% Regions** (`27,558 / 27,817`, −14 missed), and **98.70% Branches** (`6,437 / 6,522`, −21 missed).
  - Closed `izel_query/src/lib.rs` to **100.00% across all four metrics** via single function-pointer monomorphization of `Database::execute`.
  - Closed remaining testable branches and removed mathematically dead/redundant guards across `izel_lsp`, `izel_opt` (`dse`, `sccp`, `cfg_simplify`, `jump_thread`), `izel_lint`, `izel_borrow`, `izel_mir`, `izel_typeck`, `izel_ast_lower`, `izel_parser`, `izel_resolve`, `izel_driver`, `izel_pm`, and `izel_codegen`.

## [0.30.3] - 2026-12-19

### Added
- Wave 7 & Wave 8 single-instantiation (`rlib` + unit) coverage closure suites across `izel_lexer`, `izel_fmt`, `izel_lint`, `izel_borrow`, `izel_resolve`, `izel_opt`, `izel_query`, `izel_parser`, `izel_ast_lower`, `izel_typeck`, `izel_mir`, `izel_codegen`, `izel_lsp`, `izel_pm`, and `izel_driver`.
- Brought `crates/izel_parser/src/eval.rs` to 100.00% line, branch, region, and function coverage, and drove `crates/izel_parser/src/expr.rs`, `crates/izel_resolve/src/lib.rs`, `crates/izel_lint/src/lib.rs`, and `crates/izel_borrow/src/lib.rs` to 100.00% line coverage.

### Fixed
- Removed unreachable float fallback branch in `izel_codegen/src/lib.rs` and unreachable `?` error propagation in `izel_lsp/src/lib.rs`.

### Coverage (Verified CI `cargo +nightly llvm-cov --workspace --all-features --branch`)
- **Functions**: 100.00% (1,737 / 1,737, 0 missed)
- **Lines**: 99.57% (27,397 / 27,516, 119 missed; down from 230 missed in v0.30.2)
- **Regions**: 99.02% (27,551 / 27,824, 273 missed; down from 427 missed in v0.30.2)
- **Branches**: 98.38% (6,430 / 6,536, 106 missed; down from 206 missed in v0.30.2)

## [0.30.2] - 2026-12-19

### Added
- Comprehensive Wave 1–6 unit and integration coverage suites across `izel_lexer`, `izel_parser`, `izel_ast_lower`, `izel_hir`, `izel_resolve`, `izel_typeck`, `izel_borrow`, `izel_lint`, `izel_fmt`, `izel_mir`, `izel_opt`, `izel_query`, `izel_codegen`, `izel_lsp`, `izel_driver`, and `izel_pm`.
- Added `crates/izel_lexer/tests/rlib_coverage_w6.rs` bringing `crates/izel_lexer/src/lexer.rs` to 100.00% line, branch, region, and function coverage.
- Added full `LspService` client-connected async endpoint tests in `izel_lsp`.

### Fixed
- Removed mathematically redundant `!addr_taken.contains(dst)` branch in `izel_opt::passes::dse::DsePass` (since `overwritten` only tracks non-address-taken locals).
- Cleaned unreachable short-circuit branches in `izel_parser/src/eval.rs` and `izel_lint/src/lib.rs`.

### Coverage (Verified CI `cargo +nightly llvm-cov --workspace --all-features --branch`)
- **Functions**: 100.00% (1,737 / 1,737)
- **Lines**: 99.18% (27,289 / 27,515)
- **Regions**: 98.49% (27,417 / 27,836)
- **Branches**: 96.91% (6,338 / 6,540, up +5.10pp from 91.81% in v0.30.1)
- **Stable LCOV**: 99.79%

## [0.30.1] - 2026-12-19

### Testing & Coverage
- **100.00% Function Coverage & 99.55% Stable LCOV Coverage**: Expanded unit and integration test suites across `izel_codegen`, `izel_pm`, `izel_opt`, `izel_mir`, `izel_hir`, `izel_borrow`, `izel_lint`, `izel_lsp`, `izel_parser`, `izel_ast_lower`, and `izel_typeck`, adding a loopback integration test for `std/http.iz` and a nightly `branch-coverage` CI job tracking lines, branches, regions, and functions.
- **Compiler & Runtime Refactoring**: Unwrapped infallible LLVM IR builder calls in `izel_codegen`, deduplicated borrow-liveness closures in `izel_borrow`, consolidated duplicated comment/literal scanners in `izel_lsp`, extracted shared trap/CSE invalidation helpers in `izel_mir::optim`, and removed dead code branches in `izel_lint`.

## [0.30.0] - 2026-12-19

### Added
- **One-Line Prebuilt Installers (`install.sh`, `install.ps1`)**: Cross-platform curl/PowerShell installers fetching verified GitHub Release tarballs/zips for `linux_x86_64`, `linux_aarch64`, `macos_aarch64`, and `windows_x86_64` with SHA-256 verification and `--dry-run` support.
- **Interactive `izel repl` (`izel_pm`)**: Interactive LLVM JIT REPL with persistent `draw`/`forge`/`struct`/`enum`/`let` session state, `:help`/`:vars`/`:clear`/`:load`/`:quit` meta-commands, and non-interactive `izel repl --eval <expr>` mode.
- **Git-URL Dependencies (`izel_pm`)**: Full `Izel.toml` inline-table support for `{ git = "https://...", tag | branch | rev = "..." }`, deterministic local git cache checkout with offline cache hits, and lockfile v2 SHA-256 verification.
- **Standard Library HTTP/1.1 (`std/http.iz`)**: Added the 32nd runtime-backed standard library module with `http_get`, `http_post`, `http_raw_request`, `http_send_response`, `http_status_code`, `http_body_offset`, and status classifiers built over `std/net`.
- **Upgraded VS Code Extension (`tools/grammar/vscode-izel/`)**: Added `izel_lsp` language client integration, Glacial Monograph 256×256 extension icon, and v0.30.0 manifest updates.

## [0.29.2] - 2026-12-18

### Testing & Coverage
- Expanded unit test coverage across `izel_codegen` (`sys_runtime` C-ABI shims, all 74 `get_izel_*` LLVM declaration helpers, and DWARF `DebugEmitter` function/local emission), `izel_lint` (all AST type/pattern/expr/stmt/item walkers and call collectors), `izel_lsp` (char/string literal scanners, ward type collection, and std path resolution), `izel_borrow` (aliasing chains, mutable borrow conflicts, zone escapes, and phi propagation), `izel_opt` (`dse`, `cfg_simplify`, `sccp`, `jump_thread`), `izel_pm` (`lockfile` error/integrity paths), `izel_query` (`cache`), `izel_parser`, `izel_hir`, and `izel_mir`.
- Fixed hardcoded DWARF producer version in `izel_codegen/src/debug_info.rs` to derive dynamically from `CARGO_PKG_VERSION`.

## [0.29.1] - 2026-12-18

### Fixed
- **Borrow Checker (`izel_borrow`)**: Guarded `Instruction::Phi(dest, incoming)` initialization on `!incoming.is_empty()` in both dataflow and borrow-checking passes so empty `Phi` nodes do not falsely mark locals initialized.

### Tests & Coverage
- **100.00% Line Coverage Achieved** on `izel_doc` (271/271 lines, 100% regions/functions) and `izel_lexer` (100% lines/functions across all modules), alongside existing 100.00% crates (`izel_span`, `izel_session`, `izel_std`, `izel_proc_macro`).
- **Expanded Line Coverage** across `izel_diagnostics` (`99.60%`), `izel_pm/src/manifest.rs` (`99.48%`), `izel_pm/src/resolve.rs` (`98.03%`), `izel_opt/src/passes/dse.rs` (`97.17%`), `izel_pm/src/sha256.rs` (`95.38%`), `izel_pm/src/lockfile.rs` (`81.90%`), `izel_query`, and `izel_lint`.

## [0.29.0] - 2026-12-18

### Added
- **AVX-512 / Hardware FMA SIMD Codegen & Target-CPU Propagation (`izel_codegen`)**:
  - Upgraded `simd_f64_dot` (`v8f64` × 4 = 32 doubles/iter) and `simd_f64_conv1d4` (`v8f64`, 8 doubles/iter) to `llvm.fmuladd.v8f64` hardware FMA with `noalias`/`readonly`/`nocapture` pointer attributes.
  - Propagated host `target-cpu`, `tune-cpu`, and `target-features` function attributes in `prepare_and_optimize_target` so LLVM 17 unlocks native AVX-512F / FMA lowering across the whole compiled module.
- **Live 14-Domain Benchmark Suite Re-Run (`benchmarks/RESULTS.md`, `benchmarks/results.json`, `docs/assets/benchmark_chart.png`)**:
  - Achieved **12 / 14 #1 Fastest Overall** across 6 languages (**14/14 clean sweep** over Rust `1.100 -O3` and Python 3.11; **14/14 unbeaten** vs C++20 `g++ 12 -O3` with 13 wins and 1 tie on `fp_sqrt_10m`; **13/14** over C `clang 17 -O3` and Go `1.19`).
  - Cut `conv1d_2m_simd` latency from `9.99 ms` → **`7.56 ms`** (`1.46×` faster than C, `1.57×` faster than Rust); 100/100 sample apps pass in `1.758 s` (`17.58 ms/app`, `56.89 apps/sec`).
- **Workspace Line & Branch Coverage Expansion (`izel_diagnostics`, `izel_lexer`, `izel_doc`, `izel_opt`)**:
  - Expanded verified `cargo-llvm-cov` line coverage across core crates: `izel_diagnostics` (`77.84%` → **`99.55%`**, 100% functions), `izel_lexer` (`74.78%` → **`96.87%`**), `izel_doc` (`91.72%` → **`96.64%`**, 100% functions), and `izel_opt` (`89.77%` → **`93.87%`**, `sccp.rs` `75.79%` → **`92.17%`**), alongside existing `100.00%` crates (`izel_span`, `izel_session`, `izel_std`, `izel_proc_macro`).
- **WASM Playground (`29 → 30 presets`)**:
  - Added the 30th preset (`v029_ultra_polish`) showcasing contracts, scoped zones, and deterministic loops, and rebuilt `tools/playground/pkg/` on `v0.29.0`.

### Fixed
- **Typechecker Elided Pointer Lifetime Unification (`izel_typeck`)**:
  - Fixed `Type::Pointer` unification so elided anonymous pointer lifetimes (`Lifetime::Anonymous(_)`) cleanly unify with concrete regions (such as `Lifetime::Static`) while still rejecting mismatched named lifetimes.
- **Benchmark Harness Resilience (`benchmarks/run_benchmarks.py`, `benchmarks/family_challengers.py`)**:
  - Added automatic `clang-17`/`clang` fallback and graceful skipping when optional challengers (`nim`, `zig`, `ldc2`) are absent on a runner.
- **10-Subagent Adversarial Audit Hardening (`izel_typeck`, `izel_borrow`, `izel_mir`, `izel_opt`, `izel_codegen`, `izel_pm`, `izel_lsp`)**:
  - Restricted anonymous-to-`'static` pointer unification to opaque `*void`, fixed `effect_set_from_names` purity checks, and enforced struct-literal witness unification direction in `izel_typeck`.
  - Guarded out-of-range shift counts in MIR `ConstFold` and `izel_opt` SCCP, removed reverse-index assumption in MIR `Licm`, and prevented `Gvn` from deduplicating `Operand::Move` or crossing `StorageLive`/`StorageDead`/`ZoneExit`.
  - Hardened runtime intrinsics in `izel_codegen` (`simd_f64_conv1d4` early `n <= 0` guard, negative-size clamping in `mem_alloc`/`mem_calloc`, 8-byte alignment + wrap checks in `zone_arena_alloc`, bounded `try_reserve_exact` in `izel_rt_shape_alloc`, `saturating_add` on zone/tide counters, `str_len` null guard, and `izel_runtime_abi_version()` export).
  - Hardened `izel_pm` lockfile verification (prevented v1 downgrade bypass under `--locked`, rejected `..` path traversal, rejected symlinked package roots, and fail-fast on explicit `IZEL_PM_IZELC`) and poison-safe lock recovery in `izel_lsp`.

## [0.28.0] - 2026-12-18

### Added
- **Normative Specification Conformance Suite (`izel_driver`, `docs/SPEC_CONFORMANCE_MATRIX.md`)**:
  - Added 1:1 executable specification conformance tests (`crates/izel_driver/tests/test_spec_conformance.rs`, 14 tests) covering Chapters 01–09 (`docs/spec/01-lexical.md`–`09-duality.md`) and Appendices A–C, tracked in `docs/SPEC_CONFORMANCE_MATRIX.md`.
- **Continuous Fuzzing & 3-Way Differential Stress Gate (`tests/`, `izel_driver`)**:
  - Added deterministic zero-panic seeded fuzzing and mutation stress harness (`tests/tests/fuzz_stress_gate.rs`, 4 suites across lexer, parser, resolver, AST lowerer, and typechecker).
  - Upgraded `crates/izel_driver/tests/test_differential_opt.rs` to 3-way `-O0` vs `-O2` vs `-O3` equivalence verification with 4 additional stress cases (`14/14` tests).
- **Cross-Platform Release Matrix, C-ABI Runtime Versioning & Language Freeze (`.github/workflows/release.yml`, `izel_session`, `izel_driver`, `docs/STABILITY_AND_FREEZE.md`)**:
  - Added `linux-aarch64` (`ubuntu-24.04-arm`) to the release matrix alongside `linux-x86_64`, `macos-aarch64`, and `windows-x86_64`, plus pre-packaging `--version` / `--abi-version` smoke tests.
  - Exported `IZEL_RUNTIME_ABI_VERSION` (`1.0.0-rc1`), `IZEL_LANGUAGE_FREEZE_SPEC` (`izel-2026-v1.0-freeze`), and `izelc --abi-version` with automated verification (`crates/izel_driver/tests/test_abi_version.rs`).
  - Published `docs/STABILITY_AND_FREEZE.md` documenting language freeze scope, C-ABI stability rules, and cross-platform support tiers.
- **WASM Playground (`28 → 29 presets`)**:
  - Added the `v028_spec_freeze` preset demonstrating contracts, scoped zones, and SemVer validation under `izel-2026-v1.0-freeze`, and rebuilt `tools/playground/pkg/` on `v0.28.0`.

## [0.27.0] - 2026-12-18

### Added
- **Deterministic SHA-256 `Izel.lock` Security (`izel_pm`)**:
  - Added pure-Rust FIPS 180-4 SHA-256 hasher and deterministic directory content digesting (`crates/izel_pm/src/sha256.rs`).
  - Added `Izel.lock` v2 generator, parser, renderer, and verifier (`crates/izel_pm/src/lockfile.rs`) supporting `sha256:<64-hex>` content-addressed digests for root, local path, and registry dependencies (with backward-compatible `fnv1a64:` v1 verification).
  - Added `izel lock [--check]`, `izel verify`, and `--locked`/`--frozen` flags on `izel build` and `izel check`.
- **Content-Addressed Incremental Compilation Cache (`izel_query`, `izel_session`, `izel_driver`, `izel_pm`)**:
  - Added atomic persistent `IncrementalCache` and `BuildFingerprintInput` (`crates/izel_query/src/cache.rs`) hashing compiler version, all compilation flags, and transitive loaded module sources.
  - Added `izelc --incremental` / `--cache-dir <dir>` and `izel build --incremental` with cache hit/miss reporting, automatic invalidation on source/import/flag changes, and `.izel-cache/` cleanup in `izel clean`.
- **Native `@bench` Harness (`izel_codegen`, `izel_driver`, `izel_pm`)**:
  - Added `JitBenchOutcome` and `Codegen::run_jit_bench_suite` in `izel_codegen` with `black_box` anti-DCE, warmup loops, and per-iteration `min`/`median`/`mean`/`p95`/`max` ns and `ops/sec` statistics.
  - Wired `izelc --bench`, `--bench-filter`, `--bench-iters`, `--bench-warmup`, and `--bench-json`, and upgraded `izel bench [filter] [--iters <n>] [--warmup <n>] [--json]` in `izel_pm`.
- **WASM Playground (`27 → 28 presets`)**:
  - Added the `v027_bench_lock` preset showcasing `@bench` and `std/crypto` SHA-256 hashing and rebuilt `tools/playground/pkg/` on `v0.27.0`.

## [0.26.0] - 2026-12-18

### Added
- **DWARF Debug Information (`izelc -g` / `--debug`)**:
  - Added `DebugEmitter` (`crates/izel_codegen/src/debug_info.rs`) using LLVM 17 `DIBuilder` to emit `!llvm.dbg.cu`, `!DICompileUnit`, `!DIFile`, `!DISubprogram`, `!DILocation`, `!DILocalVariable` (`llvm.dbg.declare` for parameters and named locals), and `Dwarf Version` (4) / `Debug Info Version` (3) module flags.
  - Wired `-g` / `--debug` into `izel_session` and `izel_driver`, verified end-to-end with LLVM IR verification and ELF `.debug_info`/`.debug_line` object file tests.
- **Structured Diagnostic Catalog (`E0001`–`E0404`, `W0001`–`W0011`) & `--explain`**:
  - Added 35-entry `DIAGNOSTIC_CATALOG`, `lookup_code`, `infer_error_code`, `error_with_code`, `warning_with_code`, and machine-applicable `Fixit`/`TextEdit`/`apply_fixit` in `izel_diagnostics`.
  - Added `izelc --explain <CODE>` CLI support and structured `"code":"E0xxx"` fields in `--error-format json` and `TypeChecker` diagnostics.
- **Linter Expansion (`W0001`–`W0011`), Multi-Edit LSP Quick Fixes & Formatter Idempotency**:
  - Assigned `W0001`–`W0008` codes to all existing AST lints and added `UnusedVariableLint` (`W0009`), `DeadImportLint` (`W0010`), and `OverSpecifiedEffectLint` (`W0011`).
  - Added token-accurate `izel_lint::collect_fixits` for single- and multi-edit fixits (e.g., renaming non-`snake_case` `forge` declarations + all call sites, prefixing unused variables with `_`, removing dead/duplicate `draw` imports) exposed in `izel_lsp` `textDocument/codeAction` alongside structured `E0xxx`/`W0xxx` diagnostic codes.
  - Added `izelc fmt --check <file>` and fixed `!effect` clause spacing in `izel_fmt` for strict idempotency (`format(format(s)) == format(s)`).
  - Updated `izel lint` in `izel_pm` to render structured `[W0xxx]` codes.
- **WASM Playground (`26 → 27 presets`)**:
  - Exported `format_izel`, `lint_izel`, and `explain_code` from `izel_playground` WASM and added the `v026_debug_lint` preset (**24/24** Rust unit tests + **27/27** Node.js ESM presets PASS).

## [0.25.0] - 2026-12-18

### Added
- **Systems, Filesystem, Networking & Concurrency Runtime (`crates/izel_codegen/src/sys_runtime.rs`, `std/fs.iz`, `std/net.iz`, `std/sync.iz`, `std/thread.iz`, `izel_std`)**: Added 44 panic-free C-ABI runtime intrinsics with lock-drop-before-I/O handle registries and JIT allowlisting (`izel_fs_*`, `izel_net_*`, `izel_sync_*`, `izel_thread_*`). Expanded `std/fs.iz` (+11 helpers: `fs_mkdir_all`, `fs_remove_dir_all`, `fs_rename`, `fs_copy`, `fs_file_size`, `fs_is_dir`, `fs_is_file`, `fs_mtime_secs`, `fs_temp_dir`, `fs_free_str`, `fs_is_ok`), and shipped live runtime-backed `std/net.iz` (17 TCP/UDP functions including `net_tcp_connect_port` and `net_udp_send_to_port`), `std/sync.iz` (15 atomic `i64` CAS/fetch-add, mutex cell, and MPSC channel functions), and `std/thread.iz` (6 OS threading & worker pool functions), bringing live `std/` modules to **31** with unit tests and end-to-end JIT verification (`std_fs_net_sync_thread_e2e_runtime_works`).
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`, `stage3_suite.sh`)**: Added collision-free LLVM 17 IR builtins `net_is_valid_port`, `fs_is_ok`, `sync_clamp_timeout`, and `thread_clamp_iters`; expanded `stage3_suite.sh` to **60/60 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `dfac586d190e5c69dca778c0fe851230bb0876c9952643e5829c7807cb781372`.
- **LSP Signatures & WASM Playground (`izel_lsp`, `tools/playground/`)**: Registered all 49 new `std/fs`, `std/net`, `std/sync`, and `std/thread` signatures in `BUILTIN_STD_SIGNATURES` with auto-import quick-fix resolution; embedded `std/net`, `std/sync`, and `std/thread` into the WASM playground with deterministic browser-sandboxed in-memory shims and 3 new runnable presets (`std_net`, `std_sync`, `std_thread` — **23/23 Rust unit tests + 26/26 Node.js ESM presets PASS**).

## [0.24.0] - 2026-12-18

### Added
- **Systems & OS Standard Library (`std/args.iz`, `std/process.iz`, `izel_codegen`, `izel_std`)**: Shipped runtime-backed `std/args.iz` (8 public functions: `args_count`, `args_get`, `args_free_str`, `args_program`, `args_is_flag`, `args_find_flag`, `args_has_flag`, `args_positional_count`) and `std/process.iz` (8 public functions: `proc_pid`, `proc_run`, `proc_is_ok`, `proc_is_error`, `proc_is_signaled`, `proc_signal_num`, `proc_exit_code`, `proc_run_ok`) wired to safe C-ABI runtime intrinsics (`izel_args_count`, `izel_args_get`, `izel_proc_pid`, `izel_proc_run`) with JIT symbol allowlisting, bringing live `std/` modules to **28** with end-to-end JIT verification (`runtime_std_args_and_process_end_to_end`).
- **Native `@test` Runner (`izel_session`, `izel_codegen`, `izel_driver`, `izel_pm`)**: Added `izelc <file> --test` and `--test-filter <substring>` for native `@test` discovery and JIT execution (`prepare_jit_engine`, `JitTestOutcome`, `run_jit_test_suite`) with Rust-style pass/fail summaries and non-zero exit codes on failure; upgraded `izel test` in `izel_pm` to invoke `izelc --test` directly, covered by 6 end-to-end CLI integration tests (`test_driver_test_runner`).
- **Differential `-O0` vs `-O2` Optimizer Verification (`izel_driver`)**: Added 10-case end-to-end differential test suite (`crates/izel_driver/tests/test_differential_opt.rs`) verifying bit-for-bit identical JIT output and exit codes across `-O0` and `-O2` (covering GVN, LICM, jump threading, TCO, DSE, SCCP/inlining, `std/crypto`, `std/regex` + `std/semver`, `std/json` + `std/csv`, and `std/args` + `std/process`).
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`, `stage3_suite.sh`)**: Added LLVM 17 IR builtins `adler32_str`, `fnv1a_64_str`, `proc_pid`, and `proc_is_ok`; expanded `stage3_suite.sh` to **56/56 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `28b1deeb871b41fc2313681da822929d99b0e00ae09e5f9a5e80b07bafe28673`.
- **LSP Quick-Fix Code Actions, WASM Playground & Roadmap (`izel_lsp`, `tools/playground/`, `docs/ROADMAP_TO_V1.md`)**: Upgraded `textDocument/codeAction` with preferred `QuickFix` actions to auto-insert `draw std/<mod>;` for unresolved stdlib identifiers and registered all 16 `std/args` + `std/process` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/args` and `std/process` into the WASM playground with browser-sandboxed shims and 2 new runnable presets (`std_args`, `std_process` — **23/23 presets PASS**); added [`docs/ROADMAP_TO_V1.md`](docs/ROADMAP_TO_V1.md) monitoring roadmap progress through `v0.28.0` → `v1.0.0-rc1`.

## [0.23.0] - 2026-12-18

### Added
- **Runtime Standard Library (`std/regex.iz`, `std/crypto.iz`, `izel_std`, `izel_driver`)**: Shipped live pure-Izel zero-allocation regex engine `std/regex.iz` (8 public functions: syntax validation, anchored/full/unanchored matching, search/end offsets, and non-overlapping match counting supporting anchors `^`/`$`, `.`, character classes `[a-z]`/`[^...]`, shorthand escapes `\d`/`\w`/`\s`/`\D`/`\W`/`\S`, quantifiers `*`/`+`/`?`, grouping `(...)`, and alternation `|`) and cryptographic/checksum module `std/crypto.iz` (10 public functions: hex nibble/digest validation, constant-time string equality, IEEE 802.3 CRC-32, Adler-32, FNV-1a 64-bit, Luhn check-digit validation, and single-pass zero-allocation FIPS 180-4 SHA-256 with 16-word sliding schedule), bringing live `std/` modules to 26; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_regex_and_crypto_end_to_end`).
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/typeDefinition` (resolving `adt#DefId`, `type_info`, definition types, and AST param/alias/return annotations) and `textDocument/implementation` (resolving `weave ... for ...` impl blocks and implementing methods across workspace documents) alongside 18 new `std/regex` and `std/crypto` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/regex` and `std/crypto` into the WASM playground runtime with 2 new runnable presets (`std_regex`, `std_crypto` — 21 presets total) and rebuilt `tools/playground/pkg/` on `v0.23.0`.

## [0.22.0] - 2026-12-18

### Added
- **Runtime Standard Library (`std/datetime.iz`, `std/ip.iz`, `izel_std`, `izel_driver`)**: Shipped live pure-Izel ISO-8601 / RFC 3339 `std/datetime.iz` (12 public functions: Gregorian leap-year/month-length/date validation, day-of-year, Howard Hinnant days-since-epoch and ISO weekday, full timestamp validation with fractional seconds and UTC/`±HH:MM` offsets, component extraction, and `i64` UTC Unix seconds conversion) and IPv4/IPv6 + CIDR `std/ip.iz` (10 public functions: strict dotted-quad validation without leading zeros, `i64` unsigned 32-bit packing, octet extraction, loopback/RFC 1918 private checks, IPv4 CIDR validation and subnet membership, full IPv6 validation with `::` compression and embedded IPv4 tail, IPv6 CIDR validation, and IPv6 loopback detection), bringing live `std/` modules to 24; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_datetime_and_ip_end_to_end`).
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/callHierarchy` (`prepareCallHierarchy`, `incomingCalls`, `outgoingCalls`) and `textDocument/documentLink` (resolving `draw std/<mod>` and local file imports) alongside 22 new `std/datetime` and `std/ip` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/datetime` and `std/ip` into the WASM playground runtime with 2 new runnable presets (`std_datetime`, `std_ip` — 19 presets total) and rebuilt `tools/playground/pkg/` on `v0.22.0`.

## [0.21.0] - 2026-12-17

### Added
- **Runtime Standard Library (`std/toml.iz`, `std/glob.iz`, `izel_std`, `izel_driver`)**: Shipped live pure-Izel TOML v1.0.0 subset `std/toml.iz` (10 public functions: full document validation, section/key counting, section/key presence checks, value offset/length extraction, section-scoped lookup, and typed integer/boolean getters) and linear-space wildcard/path matcher `std/glob.iz` (8 public functions: pattern validation, iterative case-sensitive/case-insensitive matching with `*`, `?`, `[...]` classes, and `\` escapes, path-aware `**` matching, metacharacter detection, literal prefix length, star count, and exact-literal checks), bringing live `std/` modules to 22; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_toml_and_glob_end_to_end`).
- **MIR Dead Store Elimination & Stage-3 Parity (`izel_opt`, `compiler/izelc.iz`, `stage3_suite.sh`, `ci.yml`)**: Added `DsePass` to the default MIR optimizer pipeline (registered after `DcePass`) for sound intra-block backward dead store elimination with address-taken (`&`/`&mut`), division/remainder, `Operand::Move`, and `ZoneEnter`/`ZoneExit` safety barriers; added Stage-3 `toml_is_valid`, `glob_match`, and `glob_has_meta` runtime builtins; expanded `stage3_suite.sh` to **45/45 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `8cb55cd9a70c0ba18e1717ad940947e657b25ca570f99968302c05c184a4d21c`.
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/selectionRange` (strictly expanding token -> line -> enclosing delimiter -> document parent chain) and `textDocument/codeLens` (token-accurate cross-document reference counts plus `▶ Run` / `▶ Run Test` lenses) alongside 18 new `std/toml` and `std/glob` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/toml` and `std/glob` into the WASM playground runtime with 2 new runnable presets (`std_toml`, `std_glob` — 17 presets total) and rebuilt `tools/playground/pkg/` on `v0.21.0`.

## [0.20.0] - 2026-12-17

### Added
- **Runtime Standard Library (`std/semver.iz`, `std/uuid.iz`, `izel_std`, `izel_driver`)**: Shipped live pure-Izel SemVer 2.0.0 `std/semver.iz` (strict validation without leading-zero numeric identifiers, major/minor/patch parsing with `i32` overflow guard, prerelease/build offset inspection, full SemVer 2.0.0 precedence comparison, and caret-style compatibility checks) and RFC 9562/4122 `std/uuid.iz` (canonical 36-char and compact 32-char validation, Nil/Max detection, version nibble, variant decoding, 16-byte random-access decoding, case-insensitive equality, and lexicographical comparison), bringing live `std/` modules to 20; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_semver_and_uuid_end_to_end`).
- **MIR Copy Propagation & Stage-3 Parity (`izel_opt`, `compiler/izelc.iz`, `stage3_suite.sh`, `ci.yml`)**: Added `CopyPropPass` to the default MIR optimizer pipeline (registered ahead of `ConstFoldPass`) for sound intra-block local-to-local copy propagation with address-taken (`&`/`&mut`) exclusion, call/write invalidation, and transitive chain tracking; added Stage-3 `semver_is_valid`, `uuid_is_valid`, and `uuid_version` runtime builtins; expanded `stage3_suite.sh` to **42/42 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `5c66f607cddf04c5c9d6ca91bd97d8a134e56039396f0278043e4aed0c70d7dc`.
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/foldingRange` (brace blocks, multi-line `/~ ... ~/` comments, and consecutive `//` comment runs) and `textDocument/documentHighlight` (scope-aware read/write classification) alongside 19 new `std/semver` and `std/uuid` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/semver` and `std/uuid` into the WASM playground runtime with 2 new runnable presets (`std_semver`, `std_uuid` — 15 presets total) and rebuilt `tools/playground/pkg/` on `v0.20.0`.

## [0.19.0] - 2026-12-17

### Added
- **Runtime Standard Library (`std/base64.iz`, `std/url.iz`, `izel_std`, `izel_driver`)**: Shipped live pure-Izel RFC 4648 `std/base64.iz` (standard & URL-safe alphabets, overflow-guarded encoded length, strict canonical padding-bit validation, zero-allocation byte decoding) and RFC 3986 `std/url.iz` (percent-encoding validation/decoding, scheme/authority/user-info/IPv6-host/port/path/query/fragment inspection), bringing live `std/` modules to 18; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_base64_and_url_end_to_end`).
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/documentSymbol` and case-insensitive `workspace/symbol` with deterministic ordering alongside `std/base64` and `std/url` signatures in `BUILTIN_STD_SIGNATURES`; embedded `std/base64` and `std/url` into the WASM playground runtime with 2 new runnable presets (`std_base64`, `std_url` — 13 presets total) and rebuilt `tools/playground/pkg/` on `v0.19.0`.

## [0.18.0] - 2026-12-17

### Added
- **Native HIR/MIR `let` Type Propagation & Runtime Stdlib (`izel_hir`, `izel_mir`, `std/bytes.iz`, `std/csv.iz`, `std/time.iz`, `std/rand.iz`, `izel_std`, `izel_driver`)**: Propagated explicit `let` type annotations natively through HIR and MIR lowering and removed the `time_as_i64` / `rand_as_i64` helper workarounds from `std/time.iz` and `std/rand.iz`; shipped live pure-Izel `std/bytes.iz` (hex validation/decoding, constant-time byte comparison, big/little-endian integer packing) and RFC 4180 `std/csv.iz` (quoted fields, doubled-quote escaping, row/field counting, typed integer field extraction), bringing live `std/` modules to 16; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end verification (`runtime_std_bytes_and_csv_end_to_end`).
- **MIR `Phi` Propagation & Stage-3 Parity (`izel_mir`, `izel_opt`, `compiler/izelc.iz`, `stage3_suite.sh`, `ci.yml`)**: Added `Phi`-aware constant and copy propagation in `izel_mir::optim` alongside a dedicated unreachable-block `Phi`-pruning `Dce` regression test in `izel_opt`; added Stage-3 `bytes_hex_val`, `bytes_eq_const_time`, and `csv_field_count` helpers; expanded `stage3_suite.sh` to **36/36 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `1058c110d743ab8555b4e58a78d4b029be255f158bc464f7ed37fcee1bbb9f11`.
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Added `std/bytes` and `std/csv` signatures to `BUILTIN_STD_SIGNATURES` and implemented cross-module `draw std/<mod>` go-to-definition and hover resolution in `izel_lsp`; hardened `tools/playground/wasm` with `usize::try_from` bounds guards in `Vec::get` and `Expr::Index` for `wasm32` safety plus call-site `i64` literal width preservation; embedded `std/bytes` and `std/csv` with 2 new runnable presets (`std_bytes`, `std_csv` — 11 presets total) and rebuilt `tools/playground/pkg/` on `v0.18.0`.

## [0.17.0] - 2026-12-16

### Added
- **Runtime-Backed Standard Library (`std/time.iz`, `std/rand.iz`, `std/json.iz`, `izel_codegen`, `izel_std`, `izel_driver`)**: Added `izel_time_now_secs`, `izel_time_mono_ms`, `izel_time_mono_us`, `izel_time_sleep_ms`, `izel_rand_seed`, and `izel_rand_next` (portable lock-free `AtomicU64` xorshift64*) runtime intrinsics and JIT/AOT mappings; shipped live `std/time.iz`, `std/rand.iz`, and pure-Izel RFC 8259 `std/json.iz` (with 64-level recursion guard), bringing live `std/` modules to 14; expanded `izel_std` catalog/surface tests and added live `izelc --run` end-to-end tests (`runtime_std_time_rand_and_json_end_to_end`).
- **LSP & WASM Playground (`izel_lsp`, `tools/playground/`)**: Implemented `textDocument/signatureHelp` with nested-call and string-literal active-parameter tracking plus local `forge` fallback; consolidated all live `std/*` signatures (including `std/time`, `std/rand`, `std/json`) into `BUILTIN_STD_SIGNATURES` and surfaced them in `textDocument/completion`; embedded pure-Izel `std/str`, `std/path`, `std/hash`, and `std/json` into the WASM playground runtime with 3 new runnable presets (`std_path`, `std_hash`, `std_json`) and rebuilt `tools/playground/pkg/` on `v0.17.0`.

## [0.16.0] - 2026-12-16

### Added
- **Runtime-Backed Standard Library (`std/env.iz`, `std/path.iz`, `std/hash.iz`, `std/collections.iz`, `izel_std`, `izel_lsp`)**: Added thread-safe `izel_env_*` C-ABI runtime intrinsics and JIT mappings; shipped live `std/env.iz`, `std/path.iz` (Unix + Windows drive root handling), and `std/hash.iz` (FNV-1a 32-bit, DJB2, SDBM, `hash_i32`, `hash_combine`, `hash_str_nonneg`), bringing live `std/` modules to 11; added hashed string-key `IntMap` helpers (`map_put_str`, `map_contains_str`, `map_get_str_or`, `map_remove_str`) in `std/collections.iz`; expanded `izel_std` catalog/surface tests and `izel_lsp` hover signatures across all new modules, plus live `izelc --run` end-to-end tests.
- **Compiler Depth & Stage-3 Parity (`izel_parser`, `izel_opt`, `izel_mir`, `compiler/izelc.iz`, `stage3_suite.sh`)**: Fixed bare void `give` parsing with newline-aware trivia and statement/declaration boundary recovery; expanded `AlgebraicSimplifyPass` with integer-gated bitwise/self/shift/div/rem identities and `ConstFold` with integer-guarded bitwise `!` and boolean `==`/`!=`; added Stage-3 `fnv1a_32_str`, `djb2_str`, `hash_combine`, `path_basename_offset`, `path_ext_offset`, and `env_has` builtins; expanded `stage3_suite.sh` to **30/30 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `87cccb3ecc9616168b4686fdb6381cbfc1360b7e5d4509385301e3d9db38276e`.
- **WASM Playground (`tools/playground/pkg/`)**: Rebuilt tracked browser WASM bundle on `v0.16.0` with the bare void `give` parser fix and verified `run_playground`, `inspect_ast`, and `repl_eval` in Node.js.

## [0.15.1] - 2026-12-15

### Fixed
- **Frontend & AST Lowering (`izel_lexer`, `izel_parser`, `izel_ast_lower`)**: Set `empty_int: true` for digitless `0x`/`0b`/`0o` prefixes; added `generic_arg_depth` `>>` splitting for nested generics (`Vec<Vec<i32>>`); supported qualified type paths (`std::Vec<T>`), whitespace before `<`, interior whitespace in `pkg(...)`, lossless CST trivia preservation without stealing `-> void !io` effect annotations, and `ensure_progress` in bridge blocks; prevented trivia tokens from clobbering `UnaryExpr` ops; preserved field identifier spans on shorthand struct patterns; bounds-checked `children.first()` in `CallExpr`/`MemberExpr`/`StructLiteral`; fixed `desugar_coalesce` `None` arm to `Pattern::Variant`; fixed `elaboration.rs` dual derivation (`self.field.encode()` and preserved `shape`).
- **Name Resolution, Type Checker & Borrow Checker (`izel_resolve`, `izel_typeck`, `izel_hir`, `izel_borrow`)**: Recorded `def_ids` in `resolve_impl_block` and resolved parameter type annotations in `resolve_param`; fixed `EffectSet::has_effect` and `unify_effects` so `Pure` cannot imply arbitrary effects while pure calls unify cleanly inside effectful forges; assigned distinct `DefId`s + `adt_names` for `Shape`/`Dual`/`Scroll`; emitted error diagnostics on coherence/orphan, comparison, and unary mismatches; allowed `Pointer` ↔ `nil`; extended `method_target_name`, `verify_bound`, and scheme traversal (`Slice`/`Witness`); prevented double-borrowing pointer receivers in HIR; enforced intra-block borrow ordering, cleared `ref_sources` on `Call` overwrites, and fixed same-block `ZoneExit` false positives.
- **MIR Lowering, Optimizer, Codegen & Driver (`izel_mir`, `izel_codegen`, `izel_driver`)**: Guarded `Gvn` against self-referential insertions and `&mut`-aliased calls; excluded `&mut`-aliased locals from `Licm`; stopped lowering statements into already-terminated MIR blocks; verified single-use in `PipelineFusion`; guarded `Tco` (exact self-callee + `Phi` check) and `Inline::run_changed` (`Phi` check); added `f32`/`f64` width coercion on `Assign`/`Return`, IEEE-754 `FloatPredicate::UNE` for float `!=`, real JIT/AOT zone runtime wiring, Unix `-lm` linking, and temporary `.o` cleanup on link failures.
- **Standard Library, Tooling, Playground & Release (`std/`, `izel_pm`, `izel_lsp`, `tools/playground/`, `tools/bootstrap/`, `.github/workflows/release.yml`, `README.md`)**: Added `i32` byte-size overflow and `nil` guards across `std/collections.iz`, documented UTF-8 assumptions in `std/str.iz` and `vec_is_empty` in `std/README.md`; rebuilt tracked `tools/playground/pkg/` WASM bundle exporting `inspect_ast` with `try/catch` UI handling; rewrote `izel_pm` lockfile integrity verification for structured `[[package]]`/FNV-1a checksums/`[workspace]` roots; scoped `izel_lsp` stdlib hover fallback to `definitions.is_empty()`; updated `stage3_suite.sh` (`27/27` + `i64_bswap` in `t27`), Windows `release.yml` (`LICENSE` + `$ErrorActionPreference = "Stop"` + `publish-release` timeout), and `README.md` (22-crate table + `3,105` compiler lines).

## [0.15.0] - 2026-12-14

### Added
- **Standard Library (`std/collections.iz`, `std/str.iz`, `izel_std`)**: Added live runtime-backed `std/collections.iz` (`Vec` with zone-arena allocation + open-addressing linear-probing `IntMap`, bringing live `std/` modules to 8) and extended `std/str.iz` with `index_of`, `count_byte`, `is_ascii_whitespace`, `trim_start_offset`, `trim_end_offset`, and `utf8_char_count`.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`, `stage3_suite.sh`)**: Added Stage-3 runtime `str_contains`, `str_index_of`, `str_utf8_len`, `vec_new`/`vec_len`/`vec_push`/`vec_get`/`vec_pop`/`vec_free`, `i64_bswap`/`i64_rotl`/`i64_rotr`, and zero-allocation tagged sum-type `tag_pack`/`tag_of`/`tag_payload` intrinsics; expanded Stage-3 suite to **27/27 PASS** with verified Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `ea31cbaf9be3b823711b763a000effbfa65f918339824d790444a0aa6c6e6d71`.
- **Developer Experience (`izel_lsp`, `izel_pm`, WASM Playground)**: Added `#[wasm_bindgen] inspect_ast()` + **Inspect AST** button in the browser playground, `std/collections` & `std/str` hover signatures in `izel_lsp`, and `Izel.lock` integrity verification in `izel_pm`.

### Changed
- **CI & Hygiene**: Hardened `.github/workflows/release.yml` and `nightly.yml` with `DEBIAN_FRONTEND=noninteractive --no-install-recommends` LLVM 17 installs and explicit job timeouts; aligned `README.md` coverage badge with the 95% CI floor (98%+ measured LCOV); removed unused optional `serde` dependency from `izel_session`.

## [0.14.1] - 2026-12-14

### Fixed
- **Parser (`izel_parser`)**: Consume leading trivia right after opening `<` / `[` in `parse_generic_args` (removing the redundant `eat_trivia()` in `parse_generic_params`), so generic type arguments with leading whitespace such as `Foo< &T, *T, ?T >` parse via `parse_type()`.
- **MIR Optimizer (`izel_mir`)**: Guard `Tco::run_for_name` against rewriting functions containing `Instruction::ZoneEnter`, matching MIR lowering safety.
- **CI (`.github/workflows/ci.yml`)**: Replace the contradictory PR-only 95%/100% coverage cliff with a consistent 95% workspace line coverage floor on both PRs and `main`, reuse `check_coverage.lcov` for Codecov upload without running `cargo llvm-cov` twice, and use noninteractive `--no-install-recommends` LLVM 17 installs without the redundant `clang` meta-package to eliminate 40-minute apt stalls.
- **WASM Playground Lockfile**: Synced `tools/playground/wasm/Cargo.lock` workspace package entries to `0.14.1`.

## [0.14.0] - 2026-12-14

### Fixed
- **Frontend & AST Lowering (`izel_parser`, `izel_ast_lower`)**: Wrapped LHS pattern nodes on `Bar | Pipe` or-patterns, consumed trivia after `!` in `parse_effects` and `<`/`[` in `parse_generic_args`, added recursion depth guard in `parse_given_expr`, flattened nested `Pattern::Or`, added radix-aware `0x`/`0b`/`0o` integer pattern parsing, enforced `MAX_LOWER_DEPTH` across `lower_item`/`lower_type`/`lower_pattern`/`substitute_expr`, handled `Expr::Loop` substitution, lowered `Char`/`Byte`/`ByteStr` primaries, and accepted `SliceType`/`PointerType`/`OptionalType`/`Ident`/`PathExpr` in `lower_alias` and `SliceType` in `lower_param`.
- **Name Resolution & HIR (`izel_resolve`, `izel_hir`, `izel_mir`)**: Resolved `let` RHS before defining shadowed bindings (`let x = x + 1`), recursively bound pattern identifiers in `let`/`BranchExpr`/`EachExpr`, used `resolve_node` in `resolve_named_decl`/`resolve_bind_expr`/`resolve_zone_expr`, recorded full declaration spans in `def_ids` for `ShapeDecl`/`ScrollDecl`, and added `HirStmt::AssignTarget` so non-`Ident` field assignments lower to `izel_rt_shape_set`.
- **Type Checker & Borrow Checker (`izel_typeck`, `izel_borrow`)**: Switched `LivenessAnalysis::compute` to `BorrowChecker::block_successors`, handled `ZoneEnter` in `compute_definite_init`, checked CFG reachability on `ZoneExit`, tracked copied/moved reference aliases in `infer_borrow_regions`, rejected writes to actively borrowed locals, bounds-checked all `mir.locals.get` lookups, added `i8`/`i16`/`i128`/`u128` in `lower_ast_type` and `I128`/`U128` in `is_integer_prim`, allowed dereferencing `*~T`, deduplicated member-call receiver inference, and guarded `i128::MIN / -1` in `eval.rs`.
- **MIR Lowering & Optimizer (`izel_mir`, `izel_opt`)**: Typed TCO temporaries from parameter local types and `branch_target` from operand type, guarded TCO on arity/zones/checked `@ensures`, handled all signed/unsigned integer widths (`i8..i128`, `u8..u128`) in `ConstFold`, blocked loop-carried copy propagation in `Sroa`, and rewrote `Instruction::Phi` predecessor `BlockId`s when `Inline` merges blocks.
- **LLVM 17 Codegen (`izel_codegen`)**: Emitted all LLVM `Phi` nodes at basic-block entry before stores and wired incoming edges after all blocks are lowered, supported `PointerType` and `>64`-bit integer fields in shape get/set, returned heap-allocated `calloc(1, 1)` on `file_read` errors and NUL-terminated at `fread` count, removed unsound `noalias` return attribute on `zone_arena_alloc`, emitted non-variadic typed signatures for auto-declared functions, coerced `Call` return values to destination types, handled mixed `f32`/`f64` and pointer operands in `gen_bin_op_with_sign`, and matched JIT `_iz_main` ABI for `i1`/`i8`/`i16`/`i32`/`i64`/`i128`.
- **Stage-3 Self-Hosted Compiler & Query DB (`compiler/izelc.iz`, `izel_query`)**: Fixed missing-else double advance on trailing backslash escapes in `lex_into_arena` and `compile_module_to_ir`, added signed addition overflow check to Stage-3 `zone_alloc`, NUL-terminated Stage-3 `native_read_file` at `fread` count, refreshed `tools/bootstrap/bootstrap_sources.sha256` (**24/24 PASS**, Stage-3 == Stage-4 == Stage-5 bit-for-bit fixed-point SHA-256 `38788a76fe1e41202c8e2054df4938e737d17354659eb24889dd6a3111d1db60`), and restored `clear_dependencies_of(key)` on re-execution of previously computed queries in `izel_query`.

## [0.13.0] - 2026-12-14

### Fixed
- **Frontend & Name Resolution (`izel_parser`, `izel_ast_lower`, `izel_resolve`)**: Filtered empty/mismatched `SourceId` spans in `SyntaxNode::span`, added recursion depth guards on `parse_decl`/`parse_pattern`/`parse_type` and `izel_ast_lower` (`MAX_LOWER_DEPTH = 256`), preserved `eat_trivia` after delimiters, supported `Bar | Pipe` or-patterns, `&~self` receivers (`AmpersandTilde`), `-> T ! Effect` signatures, `Char`/`Byte`/`ByteStr` primaries, short-circuit `And`/`Or` in `eval.rs`, `Loop` substitution in lowering, `DefId(0)` sentinel avoidance, and `resolve_node` inside `impl`/`let`.
- **Type Checker & Borrow Checker (`izel_typeck`, `izel_borrow`)**: Eliminated exponential $O(2^n)$ call-depth re-inference via `apply_selected_call_with_tys`, emitted `E301`/`E302` diagnostics for `Given`/`While`/`Return` type mismatches, added `I8`/`I16`/`I128`/`U128` primitive handling, handled `ZoneEnter` in `compute_definite_init`, bounds-checked `mir.locals.get`, rejected `Copy` of mutably borrowed places, and included terminator successors in `LivenessAnalysis`.
- **MIR Lowering & Optimizer (`izel_mir`, `izel_opt`)**: Fixed `HirExpr::Each` loop variable binding and uninitialized `HirStmt::Let` registration; hardened `ConstFold` (`i64::MIN`/`i128::MIN` overflow & shift masking), `Dce`/`Licm` (`-1` divisor trap safety, sole outside preheader, `arg_count` in `outer_defs`), `Gvn` (destination type in `ValueKey`, skip mutable `Ref`), `Sroa` (skip mutated args, type matching, `Phi` rewriting), `Inline` (preserve `Assert`/`ZoneEnter`/`ZoneExit`/`StorageLive`/`StorageDead`, skip `Phi`), and `Tco` (prune stale CFG edges).
- **Stage-3 Self-Hosted Compiler, Stdlib & Samples (`compiler/izelc.iz`, `std/math.iz`, `std/bits.iz`, `sample_applications/`, `tools/bootstrap/`)**: Bounds-checked Stage-3 `arr_buf` (64), `arg_buf` (16), `param_buf` (16), token cap (130,000), and `emit_primary` recursion depth (64); fixed `lex_into_arena` trailing backslash OOB and `zone_alloc` OOM handling; removed dead `@.link_fmt`/`@system` globals and rejected leading-`-` paths in `native_link_ll`; guarded `INT64_MIN` in `i64_gcd`/`i64_lcm` and `INT32_MIN % -1` in `std/math::gcd`; fixed `std/bits::highest_bit` for negative integers, `040_astar_grid_pathfinder.iz` free target, and `stage3_suite.sh` temporary directory cleanup (**24/24 PASS**, Stage-3 == Stage-4 bit-for-bit fixed-point SHA-256 `b6dcfb610ea5a128bb211c48d94d120b85312577d175f9339b2dd0add64aa4e9`).
- **Driver, Query DB, Package Manager & Tooling (`izel_driver`, `izel_query`, `izel_pm`, `izel_fmt`, `izel_lsp`, `izel_doc`, `izel_lint`, `tools/playground/server.js`)**: Validated `izel_pm` project/bin/add/cache inputs and SemVer `0.0.x` caret/comments; cleared stale `izel_query` deps on re-execution with `catch_unwind` stack cleanup; suppressed `izelc fmt` banner, escaped JSON error control chars, validated `-O`, and avoided deleting `.o` outputs; fixed `izel_fmt` infix keyword spacing and trailing spaces; fixed `izel_lsp` UTF-16 positions, keyword rename checks, and file-watch buffer handling; improved `izel_doc` semantic HTML, `izel_lint` `Impl`/`Weave` traversal, and playground server URL decoding, path traversal check, and localhost default bind.

## [0.12.0] - 2026-12-14

### Fixed
- **Security & Crash Hardening (`izel_resolve`, `izel_parser`, `izel_codegen`, `compiler/izelc.iz`)**: Fixed circular `draw` import stack overflow, added parser recursion depth limits (`MAX_PARSER_RECURSION_DEPTH = 96`) with early-return guards, fixed `bool` `main` AOT segfault via zero-extension, replaced `system()` shell invocation in `native_link_ll` with `fork`+`execvp`+`waitpid` in both Stage-1 and Stage-3, added `ftell`/`malloc` null checks in file reading, bounded Stage-3 `zone_alloc` without invalidating cached pointers, and fixed Stage-3 `i64_pow` negative exponent handling (**24/24 PASS**, Stage-3 == Stage-4 == Stage-5 fixed-point SHA-256 `9b6055e7cff0a88a1b5b5b833bd5123cb4172dc460c23d16a9374618a4ed0b74`).
- **Standard Library (`std/bits`, `std/math`, `std/io`, `std/tui`)**: Added shift-index bounds (`0..32`) and `popcount` negative-integer / `next_power_of_two` overflow guards in `std/bits.iz`; fixed `INT_MIN` handling in `gcd`/`lcm` and negative exponents in `pow` in `std/math.iz`; aligned `print_int` (no trailing newline) vs `println_int` across Stage-1 and `std/io.iz`; fixed `i32` overflow in `tui_progress`.
- **MIR & Optimizer (`izel_mir`, `izel_opt`)**: Fixed `Given`/`Branch` value lowering, `While` short-circuit CFG edge attachment, `Return` TCO parallel parameter reassignment, `Tco`/`Inline`/`Sroa` 0-indexed parameter locals, `Dce`/`Licm` trapping `Div`/`Rem` safety, `ConstFold` bit-width wrapping, `IterFusePass` safety, and `PassManager` iteration cap.
- **LLVM Codegen (`izel_codegen`)**: Added integer width coercion on assignments/calls/binary ops, `sext` vs `zext` on `Return`, unsigned integer opcodes (`udiv`/`urem`/`lshr`/`ult`), float shape field bitcasting, `module.verify()` and `_iz_main` ABI dispatch in JIT, and bounds checks in `zone_arena_alloc` and `materialize_aot_shape_runtime`.
- **Frontend, Typeck & Borrow (`izel_lexer`, `izel_ast_lower`, `izel_typeck`, `izel_borrow`)**: Fixed `1.foo()` float lexing, hex/binary/octal/float literal lowering, `OptionalType` safe lowering, `?.` optional-chain `t` binding, `while` condition type checking, `contracts.rs` debug stdout removal, and `Return` operand initialization/liveness checks.
- **Driver, Query, PM & Tooling (`izel_driver`, `izel_query`, `izel_pm`, `izel_doc`, `izel_fmt`, `izel_lint`, `izel_lsp`)**: Enforced borrow-check bail before `--emit mir`, fixed `izel_query` cycle ordering, added `#` comments and `[[bin]]` parsing in `izel_pm`, HTML-escaped doc titles/bodies, expanded `izel_fmt` keyword spacing, attached `primary_label` spans in `izel_lint`, and enabled `TypeChecker::with_builtins()` in `izel_lsp`.


## [0.11.0] - 2026-12-14

### Added
- **Standard Library (`std/bits`)**: Added `bit_get`, `bit_set`, `bit_clear`, `bit_toggle`, `popcount`, `ctz`, `is_power_of_two`, `next_power_of_two`, and `highest_bit`, registered in `izel_std` with end-to-end CLI execution coverage.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`)**: Added `i64_popcount`, `i64_clz`, `i64_ctz`, and `i64_lcm` builtins with `t24` verification (**24/24 PASS**, Stage-3 == Stage-4 == Stage-5 fixed-point SHA-256 `2e2c0b791f2f485eb433332d8964877516a76845108eea4e9dd73b5f18c5fa22`).
- **MIR Optimizer (`izel_opt`)**: Added `AlgebraicSimplifyPass` (`algebraic_simplify`) to simplify algebraic identities and zero annihilators (`x + 0`, `x - 0`, `x * 1`, `x | 0`, `x ^ 0`, `x * 0`, `x & 0`) in `default_mir_pass_manager()`.
- **Static Linter (`izel_lint`)**: Added `BooleanComparisonLint` (`boolean_comparison`) to detect redundant `== true`, `== false`, `!= true`, and `!= false` comparisons.

### Fixed
- **MIR Unary Bitwise NOT (`izel_mir`)**: Preserve operand type when inferring `Rvalue::Unary(UnOp::Not, inner)` so integer bitwise NOT (`~x`) allocates an integer temporary instead of `i1`.

## [0.10.0] - 2026-12-14

### Added
- **Standard Library (`std/math`)**: Added `min`, `max`, `clamp`, `sign`, `is_even`, `is_odd`, `pow`, `gcd`, and `lcm` with end-to-end CLI execution coverage.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`)**: Added `i64_pow`, `i64_gcd`, and `f64_abs` builtins with `t23` verification (**23/23 PASS**, Stage-3 == Stage-4 == Stage-5 fixed-point SHA-256 `bd180f9c50677db5f1bc45bf3c82fd3315f0fb118db8ede3f7938eaabf82b61e`).
- **Documentation Generator (`izel_doc` & `izel_driver`)**: Wired `DocGenerator` into `izelc` via `--emit doc` (Markdown) and `--emit doc-html` (HTML) with CLI test coverage.
- **Static Linter & LSP (`izel_lint` & `izel_lsp`)**: Added `UnreachableAfterGiveLint` (`unreachable_after_give`) and surfaced `default_lint_manager()` warnings in `izel_lsp::Backend::build_diagnostics`.

## [0.9.0] - 2026-12-14

### Added
- **Standard Library (`std/str`)**: Runtime-backed string utility module (`len`, `byte_at`, `is_empty`, `eq`, `starts_with`, `ends_with`, `contains`) registered in `izel_std` with end-to-end CLI execution coverage.
- **Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`)**: Added `str_starts_with`, `str_ends_with`, and `i64_clamp` builtins with `t22` verification (**22/22 PASS**, Stage-3 == Stage-4 == Stage-5 fixed-point SHA-256 `1ac56ee44a8ebdb2035b180ae7f8e91fb1f762a014f8938db227328011cb815b`).
- **Incremental Query Engine (`izel_query`)**: Added tracked `Database::fetch`, memoized `tokens`, `cst`, and `hir` queries in `izel_driver`, and `--emit query-stats` telemetry output.
- **Static Linter (`izel_lint`)**: Added `SelfAssignLint` (`self_assign`) and wired `default_lint_manager()` into `izel_driver` via `--emit lint`.

### Fixed
- **Frontend Logical & Unary Operators**: Lex `&&` as `TokenKind::And` and `||` as `TokenKind::Or`, parse prefix `!` (`TokenKind::Bang`) as `UnaryExpr`, lower it to `ast::UnaryOp::Not`, and type it as `Bool` in `izel_hir`.

## [0.8.0] - 2026-12-14

### Added
- **Incremental Query Caching (`izel_query`, `izel_driver`)**:
  - Wired `izel_query::Database` into `izel_driver`'s main compilation pipeline to memoize primary source loading, AST lowering, and `draw` module ASTs across `izel_typeck` and `izel_hir` without duplicate lowering.
- **Self-Hosting Compiler (`compiler/izelc.iz`)**:
  - Added inline `print()`, `print_int()`, `print_f64()`, `str_concat()`, `i64_abs()`, `i64_min()`, and `i64_max()` builtins in Stage-3 LLVM IR codegen and runtime preamble.
  - Verified exact bit-for-bit fixed-point parity (`stage3.ll == stage4.ll` SHA-256 `7b0b436054a356e3580392a7f82803a9bc1675ee1327960aff3c03592d0b1eea`) and expanded `tools/bootstrap/stage3_suite.sh` to **21/21 PASS** (`t20`, `t21`).
- **Standard Library & Sample Corpus (`izel_resolve`, `sample_applications/`)**:
  - Resolved `draw std/<mod>` via `IZEL_STD_PATH` and ancestor workspace root discovery (#64).
  - Rebuilt all 100 `sample_applications/` programs as verified, runnable Izel programs across 10 categories (#63).

## [0.7.0] - 2026-12-13

### Added
- **IEP-007 Cooperative Async Effect Scheduler & Structured Concurrency Zones (`izel_codegen`, `izel_typeck`)**:
  - Added deterministic thread-local `ZoneScheduler` C-ABI runtime (`izel_rt_zone_enter`, `izel_rt_zone_exit`, `izel_rt_tide_spawn`, `izel_rt_tide_yield`, `izel_rt_tide_join_all`, `izel_rt_zone_depth`) with FIFO cooperative scheduling and automatic child-task draining on lexical zone exit.
  - Registered `tide_spawn`, `tide_yield`, `tide_join_all`, and `zone_depth` builtins in `izel_typeck` and wired native LLVM JIT mappings in `izel_codegen`.
- **Self-Hosting Compiler (`compiler/izelc.iz`)**:
  - Added `flow forge` and `tide <expr>` cooperative async lowering in Stage-3 (`2,345` statements, exact fixed-point `stage3.ll == stage4.ll == stage5.ll` SHA-256 `45a4788e1e547d3e3369c08423e4941594eedeacd0ba5d1b1c53a3989ed37738`).
  - Expanded `tools/bootstrap/stage3_suite.sh` to **19/19 PASS** with `t19` (`IEP-007 flow forge + tide + structured zone`).

### Fixed
- **Core Compiler Deep Audit (PR #61)**:
  - Fixed `MirLowerer::lower_forge` to return implicit tail expressions (`body.expr`) for non-void forges instead of discarding them as `Return(None)`.
  - Marked zero-cost erased `Witness<T>` and `BuiltinWitness` proof tokens unconditionally copyable in `izel_borrow` and `izel_mir`.
  - Assigned distinct ADT `DefId`s per `shape` declaration, recorded lowered field types in `TypeChecker::shape_fields`, and resolved `shape` / `&shape` field member access in `izel_typeck`.

## [0.6.0] - 2026-12-13

### Added
- **Stage-3 100/100 Sample Corpus Parity (`compiler/izelc.iz`)**: Added lexical `zone <name> { ... }` scoped block lowering, `eprintln(...)` routing, and zero-cost `Witness::<T>::new()` proof erasure to the pure-Izel self-hosted compiler (**2,328 statements**, bit-for-bit `stage3.ll == stage4.ll == stage5.ll` SHA-256 `652346f75156db179333ea8321bb57e53e2b9faa36d8700c0beb6ef7a38d41df`). All **100 / 100** hand-crafted `sample_applications/*.iz` now compile and execute natively under `izelc_stage3` with zero Rust runtime.
- **Expanded Stage-3 CI Gate (`tools/bootstrap/stage3_suite.sh`, 18/18 PASS)**: Added end-to-end Stage-3 tests `t17` (zone blocks + `eprintln` + erased `Witness<T>`) and `t18` (direct Stage-3 compilation & verified execution of `sample_applications/100_release_health_command_center.iz`).
- **IEP-008 Deterministic Lockfile Integrity (`crates/izel_pm/src/resolve.rs`)**: Implemented `compute_package_checksum` (`fnv1a64:<16-hex>`) and `verify_lockfile_integrity` to detect missing packages, version drift, and tampered lockfile checksums at 100.0% test coverage.
- **100 Hand-Crafted Sample Applications & Repo-Wide Audit (PR #58, PR #59)**: Replaced all 100 sample applications with individually authored, domain-authentic Izel programs, rebuilt `sample_applications/README.md`, `CAPABILITY_MATRIX.md`, and `TUTORIAL.md`, and expanded `registry/index/packages.json`.

## [0.5.1] - 2026-12-13

### Added
- **64-bit Decimal, Hex (`0x`), Binary (`0b`), and Underscore Literals in Stage-3 (`compiler/izelc.iz`, 2,807 lines)**: Wide (10+ digit) decimal literals up to `i64::MAX` (`9_223_372_036_854_775_807`) are pre-emitted as `@.i64.<pos + str_base>` LLVM constants (folded to immediates under `-O3`), eliminating 32-bit truncation across both Stage-2 and Stage-3/4/5 (**2,252 statements**, bit-for-bit fixed-point SHA-256 `f543fdf4b78fe101571c647e0740a042dd422667b2cb427cac9153876fca8e4a`).
- **Continuous Stage-3 CI Gate (`self-host-stage3`)**: Added a dedicated job in `.github/workflows/ci.yml` that verifies `bootstrap_sources.sha256`, runs the full Stage-1 → Stage-5 fixed-point bootstrap, and executes the expanded **16/16** Stage-3 end-to-end verification suite (`tools/bootstrap/stage3_suite.sh`).

### Fixed
- **SIMD `simd_f64_conv1d4` scalar tail loop**: Fixed missing scalar tail loop for `n % 4` trailing taps in `crates/izel_codegen/src/lib.rs`, backed by a live LLVM JIT execution test (`test_simd_f64_dot_and_conv1d4_exact_tail_execution`) while maintaining **28,087 / 28,087 (100.00%)** LCOV line coverage.
- **Stage-3 compiler edge cases**: Aligned operator precedence with Stage-1 `izel_parser` (`|` < `^` < `&` < `<< >>` < `+ -` < `* / %` and `||` < `&&`), added recursive `else given` ladder support, extended field assignment to chained `.field[idx]` mutations (`=`, `+=`, `-=`, `*=`), and tolerated optional `mut` after `let` alongside `let ~x`.

## [0.5.0] - 2026-12-12

### Added
- **Complete Stage-3 Self-Hosted Compiler (`compiler/izelc.iz`, 2,384 lines)**: Expanded pure-Izel self-hosting to **1,918 statements** with bit-for-bit fixed-point convergence (`stage3.ll == stage4.ll == stage5.ll`, SHA-256 `500a06d77b2dfcaf38aa779e2aef69f156604127abffcbe22d36d6033ccc6859`), adding a collision-free 32-slot `shape` field table, chained `.field` reads & mutable `.field` assignment (`=`, `+=`, `-=`, `*=`), `[e0, e1, ...]` array literals with chained `[idx]` reads/mutation, short-circuit `&&`/`||`, `for i in start..end` / `..=` loops with `%for.step` `continue` dispatch, multi-arm `match` dispatch with `_` wildcard, unary `!`/`~`/`-expr`, `str_eq`, `mem_zero`, and the 10/10 native Stage-3 verification suite (`tools/bootstrap/stage3_suite.sh`).
- **4×YMM SIMD & Allocator Optimizations**: Added `std/mem::zero_alloc` (`mem_calloc`), LLVM `noalias` return attributes on `mem_alloc`/`mem_calloc`/`zone_arena_alloc`, and 4×YMM vector-accumulator intrinsics `std/math::simd_dot_f64` and `std/math::simd_conv1d4_f64` (with scalar tail loops for arbitrary lengths).

### Fixed
- Removed redundant `#[no_mangle]` attributes on JIT-only runtime helpers in `izel_codegen` to eliminate cross-crate `llvm-cov` symbol collisions and preserve exact 100.00% LCOV line coverage across workspace version bumps.
- Fixed Windows release builds in `.github/workflows/release.yml` by installing the prebuilt `vovkos/llvm-package-windows` LLVM 17.0.6 MSVC (`msvcrt`) dev package and selecting `inkwell` `target-x86` / `Target::initialize_native` on Windows.

## [0.4.1] - 2026-12-12

### Added
- Added bitwise operators (`&`, `|`, `^`, `<<`, `>>`), `break`/`continue` loop control, and `-m ... -o <bin>` direct native ELF linking to Stage-3 `compiler/izelc.iz` (1,309 statements bit-for-bit fixed point).

## [0.4.0] - 2026-12-12

### Added
- **Stage-3 Fixed-Point Self-Hosting (`compiler/izelc.iz`)**: Achieved bit-for-bit identical Stage-3 == Stage-4 LLVM IR self-compilation (`9fdb2b78fb65d56c6db9b103c26456a09f9a52472052a60cbaba027c3bedfd41` across 1,522 lines / 1,176 statements), with overflow-free 25-bit polynomial hashing (`% 33554432`), escape-aware string literals (`\n`, `\t`, `\r`, `\"`, `\\`), `shape` literals & `.field` access, standalone call statements, `given ... else`, bitwise/shift operators (`&`, `|`, `^`, `<<`, `>>`), multi-function recursion, and a complete 15-builtin LLVM IR runtime preamble.
- **Direct Native Binary Linking (`native_link_ll`)**: Added libc-backed `native_link_ll(ll_path, bin_path)` intrinsic in `izel_codegen` and `std/io.iz`, enabling one-command native ELF output directly from the self-hosted compiler CLI (`izelc_stage3 <in.iz> <out.ll> <out_bin>`).
- **10-Domain Live Benchmark Suite**: Expanded `benchmarks/run_benchmarks.py` with `collatz_100k` and `stage2_selfhost_compile`, achieving **9/10 #1 Fastest** against C (`clang 17 -O3`), Rust (`1.100 -O3`), and Python 3.11 (including 42.3× vs C / 100.0× vs Rust on Zone Arenas and 8.3× vs Clang / 23.2× vs Rustc on compiler front-end IR emission).
- **Automated Stage-3 -> Stage-4 Bootstrap Verification**: Updated `tools/bootstrap/self_host_bootstrap.sh` and `tools/bootstrap/bootstrap_sources.sha256` to verify Stage-3 == Stage-4 fixed-point SHA-256 convergence end-to-end.
- Added an in-browser WebAssembly Izel AST interpreter (`run_playground`) in `tools/playground/wasm` and rebuilt the WASM bundle so the GitHub Pages playground compiles and executes all presets directly in the browser.
- Added `izel version` / `izel --version` / `izel -V` support in `izel_pm`.
- Published the **Izel Technical Monograph** (PDF & DOCX) with verified compiler metrics and primary academic references on GitHub Pages.
- Added active-section scroll-spy highlighting to The Izel Book and Normative Specification navigation rails on GitHub Pages.

### Fixed
- Fixed `NodeKind::GivenExpr` AST lowering in `izel_ast_lower` so `given ... { ... } else { ... }` preserves both `then_block` and `else_block` without overwriting `then_block`, backed by integration regression tests and branchless x86_64 `cmove` codegen verification.
- Set explicit binary name `izelc` in `izel_session` so `izelc --version` prints `izelc 0.4.0` instead of `izel_session`.

## [0.3.0] - 2026-12-12

### Added
- Added runtime heap-backed `shape` allocation and field access (`izel_rt_shape_alloc`, `izel_rt_shape_set`, `izel_rt_shape_get`), `izel_rt_vec_get`, `izel_rt_map_get`, `izel_rt_map_len`, and `HashMap` storage in `izel_codegen` and `izel_hir`.
- Migrated Stage-2 self-hosting compiler sources (`compiler/izelc.iz`, `compiler/lexer.iz`, `compiler/parser.iz`) to runnable Izel syntax and updated `tools/bootstrap/bootstrap_sources.sha256`.
- Published the static WASM playground to the `gh-pages` branch and documented the live GitHub Pages URL in `README.md`.

### Changed
- Hardened `tools/playground/main.js` `/api/run` fallback to validate `response.ok` and JSON `content-type` headers before parsing, eliminating HTML error parse exceptions on static hosts.

## [0.2.0] - 2026-12-11

### Added
- Achieved 100/100 `sample_applications/*.iz` runtime execution parity via `izelc --run`.
- Added runtime C-ABI collection and iterator intrinsics in `izel_codegen` (`izel_rt_vec_new`, `izel_rt_vec_push`, `izel_rt_vec_len`, `izel_rt_map_new`, `izel_rt_map_insert`, `izel_rt_iter_next`, `izel_rt_iter_take`, `izel_rt_iter_fold`).
- Added non-member-access `impl` (`weave`) method lowering in `izel_hir` and shape/witness constructor zero-initialization and `ptr_to_int` call argument coercion in `izel_codegen`.
- Added 4 runnable example presets (`Hello World`, `Collections`, `Proof Witness`, `Fibonacci`), a Reset button, Izel branding, and static WASM fallback messaging to `tools/playground/`.

### Changed
- Updated `tools/bootstrap/self_host_bootstrap.sh` to auto-source `tools/ci/with_llvm_env.sh` when `LLVM_SYS_170_PREFIX` is unset and run a stage-1 JIT smoke check alongside the prototype self-host compiler check.
- Updated `tools/playground/server.js` to use prebuilt `target/release/izelc` or `target/debug/izelc` binaries before falling back to `cargo run`.

## [0.1.0] - 2026-12-11

### Added
- Added `examples/showcase_pipeline.iz` (end-to-end runnable showcase) and `examples/README.md` indexing all 26 examples.
- Added compiler pipeline and CLI showcase visuals under `docs/assets/` embedded in `README.md`.
- Expanded book chapters under `docs/book/` with complete introductory coverage.
- Expanded normative and compatibility content under `docs/spec/`.
- Added concrete compile-pass/compile-fail fixtures replacing empty keep-files.
- Added broader `izel_pm` parser and CLI branch coverage tests.
- Added LLVM codegen support for MIR string constants and string primitive lowering.
- Added runtime intrinsics for string printing (`io_print_str`) and integer to string conversion (`i32_to_str`).
- Added runtime string ownership cleanup intrinsic (`str_free`) and std helper wiring (`free_str`).
- Added codegen regression tests for string escape decoding and `str_free` intrinsic coverage.
- Added stderr-backed runtime intrinsic for string error printing (`io_eprint_str`) used by `eprintln`.
- Added dedicated runtime IO integration snapshots for stdout/stderr stream separation in `izel_driver` tests.
- Added `sample_applications/` with 100 numbered practical Izel app examples (`001`-`100`) and tutorial docs.
- Added runtime `std/tui` and declaration `library/std/tui` surfaces for terminal dashboard-style application output.
- Added runtime `std/io` intrinsics for stdin and files: `io_read_stdin`, `io_read_file`, `io_write_file`.
- Added runtime IO integration coverage for file write/read roundtrip behavior in `izel_driver` tests.
- Added runtime `std/io` file utility intrinsics: `io_append_file`, `io_remove_file`, `io_file_exists`, and `io_list_dir`.
- Added runtime `std/io` numeric stdin parsing intrinsics: `io_read_stdin_int` and `io_read_stdin_float`.
- Added runtime IO integration coverage for append/exists/remove/listing and numeric stdin parsing paths.
- Added runtime `std/io` status intrinsic `io_last_status` and boolean helper intrinsic `io_file_exists_bool`.
- Added explicit runtime IO missing-path and invalid numeric parse integration snapshots.
- Added runtime `std/io` error-kind intrinsic `io_last_error_kind` with normalized status categories.
- Added runtime `std/io` structured listing and binary-safe hex intrinsics: `io_list_dir_structured`, `io_read_file_bytes_hex`, and `io_write_file_bytes_hex`.
- Added runtime IO integration snapshots for try helpers, normalized error kinds, structured listings, bytes-hex IO, stress append workloads, and cross-platform path separators.
- Added compile-pass std IO fixtures for status helpers and try helper surfaces.
- Added parser/runtime regressions covering plain assignment statements and `while` loop execution for both `i = ...` and `~i = ...` update styles.

### Changed
- Fixed `izel_parser` trivia handling after `{` in empty braced declarations (`bridge`, `shape`, `impl`, `scroll`, `ward`, `dual`, `weave`, `branch`) so following declarations are preserved.
- Fixed `izel_typeck` cascade `!` / `or "context"` inference to unwrap `Type::Cascade` / `Type::Optional` without unifying the context string with the success type.
- Fixed `izel_codegen` JIT and optimization handling (`zone::allocator` lowering, unresolved external symbol guard in `run_jit()`, and `Terminator::Return` LLVM type normalization preventing `-O1`..`-O3` `SIGSEGV`).
- Updated `izel_pm` (`izel new`) binary template `src/main.iz` to `give 0;` for clean exit code `0`.
- Updated outdated examples (`examples/cascade_errors.iz`, `examples/shape.iz`, `examples/traits_test.iz`) and reconciled `docs/po_checklist.md` and `docs/tests_checklist.md` to 100.00% workspace line coverage.
- Replaced transitional dual round-trip test body generation with an empty, valid body.
- Type checker now records inferred expression types in `expr_types`.
- MIR codegen now emits LLVM phi handling instead of no-op fallback behavior.
- Updated runtime `std/io` to expose string-first `println` and integer helper `println_int`.
- Playground runtime/docs now reflect end-to-end support for string literal `println` execution.
- Runtime string literal lowering now decodes escape sequences (for example `\n`, `\t`, `\xNN`, `\u{...}`).
- Expanded `library/std/io` declarations to better match executable runtime std io APIs.
- Expanded executable/declaration std IO surfaces with `read_stdin()`, `read_file(path)`, and `write_file(path, content)`.
- Expanded executable/declaration std IO surfaces with `append_file(path, content)`, `remove_file(path)`, `file_exists(path)`, `list_dir(path)`, `read_stdin_int()`, and `read_stdin_float()`.
- Expanded executable/declaration std IO and fs surfaces with status-first `try_*` helpers, structured directory listing helpers, and bytes-hex file helpers.
- Runtime IO execution now uses native Rust helper symbols for dynamic stdin/file reads and directory listing (no shell command composition).
- Runtime documentation now includes a `std/io` cookbook covering status-first flows and binary-safe hex roundtrips.
- MIR let-lowering now infers local types from initializer expressions when metadata is missing, preventing unsafe str temporary lowering.
- Mixed int/float binop lowering now promotes integers to `f64` for arithmetic/comparison compatibility.
- Parser condition parsing now preserves full `given`/`while` boolean expressions while correctly respecting following blocks.
- AST and MIR lowering now preserve control-flow nodes (`while`, `loop`, `each`) for ongoing runtime support expansion.
- Parser/AST/HIR/MIR lowering now supports explicit assignment statements (`name = expr`) in block bodies.
- Resolver now treats `~name = expr` as a re-assignment when `name` is already bound in scope instead of always creating a new symbol.
- MIR temporary locals now infer rvalue types so boolean conditions store/load with correct widths during control-flow lowering.
- Restored `sample_applications/001_budget_forecast_calculator.iz` to loop-based forecasting logic after fixing runtime `while` execution.
- Documentation now reflects current optimizer reality (`izel_opt` pass scaffolding vs implemented `izel_mir` DCE) and clarifies current runtime control-flow coverage.

