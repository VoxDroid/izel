#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use izel_fmt::format_source;
use izel_lexer::{Lexer, Token, TokenKind};
use izel_typeck::type_system::{BuiltinWitness, Effect, EffectSet, PrimType, Type};
use tower_lsp::jsonrpc::{Error, Result};
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Function,
    Type,
    Module,
    Variable,
    Macro,
    Alias,
}

fn decl_kind_to_symbol_kind(kind: Option<DeclKind>) -> SymbolKind {
    match kind {
        Some(DeclKind::Function) | Some(DeclKind::Macro) => SymbolKind::FUNCTION,
        Some(DeclKind::Type) => SymbolKind::STRUCT,
        Some(DeclKind::Module) => SymbolKind::MODULE,
        Some(DeclKind::Variable) | None => SymbolKind::VARIABLE,
        Some(DeclKind::Alias) => SymbolKind::TYPE_PARAMETER,
    }
}

#[derive(Debug, Clone)]
struct SymbolOccurrence {
    name: String,
    span: izel_span::Span,
    resolved_def: Option<izel_resolve::DefId>,
    range: Range,
    is_definition: bool,
    decl_kind: Option<DeclKind>,
    type_info: Option<String>,
}

#[derive(Debug, Clone)]
struct DocumentAnalysis {
    uri: Url,
    symbols: Vec<SymbolOccurrence>,
}

const BUILTIN_STD_SIGNATURES: &[(&str, &str)] = &[
    // std/str (v0.114.0 everyday string-returning intrinsics & helpers)
    ("slice", "forge slice(s: str, start: int, end: int) -> str (std/str)"),
    ("concat", "forge concat(a: str, b: str) -> str (std/str)"),
    ("trim", "forge trim(s: str) -> str (std/str)"),
    ("replace", "forge replace(s: str, from: str, to: str) -> str (std/str)"),
    ("to_lower", "forge to_lower(s: str) -> str (std/str)"),
    ("to_upper", "forge to_upper(s: str) -> str (std/str)"),
    ("str_free", "forge str_free(s: str) (std/str)"),
    ("last_index_of", "forge last_index_of(s: str, needle: str) -> int (std/str)"),
    ("count_substr", "forge count_substr(s: str, needle: str) -> int (std/str)"),
    ("strip_prefix_offset", "forge strip_prefix_offset(s: str, prefix: str) -> int (std/str)"),
    ("strip_suffix_len", "forge strip_suffix_len(s: str, suffix: str) -> int (std/str)"),
    // std/path (v0.114.0 string-returning path helpers)
    ("path_join", "forge path_join(a: str, b: str) -> str (std/path)"),
    ("path_basename", "forge path_basename(p: str) -> str (std/path)"),
    ("path_dirname", "forge path_dirname(p: str) -> str (std/path)"),
    ("path_ext", "forge path_ext(p: str) -> str (std/path)"),
    ("path_stem", "forge path_stem(p: str) -> str (std/path)"),
    ("path_free_str", "forge path_free_str(s: str) (std/path)"),
    // std/fs & std/env & std/collections (v0.114.0)
    ("fs_line_count", "forge fs_line_count(path: str) -> int (std/fs)"),
    ("env_get_or", "forge env_get_or(name: str, fallback: str) -> str (std/env)"),
    ("strmap_cap", "forge strmap_cap(m: ptr) -> int (std/collections)"),
    // std/collections
    (
        "vec_new",
        "forge vec_new(cap: int) -> ptr (std/collections)",
    ),
    (
        "vec_new_in_zone",
        "forge vec_new_in_zone(arena: ptr, cap: int) -> ptr (std/collections)",
    ),
    ("vec_len", "forge vec_len(v: ptr) -> int (std/collections)"),
    (
        "vec_reserve",
        "forge vec_reserve(v: ptr, new_cap: int) -> ptr (std/collections)",
    ),
    (
        "vec_push_grow",
        "forge vec_push_grow(v: ptr, val: int) -> ptr (std/collections)",
    ),
    (
        "strmap_new",
        "forge strmap_new(cap: int) -> ptr (std/collections)",
    ),
    (
        "strmap_put",
        "forge strmap_put(m: ptr, key: str, val: int) -> bool (std/collections)",
    ),
    (
        "strmap_get_or",
        "forge strmap_get_or(m: ptr, key: str, default_val: int) -> int (std/collections)",
    ),
    (
        "strmap_contains",
        "forge strmap_contains(m: ptr, key: str) -> bool (std/collections)",
    ),
    (
        "strmap_remove",
        "forge strmap_remove(m: ptr, key: str) -> bool (std/collections)",
    ),
    (
        "strmap_len",
        "forge strmap_len(m: ptr) -> int (std/collections)",
    ),
    (
        "strmap_free",
        "forge strmap_free(m: ptr) -> void (std/collections)",
    ),
    ("vec_cap", "forge vec_cap(v: ptr) -> int (std/collections)"),
    (
        "vec_is_empty",
        "forge vec_is_empty(v: ptr) -> bool (std/collections)",
    ),
    (
        "vec_push",
        "forge vec_push(v: ptr, val: int) -> bool (std/collections)",
    ),
    (
        "vec_get",
        "forge vec_get(v: ptr, idx: int) -> int (std/collections)",
    ),
    (
        "vec_set",
        "forge vec_set(v: ptr, idx: int, val: int) -> bool (std/collections)",
    ),
    ("vec_pop", "forge vec_pop(v: ptr) -> int (std/collections)"),
    ("vec_clear", "forge vec_clear(v: ptr) (std/collections)"),
    ("vec_free", "forge vec_free(v: ptr) (std/collections)"),
    (
        "map_new",
        "forge map_new(cap: int) -> ptr (std/collections)",
    ),
    ("map_len", "forge map_len(m: ptr) -> int (std/collections)"),
    ("map_cap", "forge map_cap(m: ptr) -> int (std/collections)"),
    (
        "map_put",
        "forge map_put(m: ptr, key: int, val: int) -> bool (std/collections)",
    ),
    (
        "map_get_or",
        "forge map_get_or(m: ptr, key: int, default_val: int) -> int (std/collections)",
    ),
    (
        "map_contains",
        "forge map_contains(m: ptr, key: int) -> bool (std/collections)",
    ),
    (
        "map_remove",
        "forge map_remove(m: ptr, key: int) -> bool (std/collections)",
    ),
    ("map_free", "forge map_free(m: ptr) (std/collections)"),
    (
        "map_put_str",
        "forge map_put_str(m: ptr, key: str, val: int) -> bool (std/collections)",
    ),
    (
        "map_contains_str",
        "forge map_contains_str(m: ptr, key: str) -> bool (std/collections)",
    ),
    (
        "map_get_str_or",
        "forge map_get_str_or(m: ptr, key: str, default_val: int) -> int (std/collections)",
    ),
    (
        "map_remove_str",
        "forge map_remove_str(m: ptr, key: str) -> bool (std/collections)",
    ),
    // std/str
    ("len", "forge len(s: str) -> int (std/str)"),
    (
        "byte_at",
        "forge byte_at(s: str, idx: int) -> int (std/str)",
    ),
    ("is_empty", "forge is_empty(s: str) -> bool (std/str)"),
    ("eq", "forge eq(a: str, b: str) -> bool (std/str)"),
    (
        "starts_with",
        "forge starts_with(s: str, prefix: str) -> bool (std/str)",
    ),
    (
        "ends_with",
        "forge ends_with(s: str, suffix: str) -> bool (std/str)",
    ),
    (
        "contains",
        "forge contains(s: str, needle: str) -> bool (std/str)",
    ),
    (
        "index_of",
        "forge index_of(s: str, needle: str) -> int (std/str)",
    ),
    (
        "count_byte",
        "forge count_byte(s: str, target: int) -> int (std/str)",
    ),
    (
        "is_ascii_whitespace",
        "forge is_ascii_whitespace(b: int) -> bool (std/str)",
    ),
    (
        "trim_start_offset",
        "forge trim_start_offset(s: str) -> int (std/str)",
    ),
    (
        "trim_end_offset",
        "forge trim_end_offset(s: str) -> int (std/str)",
    ),
    (
        "utf8_char_count",
        "forge utf8_char_count(s: str) -> int (std/str)",
    ),
    // std/env
    ("env_free_str", "forge env_free_str(s: str) (std/env)"),
    ("env_get", "forge env_get(name: str) -> str (std/env)"),
    ("env_has", "forge env_has(name: str) -> int (std/env)"),
    (
        "env_has_bool",
        "forge env_has_bool(name: str) -> bool (std/env)",
    ),
    (
        "env_set",
        "forge env_set(name: str, value: str) -> int (std/env)",
    ),
    (
        "env_set_ok",
        "forge env_set_ok(name: str, value: str) -> bool (std/env)",
    ),
    ("env_unset", "forge env_unset(name: str) -> int (std/env)"),
    (
        "env_unset_ok",
        "forge env_unset_ok(name: str) -> bool (std/env)",
    ),
    ("env_cwd", "forge env_cwd() -> str (std/env)"),
    ("env_temp_dir", "forge env_temp_dir() -> str (std/env)"),
    ("env_argc", "forge env_argc() -> int (std/env)"),
    ("env_argv", "forge env_argv(idx: int) -> str (std/env)"),
    // std/path
    (
        "path_is_sep",
        "forge path_is_sep(b: int) -> bool (std/path)",
    ),
    (
        "path_is_abs",
        "forge path_is_abs(p: str) -> bool (std/path)",
    ),
    (
        "path_is_rel",
        "forge path_is_rel(p: str) -> bool (std/path)",
    ),
    (
        "path_trimmed_len",
        "forge path_trimmed_len(p: str) -> int (std/path)",
    ),
    (
        "path_basename_offset",
        "forge path_basename_offset(p: str) -> int (std/path)",
    ),
    (
        "path_dirname_len",
        "forge path_dirname_len(p: str) -> int (std/path)",
    ),
    (
        "path_ext_offset",
        "forge path_ext_offset(p: str) -> int (std/path)",
    ),
    (
        "path_has_ext",
        "forge path_has_ext(p: str) -> bool (std/path)",
    ),
    (
        "path_stem_len",
        "forge path_stem_len(p: str) -> int (std/path)",
    ),
    (
        "path_is_hidden",
        "forge path_is_hidden(p: str) -> bool (std/path)",
    ),
    ("path_depth", "forge path_depth(p: str) -> int (std/path)"),
    // std/hash
    ("fnv1a_32_init", "forge fnv1a_32_init() -> int (std/hash)"),
    (
        "fnv1a_32_step",
        "forge fnv1a_32_step(h: int, byte: int) -> int (std/hash)",
    ),
    (
        "fnv1a_32_str",
        "forge fnv1a_32_str(s: str) -> int (std/hash)",
    ),
    ("djb2_str", "forge djb2_str(s: str) -> int (std/hash)"),
    ("sdbm_str", "forge sdbm_str(s: str) -> int (std/hash)"),
    ("hash_i32", "forge hash_i32(x: int) -> int (std/hash)"),
    (
        "hash_combine",
        "forge hash_combine(seed: int, val: int) -> int (std/hash)",
    ),
    (
        "hash_str_nonneg",
        "forge hash_str_nonneg(s: str) -> int (std/hash)",
    ),
    // std/time
    ("time_now_secs", "forge time_now_secs() -> i64 (std/time)"),
    ("time_mono_ms", "forge time_mono_ms() -> i64 (std/time)"),
    ("time_mono_us", "forge time_mono_us() -> i64 (std/time)"),
    (
        "time_sleep_ms",
        "forge time_sleep_ms(ms: i64) -> int (std/time)",
    ),
    (
        "time_elapsed_ms",
        "forge time_elapsed_ms(start_ms: i64) -> i64 (std/time)",
    ),
    (
        "time_elapsed_us",
        "forge time_elapsed_us(start_us: i64) -> i64 (std/time)",
    ),
    (
        "time_sleep_ok",
        "forge time_sleep_ok(ms: i64) -> bool (std/time)",
    ),
    (
        "time_secs_to_ms",
        "forge time_secs_to_ms(secs: i64) -> i64 (std/time)",
    ),
    (
        "time_ms_to_us",
        "forge time_ms_to_us(ms: i64) -> i64 (std/time)",
    ),
    // std/rand
    ("rand_seed", "forge rand_seed(seed: i64) -> int (std/rand)"),
    ("rand_next", "forge rand_next() -> i64 (std/rand)"),
    (
        "rand_seed_ok",
        "forge rand_seed_ok(seed: i64) -> bool (std/rand)",
    ),
    (
        "rand_next_nonneg",
        "forge rand_next_nonneg() -> i64 (std/rand)",
    ),
    (
        "rand_range",
        "forge rand_range(min_inclusive: i64, max_exclusive: i64) -> i64 (std/rand)",
    ),
    ("rand_bool", "forge rand_bool() -> bool (std/rand)"),
    (
        "lcg32_next",
        "forge lcg32_next(state: int) -> int (std/rand)",
    ),
    (
        "xorshift32_next",
        "forge xorshift32_next(state: int) -> int (std/rand)",
    ),
    // std/json
    (
        "json_is_valid",
        "forge json_is_valid(s: str) -> bool (std/json)",
    ),
    (
        "json_find_key_value",
        "forge json_find_key_value(s: str, key: str) -> int (std/json)",
    ),
    (
        "json_has_key",
        "forge json_has_key(s: str, key: str) -> bool (std/json)",
    ),
    (
        "json_get_int_or",
        "forge json_get_int_or(s: str, key: str, default_val: int) -> int (std/json)",
    ),
    (
        "json_get_bool_or",
        "forge json_get_bool_or(s: str, key: str, default_val: bool) -> bool (std/json)",
    ),
    (
        "json_get_str_offset",
        "forge json_get_str_offset(s: str, key: str) -> int (std/json)",
    ),
    (
        "json_get_str_len",
        "forge json_get_str_len(s: str, key: str) -> int (std/json)",
    ),
    (
        "json_array_len",
        "forge json_array_len(s: str) -> int (std/json)",
    ),
    (
        "json_object_len",
        "forge json_object_len(s: str) -> int (std/json)",
    ),
    (
        "json_get_str_or",
        "forge json_get_str_or(s: str, key: str, default_val: str) -> str (std/json)",
    ),
    (
        "json_escape",
        "forge json_escape(s: str) -> str (std/json)",
    ),
    (
        "json_quote",
        "forge json_quote(s: str) -> str (std/json)",
    ),
    (
        "json_kv_str",
        "forge json_kv_str(key: str, val: str) -> str (std/json)",
    ),
    (
        "json_kv_int",
        "forge json_kv_int(key: str, val: int) -> str (std/json)",
    ),
    (
        "json_kv_bool",
        "forge json_kv_bool(key: str, val: bool) -> str (std/json)",
    ),
    (
        "json_obj_wrap",
        "forge json_obj_wrap(inner: str) -> str (std/json)",
    ),
    (
        "json_arr_wrap",
        "forge json_arr_wrap(inner: str) -> str (std/json)",
    ),
    (
        "http_body",
        "forge http_body(resp: str) -> str (std/http)",
    ),
    (
        "http_status_text",
        "forge http_status_text(code: int) -> str (std/http)",
    ),
    (
        "http_json_response",
        "forge http_json_response(stream: int, status_code: int, json_body: str) -> int (std/http)",
    ),
    (
        "http_query_pair",
        "forge http_query_pair(key: str, val: str) -> str (std/http)",
    ),
    // std/csv (v0.116.0 everyday builders & string extraction)
    (
        "csv_field_get_str",
        "forge csv_field_get_str(s: str, row_idx: int, col_idx: int) -> str (std/csv)",
    ),
    (
        "csv_field_get_str_or",
        "forge csv_field_get_str_or(s: str, row_idx: int, col_idx: int, fallback: str) -> str (std/csv)",
    ),
    (
        "csv_escape_field",
        "forge csv_escape_field(field: str) -> str (std/csv)",
    ),
    (
        "csv_join_row2",
        "forge csv_join_row2(a: str, b: str) -> str (std/csv)",
    ),
    (
        "csv_join_row3",
        "forge csv_join_row3(a: str, b: str, c: str) -> str (std/csv)",
    ),
    (
        "csv_has_header",
        "forge csv_has_header(s: str, expected: str) -> bool (std/csv)",
    ),
    // std/args (v0.116.0 everyday CLI parsing)
    (
        "args_has_any_flag",
        "forge args_has_any_flag(short: str, long: str) -> bool (std/args)",
    ),
    (
        "args_flag_value",
        "forge args_flag_value(flag: str, fallback: str) -> str (std/args)",
    ),
    (
        "args_flag_int_or",
        "forge args_flag_int_or(flag: str, fallback: int) -> int (std/args)",
    ),
    (
        "args_positional_get",
        "forge args_positional_get(index: int, fallback: str) -> str (std/args)",
    ),
    // std/env (v0.116.0 typed config helpers)
    (
        "env_get_int_or",
        "forge env_get_int_or(name: str, fallback: int) -> int (std/env)",
    ),
    (
        "env_get_bool_or",
        "forge env_get_bool_or(name: str, fallback: bool) -> bool (std/env)",
    ),
    // std/time (v0.116.0 duration & deadline helpers)
    (
        "time_ms_to_secs",
        "forge time_ms_to_secs(ms: i64) -> i64 (std/time)",
    ),
    (
        "time_us_to_ms",
        "forge time_us_to_ms(us: i64) -> i64 (std/time)",
    ),
    (
        "time_mins_to_secs",
        "forge time_mins_to_secs(mins: i64) -> i64 (std/time)",
    ),
    (
        "time_hours_to_secs",
        "forge time_hours_to_secs(hours: i64) -> i64 (std/time)",
    ),
    (
        "time_days_to_secs",
        "forge time_days_to_secs(days: i64) -> i64 (std/time)",
    ),
    (
        "time_deadline_expired",
        "forge time_deadline_expired(deadline_ms: i64) -> bool (std/time)",
    ),
    // std/mem (64-bit i64 & pointer helpers)
    ("read_i64", "forge read_i64(p: ptr, idx: int) -> i64 (std/mem)"),
    ("write_i64", "forge write_i64(p: ptr, idx: int, val: i64) (std/mem)"),
    ("read_ptr", "forge read_ptr(p: ptr, idx: int) -> ptr (std/mem)"),
    ("write_ptr", "forge write_ptr(p: ptr, idx: int, val: ptr) (std/mem)"),
    ("ptr_to_int", "forge ptr_to_int(p: ptr) -> i64 (std/mem)"),
    ("int_to_ptr", "forge int_to_ptr(addr: i64) -> ptr (std/mem)"),
    // std/str (zone-scoped string builders)
    ("str_zone_copy", "forge str_zone_copy(arena: ptr, s: str) -> ptr (std/str)"),
    ("str_zone_concat", "forge str_zone_concat(arena: ptr, a: str, b: str) -> ptr (std/str)"),
    // std/ui (native UI geometry, color, grid layout, hit-testing & OS windowing constants)
    ("ui_rgb", "forge ui_rgb(r: int, g: int, b: int) -> int (std/ui)"),
    ("ui_rgba", "forge ui_rgba(r: int, g: int, b: int, a: int) -> int (std/ui)"),
    ("ui_color_r", "forge ui_color_r(c: int) -> int (std/ui)"),
    ("ui_color_g", "forge ui_color_g(c: int) -> int (std/ui)"),
    ("ui_color_b", "forge ui_color_b(c: int) -> int (std/ui)"),
    ("ui_color_a", "forge ui_color_a(c: int) -> int (std/ui)"),
    ("ui_clamp_i32", "forge ui_clamp_i32(v: int, lo: int, hi: int) -> int (std/ui)"),
    ("ui_center_offset", "forge ui_center_offset(container_size: int, item_size: int) -> int (std/ui)"),
    ("ui_rect_contains", "forge ui_rect_contains(rx: int, ry: int, rw: int, rh: int, px: int, py: int) -> bool (std/ui)"),
    ("ui_rect_intersects", "forge ui_rect_intersects(ax: int, ay: int, aw: int, ah: int, bx: int, by: int, bw: int, bh: int) -> bool (std/ui)"),
    ("ui_grid_cell_w", "forge ui_grid_cell_w(total_w: int, cols: int, gap: int, pad: int) -> int (std/ui)"),
    ("ui_grid_cell_h", "forge ui_grid_cell_h(total_h: int, rows: int, gap: int, pad: int) -> int (std/ui)"),
    ("ui_grid_x", "forge ui_grid_x(origin_x: int, col: int, cell_w: int, gap: int, pad: int) -> int (std/ui)"),
    ("ui_grid_y", "forge ui_grid_y(origin_y: int, row: int, cell_h: int, gap: int, pad: int) -> int (std/ui)"),
    ("ui_hit_test_grid", "forge ui_hit_test_grid(origin_x: int, origin_y: int, cols: int, rows: int, cell_w: int, cell_h: int, gap: int, pad: int, px: int, py: int) -> int (std/ui)"),
    ("ui_window_open", "forge ui_window_open(title: str, width: int, height: int) -> int (std/ui)"),
    ("ui_window_clear", "forge ui_window_clear(win: int, color_xrgb: int) -> int (std/ui)"),
    ("ui_window_fill_rect", "forge ui_window_fill_rect(win: int, x: int, y: int, w: int, h: int, color_xrgb: int) -> int (std/ui)"),
    ("ui_window_draw_text", "forge ui_window_draw_text(win: int, x: int, y: int, text: str, color_xrgb: int) -> int (std/ui)"),
    ("ui_window_present", "forge ui_window_present(win: int) -> int (std/ui)"),
    ("ui_window_push_event", "forge ui_window_push_event(win: int, kind: int, a: int, b: int) -> int (std/ui)"),
    ("ui_window_poll_event", "forge ui_window_poll_event(win: int) -> i64 (std/ui)"),
    ("ui_window_get_pixel", "forge ui_window_get_pixel(win: int, x: int, y: int) -> int (std/ui)"),
    ("ui_window_close", "forge ui_window_close(win: int) -> int (std/ui)"),
    ("ui_win_event_kind", "forge ui_win_event_kind(ev: i64) -> int (std/ui)"),
    ("ui_win_event_x", "forge ui_win_event_x(ev: i64) -> int (std/ui)"),
    ("ui_win_event_y", "forge ui_win_event_y(ev: i64) -> int (std/ui)"),
    ("https_request", "forge https_request(method: str, url: str, body: str, content_type: str, timeout_ms: int) -> str (std/http)"),
    ("https_get", "forge https_get(url: str) -> str (std/http)"),
    ("https_post_json", "forge https_post_json(url: str, json_body: str) -> str (std/http)"),
    ("http_get_url", "forge http_get_url(url: str) -> str (std/http)"),
    ("fs_read_text", "forge fs_read_text(path: str) -> str (std/fs)"),
    ("fs_write_text", "forge fs_write_text(path: str, content: str) -> bool (std/fs)"),
    ("fs_append_text", "forge fs_append_text(path: str, content: str) -> bool (std/fs)"),
    ("json_get_str", "forge json_get_str(s: str, key: str) -> str (std/json)"),
    ("json_get_int", "forge json_get_int(s: str, key: str) -> int (std/json)"),
    ("json_obj_join", "forge json_obj_join(a: str, b: str) -> str (std/json)"),
    ("str_join2", "forge str_join2(a: str, sep: str, b: str) -> str (std/str)"),
    ("str_repeat", "forge str_repeat(s: str, count: int) -> str (std/str)"),
    ("ui_event_is_click", "forge ui_event_is_click(kind: int) -> bool (std/ui)"),
    ("ui_event_is_key", "forge ui_event_is_key(kind: int) -> bool (std/ui)"),
    ("ui_event_is_close", "forge ui_event_is_close(kind: int) -> bool (std/ui)"),
    ("ui_event_is_resize", "forge ui_event_is_resize(kind: int) -> bool (std/ui)"),
    ("ui_ws_overlapped_window", "forge ui_ws_overlapped_window() -> int (std/ui)"),
    ("ui_ws_visible", "forge ui_ws_visible() -> int (std/ui)"),
    ("ui_ws_child", "forge ui_ws_child() -> int (std/ui)"),
    ("ui_wm_destroy", "forge ui_wm_destroy() -> int (std/ui)"),
    ("ui_wm_paint", "forge ui_wm_paint() -> int (std/ui)"),
    ("ui_wm_close", "forge ui_wm_close() -> int (std/ui)"),
    ("ui_wm_keydown", "forge ui_wm_keydown() -> int (std/ui)"),
    ("ui_wm_command", "forge ui_wm_command() -> int (std/ui)"),
    ("ui_rect_area", "forge ui_rect_area(rw: int, rh: int) -> int (std/ui)"),
    ("ui_inset_x", "forge ui_inset_x(rx: int, pad: int) -> int (std/ui)"),
    ("ui_inset_y", "forge ui_inset_y(ry: int, pad: int) -> int (std/ui)"),
    ("ui_inset_w", "forge ui_inset_w(rw: int, pad: int) -> int (std/ui)"),
    ("ui_inset_h", "forge ui_inset_h(rh: int, pad: int) -> int (std/ui)"),
    ("ui_clamp_rect_x", "forge ui_clamp_rect_x(x: int, item_w: int, bounds_w: int) -> int (std/ui)"),
    ("ui_clamp_rect_y", "forge ui_clamp_rect_y(y: int, item_h: int, bounds_h: int) -> int (std/ui)"),
    ("ui_rgb_lerp", "forge ui_rgb_lerp(c0: int, c1: int, t255: int) -> int (std/ui)"),
    ("ui_rgb_darken", "forge ui_rgb_darken(c: int, amount255: int) -> int (std/ui)"),
    ("ui_rgb_lighten", "forge ui_rgb_lighten(c: int, amount255: int) -> int (std/ui)"),
    ("ui_rgb_luminance", "forge ui_rgb_luminance(c: int) -> int (std/ui)"),
    ("ui_theme_bg", "forge ui_theme_bg(dark: bool) -> int (std/ui)"),
    ("ui_theme_surface", "forge ui_theme_surface(dark: bool) -> int (std/ui)"),
    ("ui_theme_fg", "forge ui_theme_fg(dark: bool) -> int (std/ui)"),
    ("ui_theme_accent", "forge ui_theme_accent(dark: bool) -> int (std/ui)"),
    ("ui_theme_border", "forge ui_theme_border(dark: bool) -> int (std/ui)"),
    ("ui_hstack_x", "forge ui_hstack_x(origin_x: int, index: int, item_w: int, gap: int) -> int (std/ui)"),
    ("ui_vstack_y", "forge ui_vstack_y(origin_y: int, index: int, item_h: int, gap: int) -> int (std/ui)"),
    ("ui_flex_item_size", "forge ui_flex_item_size(total_space: int, fixed_space: int, gaps_total: int, weight: int, total_weight: int) -> int (std/ui)"),
    ("ui_focus_next", "forge ui_focus_next(current: int, count: int) -> int (std/ui)"),
    ("ui_focus_prev", "forge ui_focus_prev(current: int, count: int) -> int (std/ui)"),
    ("ui_scroll_clamp", "forge ui_scroll_clamp(offset: int, content_h: int, viewport_h: int) -> int (std/ui)"),
    ("ui_scroll_thumb_h", "forge ui_scroll_thumb_h(track_h: int, content_h: int, viewport_h: int, min_thumb: int) -> int (std/ui)"),
    ("ui_scroll_thumb_y", "forge ui_scroll_thumb_y(track_y: int, track_h: int, thumb_h: int, offset: int, content_h: int, viewport_h: int) -> int (std/ui)"),
    ("ui_slider_to_pos", "forge ui_slider_to_pos(val: int, min_val: int, max_val: int, track_x: int, track_w: int) -> int (std/ui)"),
    ("ui_pos_to_slider", "forge ui_pos_to_slider(px: int, track_x: int, track_w: int, min_val: int, max_val: int) -> int (std/ui)"),
    ("ui_toggle_bool", "forge ui_toggle_bool(state: bool) -> bool (std/ui)"),
    ("ui_event_pack", "forge ui_event_pack(kind: int, code: int) -> int (std/ui)"),
    ("ui_event_kind", "forge ui_event_kind(ev: int) -> int (std/ui)"),
    ("ui_event_code", "forge ui_event_code(ev: int) -> int (std/ui)"),
    ("ui_wm_size", "forge ui_wm_size() -> int (std/ui)"),
    ("ui_wm_char", "forge ui_wm_char() -> int (std/ui)"),
    ("ui_wm_mousemove", "forge ui_wm_mousemove() -> int (std/ui)"),
    ("ui_wm_lbuttondown", "forge ui_wm_lbuttondown() -> int (std/ui)"),
    ("ui_wm_lbuttonup", "forge ui_wm_lbuttonup() -> int (std/ui)"),
    ("ui_vk_backspace", "forge ui_vk_backspace() -> int (std/ui)"),
    ("ui_vk_tab", "forge ui_vk_tab() -> int (std/ui)"),
    ("ui_vk_enter", "forge ui_vk_enter() -> int (std/ui)"),
    ("ui_vk_escape", "forge ui_vk_escape() -> int (std/ui)"),
    ("ui_vk_space", "forge ui_vk_space() -> int (std/ui)"),
    ("ui_x11_key_press", "forge ui_x11_key_press() -> int (std/ui)"),
    ("ui_x11_button_press", "forge ui_x11_button_press() -> int (std/ui)"),
    ("ui_x11_expose", "forge ui_x11_expose() -> int (std/ui)"),
    ("ui_x11_configure_notify", "forge ui_x11_configure_notify() -> int (std/ui)"),
    // std/log
    ("log_level_trace", "forge log_level_trace() -> int (std/log)"),
    ("log_level_debug", "forge log_level_debug() -> int (std/log)"),
    ("log_level_info", "forge log_level_info() -> int (std/log)"),
    ("log_level_warn", "forge log_level_warn() -> int (std/log)"),
    ("log_level_error", "forge log_level_error() -> int (std/log)"),
    ("log_level_fatal", "forge log_level_fatal() -> int (std/log)"),
    ("log_should_emit", "forge log_should_emit(level: int, min_level: int) -> bool (std/log)"),
    ("log_level_name", "forge log_level_name(level: int) -> str (std/log)"),
    ("log_emit", "forge log_emit(level: int, min_level: int, msg: str) -> bool (std/log)"),
    ("log_trace", "forge log_trace(min_level: int, msg: str) -> bool (std/log)"),
    ("log_debug", "forge log_debug(min_level: int, msg: str) -> bool (std/log)"),
    ("log_info", "forge log_info(min_level: int, msg: str) -> bool (std/log)"),
    ("log_warn", "forge log_warn(min_level: int, msg: str) -> bool (std/log)"),
    ("log_error", "forge log_error(min_level: int, msg: str) -> bool (std/log)"),
    ("log_kv", "forge log_kv(level: int, min_level: int, msg: str, key: str, val: str) -> bool (std/log)"),
    ("log_kv_int", "forge log_kv_int(level: int, min_level: int, msg: str, key: str, val: int) -> bool (std/log)"),
    // std/ini
    ("ini_is_valid", "forge ini_is_valid(doc: str) -> bool (std/ini)"),
    ("ini_section_count", "forge ini_section_count(doc: str) -> int (std/ini)"),
    ("ini_key_count", "forge ini_key_count(doc: str) -> int (std/ini)"),
    ("ini_has_section", "forge ini_has_section(doc: str, section: str) -> bool (std/ini)"),
    ("ini_has_key", "forge ini_has_key(doc: str, section: str, key: str) -> bool (std/ini)"),
    ("ini_find_value_offset", "forge ini_find_value_offset(doc: str, section: str, key: str) -> int (std/ini)"),
    ("ini_find_value_len", "forge ini_find_value_len(doc: str, section: str, key: str) -> int (std/ini)"),
    ("ini_get_int_or", "forge ini_get_int_or(doc: str, section: str, key: str, fallback: int) -> int (std/ini)"),
    ("ini_get_bool_or", "forge ini_get_bool_or(doc: str, section: str, key: str, fallback: bool) -> bool (std/ini)"),
    // std/yaml
    ("yaml_is_valid", "forge yaml_is_valid(doc: str) -> bool (std/yaml)"),
    ("yaml_indent_of", "forge yaml_indent_of(doc: str, line_start: int) -> int (std/yaml)"),
    ("yaml_is_seq_line", "forge yaml_is_seq_line(doc: str, line_start: int) -> bool (std/yaml)"),
    ("yaml_is_mapping_line", "forge yaml_is_mapping_line(doc: str, line_start: int) -> bool (std/yaml)"),
    ("yaml_key_count", "forge yaml_key_count(doc: str) -> int (std/yaml)"),
    ("yaml_seq_count", "forge yaml_seq_count(doc: str) -> int (std/yaml)"),
    ("yaml_has_key", "forge yaml_has_key(doc: str, key: str) -> bool (std/yaml)"),
    ("yaml_find_value_offset", "forge yaml_find_value_offset(doc: str, key: str) -> int (std/yaml)"),
    ("yaml_find_value_len", "forge yaml_find_value_len(doc: str, key: str) -> int (std/yaml)"),
    ("yaml_get_int_or", "forge yaml_get_int_or(doc: str, key: str, fallback: int) -> int (std/yaml)"),
    ("yaml_get_bool_or", "forge yaml_get_bool_or(doc: str, key: str, fallback: bool) -> bool (std/yaml)"),
    // std/xml
    ("xml_is_well_formed_tags", "forge xml_is_well_formed_tags(doc: str) -> bool (std/xml)"),
    ("xml_tag_count", "forge xml_tag_count(doc: str) -> int (std/xml)"),
    ("xml_find_tag_offset", "forge xml_find_tag_offset(doc: str, tag: str) -> int (std/xml)"),
    ("xml_has_tag", "forge xml_has_tag(doc: str, tag: str) -> bool (std/xml)"),
    ("xml_inner_text_offset", "forge xml_inner_text_offset(doc: str, tag: str) -> int (std/xml)"),
    ("xml_inner_text_len", "forge xml_inner_text_len(doc: str, tag: str) -> int (std/xml)"),
    ("xml_attr_offset", "forge xml_attr_offset(doc: str, tag: str, attr: str) -> int (std/xml)"),
    ("xml_attr_len", "forge xml_attr_len(doc: str, tag: str, attr: str) -> int (std/xml)"),
    ("xml_needs_escape", "forge xml_needs_escape(b: int) -> bool (std/xml)"),
    // std/compress
    ("rle_encoded_size", "forge rle_encoded_size(src: ptr, len: int) -> int (std/compress)"),
    ("rle_encode", "forge rle_encode(src: ptr, len: int, dst: ptr, dst_cap: int) -> int (std/compress)"),
    ("rle_decode", "forge rle_decode(src: ptr, len: int, dst: ptr, dst_cap: int) -> int (std/compress)"),
    ("compress_ratio_pct", "forge compress_ratio_pct(original_len: int, compressed_len: int) -> int (std/compress)"),
    ("compress_match_len", "forge compress_match_len(buf: ptr, a: int, b: int, max_len: int) -> int (std/compress)"),
    ("compress_adler32_buf", "forge compress_adler32_buf(buf: ptr, len: int) -> int (std/compress)"),
    // std/stats
    ("stats_sum_f64", "forge stats_sum_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_mean_f64", "forge stats_mean_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_min_f64", "forge stats_min_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_max_f64", "forge stats_max_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_range_f64", "forge stats_range_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_variance_f64", "forge stats_variance_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_stddev_f64", "forge stats_stddev_f64(xs: *u8, n: int) -> f64 (std/stats)"),
    ("stats_zscore", "forge stats_zscore(val: f64, mean: f64, stddev: f64) -> f64 (std/stats)"),
    ("stats_cov_f64", "forge stats_cov_f64(xs: *u8, ys: *u8, n: int) -> f64 (std/stats)"),
    ("stats_pearson_f64", "forge stats_pearson_f64(xs: *u8, ys: *u8, n: int) -> f64 (std/stats)"),
    ("stats_linreg_slope_f64", "forge stats_linreg_slope_f64(xs: *u8, ys: *u8, n: int) -> f64 (std/stats)"),
    ("stats_linreg_intercept_f64", "forge stats_linreg_intercept_f64(xs: *u8, ys: *u8, n: int) -> f64 (std/stats)"),
    ("stats_cosine_sim_f64", "forge stats_cosine_sim_f64(xs: *u8, ys: *u8, n: int) -> f64 (std/stats)"),
    // std/matrix
    ("vec2_dot", "forge vec2_dot(ax: f64, ay: f64, bx: f64, by: f64) -> f64 (std/matrix)"),
    ("vec2_len", "forge vec2_len(x: f64, y: f64) -> f64 (std/matrix)"),
    ("vec2_dist", "forge vec2_dist(ax: f64, ay: f64, bx: f64, by: f64) -> f64 (std/matrix)"),
    ("vec3_dot", "forge vec3_dot(ax: f64, ay: f64, az: f64, bx: f64, by: f64, bz: f64) -> f64 (std/matrix)"),
    ("vec3_len", "forge vec3_len(x: f64, y: f64, z: f64) -> f64 (std/matrix)"),
    ("vec3_cross_x", "forge vec3_cross_x(ay: f64, az: f64, by: f64, bz: f64) -> f64 (std/matrix)"),
    ("vec3_cross_y", "forge vec3_cross_y(ax: f64, az: f64, bx: f64, bz: f64) -> f64 (std/matrix)"),
    ("vec3_cross_z", "forge vec3_cross_z(ax: f64, ay: f64, bx: f64, by: f64) -> f64 (std/matrix)"),
    ("mat2_det", "forge mat2_det(a: f64, b: f64, c: f64, d: f64) -> f64 (std/matrix)"),
    ("mat2_trace", "forge mat2_trace(a: f64, d: f64) -> f64 (std/matrix)"),
    ("mat_idx", "forge mat_idx(row: int, col: int, cols: int) -> int (std/matrix)"),
    ("mat_identity_f64", "forge mat_identity_f64(out: *u8, n: int) (std/matrix)"),
    ("mat_transpose_f64", "forge mat_transpose_f64(src: *u8, dst: *u8, rows: int, cols: int) (std/matrix)"),
    ("mat_mul_f64", "forge mat_mul_f64(a: *u8, b: *u8, c: *u8, m: int, k: int, n: int) (std/matrix)"),
    ("mat_trace_f64", "forge mat_trace_f64(a: *u8, n: int) -> f64 (std/matrix)"),
    ("mat_frobenius_norm_f64", "forge mat_frobenius_norm_f64(a: *u8, rows: int, cols: int) -> f64 (std/matrix)"),
    // std/ui (native Win32/X11 & DPI helpers)
    ("ui_dpi_scale", "forge ui_dpi_scale(px: int, dpi: int) -> int (std/ui)"),
    ("ui_dpi_unscale", "forge ui_dpi_unscale(px: int, dpi: int) -> int (std/ui)"),
    ("ui_window_aspect_x1000", "forge ui_window_aspect_x1000(w: int, h: int) -> int (std/ui)"),
    ("ui_canvas_pack_xrgb", "forge ui_canvas_pack_xrgb(r: int, g: int, b: int) -> int (std/ui)"),
    ("ui_hit_button_grid", "forge ui_hit_button_grid(px: int, py: int, gx: int, gy: int, btn_w: int, btn_h: int, gap: int, cols: int, rows: int) -> int (std/ui)"),
    ("ui_x11_default_event_mask", "forge ui_x11_default_event_mask() -> int (std/ui)"),
    // std/sql
    ("sql_is_select", "forge sql_is_select(q: str) -> bool (std/sql)"),
    ("sql_is_insert", "forge sql_is_insert(q: str) -> bool (std/sql)"),
    ("sql_is_update", "forge sql_is_update(q: str) -> bool (std/sql)"),
    ("sql_is_delete", "forge sql_is_delete(q: str) -> bool (std/sql)"),
    ("sql_param_count", "forge sql_param_count(q: str) -> int (std/sql)"),
    ("sql_is_balanced", "forge sql_is_balanced(q: str) -> bool (std/sql)"),
    ("sql_has_where", "forge sql_has_where(q: str) -> bool (std/sql)"),
    ("sql_has_injection_risk", "forge sql_has_injection_risk(q: str) -> bool (std/sql)"),
    ("sql_ident_valid", "forge sql_ident_valid(ident: str) -> bool (std/sql)"),
    // std/image
    ("img_buf_size", "forge img_buf_size(w: int, h: int) -> int (std/image)"),
    ("img_set_rgba", "forge img_set_rgba(buf: ptr, w: int, h: int, x: int, y: int, r: int, g: int, b: int, a: int) -> bool (std/image)"),
    ("img_fill_rect", "forge img_fill_rect(buf: ptr, w: int, h: int, rx: int, ry: int, rw: int, rh: int, r: int, g: int, b: int, a: int) -> int (std/image)"),
    ("img_grayscale_luma", "forge img_grayscale_luma(r: int, g: int, b: int) -> int (std/image)"),
    ("img_blend_channel", "forge img_blend_channel(dst: int, src: int, alpha: int) -> int (std/image)"),
    ("img_invert_rgb", "forge img_invert_rgb(buf: ptr, w: int, h: int) -> int (std/image)"),
    ("img_bmp24_file_size", "forge img_bmp24_file_size(w: int, h: int) -> int (std/image)"),
    // std/audio
    ("audio_sample_count", "forge audio_sample_count(sample_rate: int, duration_ms: int, channels: int) -> int (std/audio)"),
    ("audio_wav_pcm16_file_size", "forge audio_wav_pcm16_file_size(sample_rate: int, duration_ms: int, channels: int) -> int (std/audio)"),
    ("audio_f64_to_i16", "forge audio_f64_to_i16(x: f64) -> int (std/audio)"),
    ("audio_square_wave", "forge audio_square_wave(phase: f64) -> f64 (std/audio)"),
    ("audio_rms_f64", "forge audio_rms_f64(buf: ptr, n: int) -> f64 (std/audio)"),
    ("audio_peak_f64", "forge audio_peak_f64(buf: ptr, n: int) -> f64 (std/audio)"),
    // std/archive
    ("tar_block_count", "forge tar_block_count(byte_len: int) -> int (std/archive)"),
    ("tar_header_checksum", "forge tar_header_checksum(hdr: ptr) -> int (std/archive)"),
    ("tar_is_ustar_magic", "forge tar_is_ustar_magic(hdr: ptr) -> bool (std/archive)"),
    ("zip_is_local_header", "forge zip_is_local_header(buf: ptr, len: int) -> bool (std/archive)"),
    ("archive_crc16_ccitt", "forge archive_crc16_ccitt(buf: ptr, len: int) -> int (std/archive)"),
    // std/graph
    ("graph_set_edge", "forge graph_set_edge(adj: ptr, n: int, u: int, v: int, weight: int) -> bool (std/graph)"),
    ("graph_has_edge", "forge graph_has_edge(adj: ptr, n: int, u: int, v: int) -> bool (std/graph)"),
    ("graph_out_degree", "forge graph_out_degree(adj: ptr, n: int, u: int) -> int (std/graph)"),
    ("graph_edge_count", "forge graph_edge_count(adj: ptr, n: int) -> int (std/graph)"),
    ("graph_bfs_distance", "forge graph_bfs_distance(adj: ptr, n: int, src: int, dst: int, dist: ptr, queue: ptr) -> int (std/graph)"),
    ("graph_bfs_reachable", "forge graph_bfs_reachable(adj: ptr, n: int, src: int, dst: int, dist: ptr, queue: ptr) -> bool (std/graph)"),
    // std/color
    ("color_rgb", "forge color_rgb(r: int, g: int, b: int) -> int (std/color)"),
    ("color_parse_hex6", "forge color_parse_hex6(s: str) -> int (std/color)"),
    ("color_luminance_x1000", "forge color_luminance_x1000(c: int) -> int (std/color)"),
    ("color_contrast_ratio_x100", "forge color_contrast_ratio_x100(fg: int, bg: int) -> int (std/color)"),
    ("color_wcag_aa", "forge color_wcag_aa(fg: int, bg: int) -> bool (std/color)"),
    ("color_wcag_aaa", "forge color_wcag_aaa(fg: int, bg: int) -> bool (std/color)"),
    ("color_mix", "forge color_mix(c1: int, c2: int, t_pct: int) -> int (std/color)"),
    // std/markdown
    ("md_heading_level", "forge md_heading_level(line: str) -> int (std/markdown)"),
    ("md_is_code_fence", "forge md_is_code_fence(line: str) -> bool (std/markdown)"),
    ("md_link_count", "forge md_link_count(doc: str) -> int (std/markdown)"),
    ("md_inline_code_count", "forge md_inline_code_count(doc: str) -> int (std/markdown)"),
    ("md_word_count", "forge md_word_count(doc: str) -> int (std/markdown)"),
    ("md_reading_time_secs", "forge md_reading_time_secs(doc: str) -> int (std/markdown)"),
    // std/bytes
    (
        "bytes_is_ascii_digit",
        "forge bytes_is_ascii_digit(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_upper",
        "forge bytes_is_ascii_upper(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_lower",
        "forge bytes_is_ascii_lower(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_alpha",
        "forge bytes_is_ascii_alpha(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_alnum",
        "forge bytes_is_ascii_alnum(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_hex",
        "forge bytes_is_ascii_hex(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_is_ascii_ws",
        "forge bytes_is_ascii_ws(b: int) -> bool (std/bytes)",
    ),
    (
        "bytes_to_ascii_lower",
        "forge bytes_to_ascii_lower(b: int) -> int (std/bytes)",
    ),
    (
        "bytes_to_ascii_upper",
        "forge bytes_to_ascii_upper(b: int) -> int (std/bytes)",
    ),
    (
        "bytes_hex_nibble_val",
        "forge bytes_hex_nibble_val(b: int) -> int (std/bytes)",
    ),
    (
        "bytes_hex_nibble_char",
        "forge bytes_hex_nibble_char(v: int) -> int (std/bytes)",
    ),
    (
        "bytes_hex_is_valid",
        "forge bytes_hex_is_valid(s: str) -> bool (std/bytes)",
    ),
    (
        "bytes_hex_decode_byte",
        "forge bytes_hex_decode_byte(s: str, byte_index: int) -> int (std/bytes)",
    ),
    (
        "bytes_eq_const_time",
        "forge bytes_eq_const_time(a: str, b: str) -> bool (std/bytes)",
    ),
    (
        "bytes_find_byte",
        "forge bytes_find_byte(s: str, target: int, start: int) -> int (std/bytes)",
    ),
    (
        "bytes_count_byte",
        "forge bytes_count_byte(s: str, target: int) -> int (std/bytes)",
    ),
    (
        "bytes_starts_with",
        "forge bytes_starts_with(s: str, prefix: str) -> bool (std/bytes)",
    ),
    (
        "bytes_ends_with",
        "forge bytes_ends_with(s: str, suffix: str) -> bool (std/bytes)",
    ),
    (
        "bytes_pack_u16_be",
        "forge bytes_pack_u16_be(b0: int, b1: int) -> int (std/bytes)",
    ),
    (
        "bytes_pack_u16_le",
        "forge bytes_pack_u16_le(b0: int, b1: int) -> int (std/bytes)",
    ),
    (
        "bytes_pack_u32_be",
        "forge bytes_pack_u32_be(b0: int, b1: int, b2: int, b3: int) -> int (std/bytes)",
    ),
    (
        "bytes_pack_u32_le",
        "forge bytes_pack_u32_le(b0: int, b1: int, b2: int, b3: int) -> int (std/bytes)",
    ),
    (
        "bytes_unpack_u16_hi",
        "forge bytes_unpack_u16_hi(v: int) -> int (std/bytes)",
    ),
    (
        "bytes_unpack_u16_lo",
        "forge bytes_unpack_u16_lo(v: int) -> int (std/bytes)",
    ),
    // std/csv
    (
        "csv_is_valid",
        "forge csv_is_valid(s: str) -> bool (std/csv)",
    ),
    (
        "csv_row_count",
        "forge csv_row_count(s: str) -> int (std/csv)",
    ),
    (
        "csv_field_count",
        "forge csv_field_count(s: str, row_idx: int) -> int (std/csv)",
    ),
    (
        "csv_field_is_quoted",
        "forge csv_field_is_quoted(s: str, row_idx: int, col_idx: int) -> bool (std/csv)",
    ),
    (
        "csv_field_offset",
        "forge csv_field_offset(s: str, row_idx: int, col_idx: int) -> int (std/csv)",
    ),
    (
        "csv_field_len",
        "forge csv_field_len(s: str, row_idx: int, col_idx: int) -> int (std/csv)",
    ),
    (
        "csv_field_get_int_or",
        "forge csv_field_get_int_or(s: str, row_idx: int, col_idx: int, fallback: int) -> int (std/csv)",
    ),
    // std/base64
    (
        "b64_char_val",
        "forge b64_char_val(c: int) -> int (std/base64)",
    ),
    (
        "b64_url_char_val",
        "forge b64_url_char_val(c: int) -> int (std/base64)",
    ),
    (
        "b64_is_std_char",
        "forge b64_is_std_char(c: int) -> bool (std/base64)",
    ),
    (
        "b64_is_url_char",
        "forge b64_is_url_char(c: int) -> bool (std/base64)",
    ),
    (
        "b64_encode_char",
        "forge b64_encode_char(v: int) -> int (std/base64)",
    ),
    (
        "b64_url_encode_char",
        "forge b64_url_encode_char(v: int) -> int (std/base64)",
    ),
    (
        "b64_encoded_len",
        "forge b64_encoded_len(raw_len: int) -> int (std/base64)",
    ),
    (
        "b64_is_valid",
        "forge b64_is_valid(s: str) -> bool (std/base64)",
    ),
    (
        "b64_decoded_len",
        "forge b64_decoded_len(s: str) -> int (std/base64)",
    ),
    (
        "b64_decode_byte_at",
        "forge b64_decode_byte_at(s: str, out_idx: int) -> int (std/base64)",
    ),
    // std/url
    (
        "url_is_unreserved",
        "forge url_is_unreserved(c: int) -> bool (std/url)",
    ),
    (
        "url_is_scheme_char",
        "forge url_is_scheme_char(c: int) -> bool (std/url)",
    ),
    (
        "url_pct_is_valid",
        "forge url_pct_is_valid(s: str) -> bool (std/url)",
    ),
    (
        "url_pct_decoded_len",
        "forge url_pct_decoded_len(s: str) -> int (std/url)",
    ),
    (
        "url_pct_decode_byte_at",
        "forge url_pct_decode_byte_at(s: str, out_idx: int) -> int (std/url)",
    ),
    (
        "url_scheme_len",
        "forge url_scheme_len(s: str) -> int (std/url)",
    ),
    (
        "url_has_authority",
        "forge url_has_authority(s: str) -> bool (std/url)",
    ),
    (
        "url_host_offset",
        "forge url_host_offset(s: str) -> int (std/url)",
    ),
    (
        "url_host_len",
        "forge url_host_len(s: str) -> int (std/url)",
    ),
    (
        "url_port",
        "forge url_port(s: str) -> int (std/url)",
    ),
    (
        "url_path_offset",
        "forge url_path_offset(s: str) -> int (std/url)",
    ),
    (
        "url_query_offset",
        "forge url_query_offset(s: str) -> int (std/url)",
    ),
    (
        "url_fragment_offset",
        "forge url_fragment_offset(s: str) -> int (std/url)",
    ),
    (
        "semver_is_valid",
        "forge semver_is_valid(s: str) -> bool (std/semver)",
    ),
    (
        "semver_major",
        "forge semver_major(s: str) -> int (std/semver)",
    ),
    (
        "semver_minor",
        "forge semver_minor(s: str) -> int (std/semver)",
    ),
    (
        "semver_patch",
        "forge semver_patch(s: str) -> int (std/semver)",
    ),
    (
        "semver_prerelease_offset",
        "forge semver_prerelease_offset(s: str) -> int (std/semver)",
    ),
    (
        "semver_has_prerelease",
        "forge semver_has_prerelease(s: str) -> bool (std/semver)",
    ),
    (
        "semver_build_offset",
        "forge semver_build_offset(s: str) -> int (std/semver)",
    ),
    (
        "semver_has_build",
        "forge semver_has_build(s: str) -> bool (std/semver)",
    ),
    (
        "semver_compare",
        "forge semver_compare(a: str, b: str) -> int (std/semver)",
    ),
    (
        "semver_is_compatible",
        "forge semver_is_compatible(req: str, cand: str) -> bool (std/semver)",
    ),
    (
        "uuid_is_valid",
        "forge uuid_is_valid(s: str) -> bool (std/uuid)",
    ),
    (
        "uuid_is_compact_valid",
        "forge uuid_is_compact_valid(s: str) -> bool (std/uuid)",
    ),
    (
        "uuid_is_nil",
        "forge uuid_is_nil(s: str) -> bool (std/uuid)",
    ),
    (
        "uuid_is_max",
        "forge uuid_is_max(s: str) -> bool (std/uuid)",
    ),
    (
        "uuid_version",
        "forge uuid_version(s: str) -> int (std/uuid)",
    ),
    (
        "uuid_variant",
        "forge uuid_variant(s: str) -> int (std/uuid)",
    ),
    (
        "uuid_byte_at",
        "forge uuid_byte_at(s: str, byte_idx: int) -> int (std/uuid)",
    ),
    (
        "uuid_eq",
        "forge uuid_eq(a: str, b: str) -> bool (std/uuid)",
    ),
    (
        "uuid_compare",
        "forge uuid_compare(a: str, b: str) -> int (std/uuid)",
    ),
    // std/toml
    (
        "toml_is_valid",
        "forge toml_is_valid(src: str) -> bool (std/toml)",
    ),
    (
        "toml_section_count",
        "forge toml_section_count(src: str) -> int (std/toml)",
    ),
    (
        "toml_key_count",
        "forge toml_key_count(src: str) -> int (std/toml)",
    ),
    (
        "toml_has_section",
        "forge toml_has_section(src: str, section: str) -> bool (std/toml)",
    ),
    (
        "toml_has_key",
        "forge toml_has_key(src: str, key: str) -> bool (std/toml)",
    ),
    (
        "toml_find_value_offset",
        "forge toml_find_value_offset(src: str, key: str) -> int (std/toml)",
    ),
    (
        "toml_find_value_len",
        "forge toml_find_value_len(src: str, key: str) -> int (std/toml)",
    ),
    (
        "toml_find_in_section",
        "forge toml_find_in_section(src: str, section: str, key: str) -> int (std/toml)",
    ),
    (
        "toml_get_int_or",
        "forge toml_get_int_or(src: str, key: str, fallback: int) -> int (std/toml)",
    ),
    (
        "toml_get_bool_or",
        "forge toml_get_bool_or(src: str, key: str, fallback: bool) -> bool (std/toml)",
    ),
    // std/glob
    (
        "glob_is_valid",
        "forge glob_is_valid(pat: str) -> bool (std/glob)",
    ),
    (
        "glob_match",
        "forge glob_match(pat: str, text: str) -> bool (std/glob)",
    ),
    (
        "glob_match_nocase",
        "forge glob_match_nocase(pat: str, text: str) -> bool (std/glob)",
    ),
    (
        "glob_match_path",
        "forge glob_match_path(pat: str, path: str) -> bool (std/glob)",
    ),
    (
        "glob_has_meta",
        "forge glob_has_meta(pat: str) -> bool (std/glob)",
    ),
    (
        "glob_literal_prefix_len",
        "forge glob_literal_prefix_len(pat: str) -> int (std/glob)",
    ),
    (
        "glob_star_count",
        "forge glob_star_count(pat: str) -> int (std/glob)",
    ),
    (
        "glob_is_exact",
        "forge glob_is_exact(pat: str) -> bool (std/glob)",
    ),
    (
        "datetime_is_leap_year",
        "forge datetime_is_leap_year(year: int) -> bool (std/datetime)",
    ),
    (
        "datetime_days_in_month",
        "forge datetime_days_in_month(year: int, month: int) -> int (std/datetime)",
    ),
    (
        "datetime_is_valid_date",
        "forge datetime_is_valid_date(year: int, month: int, day: int) -> bool (std/datetime)",
    ),
    (
        "datetime_day_of_year",
        "forge datetime_day_of_year(year: int, month: int, day: int) -> int (std/datetime)",
    ),
    (
        "datetime_days_since_epoch",
        "forge datetime_days_since_epoch(year: int, month: int, day: int) -> int (std/datetime)",
    ),
    (
        "datetime_weekday",
        "forge datetime_weekday(year: int, month: int, day: int) -> int (std/datetime)",
    ),
    (
        "datetime_is_valid",
        "forge datetime_is_valid(s: str) -> bool (std/datetime)",
    ),
    (
        "datetime_year",
        "forge datetime_year(s: str) -> int (std/datetime)",
    ),
    (
        "datetime_month",
        "forge datetime_month(s: str) -> int (std/datetime)",
    ),
    (
        "datetime_day",
        "forge datetime_day(s: str) -> int (std/datetime)",
    ),
    (
        "datetime_tz_offset_mins",
        "forge datetime_tz_offset_mins(s: str) -> int (std/datetime)",
    ),
    (
        "datetime_to_unix_secs",
        "forge datetime_to_unix_secs(s: str) -> i64 (std/datetime)",
    ),
    (
        "ip_is_valid_v4",
        "forge ip_is_valid_v4(s: str) -> bool (std/ip)",
    ),
    (
        "ip_v4_to_u32",
        "forge ip_v4_to_u32(s: str) -> i64 (std/ip)",
    ),
    (
        "ip_v4_octet",
        "forge ip_v4_octet(s: str, index: int) -> int (std/ip)",
    ),
    (
        "ip_v4_is_loopback",
        "forge ip_v4_is_loopback(s: str) -> bool (std/ip)",
    ),
    (
        "ip_v4_is_private",
        "forge ip_v4_is_private(s: str) -> bool (std/ip)",
    ),
    (
        "ip_is_valid_cidr_v4",
        "forge ip_is_valid_cidr_v4(s: str) -> bool (std/ip)",
    ),
    (
        "ip_v4_in_cidr",
        "forge ip_v4_in_cidr(ip: str, cidr: str) -> bool (std/ip)",
    ),
    (
        "ip_is_valid_v6",
        "forge ip_is_valid_v6(s: str) -> bool (std/ip)",
    ),
    (
        "ip_is_valid_cidr_v6",
        "forge ip_is_valid_cidr_v6(s: str) -> bool (std/ip)",
    ),
    (
        "ip_v6_is_loopback",
        "forge ip_v6_is_loopback(s: str) -> bool (std/ip)",
    ),
    // std/regex
    (
        "regex_is_valid",
        "forge regex_is_valid(pat: str) -> bool (std/regex)",
    ),
    (
        "regex_match_at",
        "forge regex_match_at(pat: str, text: str, pos: int) -> int (std/regex)",
    ),
    (
        "regex_match_full",
        "forge regex_match_full(pat: str, text: str) -> bool (std/regex)",
    ),
    (
        "regex_is_match",
        "forge regex_is_match(pat: str, text: str) -> bool (std/regex)",
    ),
    (
        "regex_find_from",
        "forge regex_find_from(pat: str, text: str, from: int) -> int (std/regex)",
    ),
    (
        "regex_find_start",
        "forge regex_find_start(pat: str, text: str) -> int (std/regex)",
    ),
    (
        "regex_find_end",
        "forge regex_find_end(pat: str, text: str) -> int (std/regex)",
    ),
    (
        "regex_count",
        "forge regex_count(pat: str, text: str) -> int (std/regex)",
    ),
    // std/crypto
    (
        "crypto_hex_nibble",
        "forge crypto_hex_nibble(c: int) -> int (std/crypto)",
    ),
    (
        "crypto_is_hex_digest",
        "forge crypto_is_hex_digest(s: str, expected_bytes: int) -> bool (std/crypto)",
    ),
    (
        "crypto_ct_eq",
        "forge crypto_ct_eq(a: str, b: str) -> bool (std/crypto)",
    ),
    (
        "crc32_update",
        "forge crc32_update(crc: i64, byte: int) -> i64 (std/crypto)",
    ),
    (
        "crc32_str",
        "forge crc32_str(s: str) -> i64 (std/crypto)",
    ),
    (
        "adler32_str",
        "forge adler32_str(s: str) -> i64 (std/crypto)",
    ),
    (
        "fnv1a_64_str",
        "forge fnv1a_64_str(s: str) -> i64 (std/crypto)",
    ),
    (
        "crypto_luhn_is_valid",
        "forge crypto_luhn_is_valid(digits: str) -> bool (std/crypto)",
    ),
    (
        "sha256_word",
        "forge sha256_word(s: str, word_idx: int) -> i64 (std/crypto)",
    ),
    (
        "sha256_matches_hex",
        "forge sha256_matches_hex(s: str, expected_hex: str) -> bool (std/crypto)",
    ),
    ("args_count", "forge args_count() -> int (std/args)"),
    ("args_get", "forge args_get(idx: int) -> str (std/args)"),
    ("args_free_str", "forge args_free_str(s: str) -> void (std/args)"),
    ("args_program", "forge args_program() -> str (std/args)"),
    ("args_is_flag", "forge args_is_flag(arg: str) -> bool (std/args)"),
    (
        "args_find_flag",
        "forge args_find_flag(flag: str) -> int (std/args)",
    ),
    (
        "args_has_flag",
        "forge args_has_flag(flag: str) -> bool (std/args)",
    ),
    (
        "args_positional_count",
        "forge args_positional_count() -> int (std/args)",
    ),
    ("proc_pid", "forge proc_pid() -> int (std/process)"),
    ("proc_run", "forge proc_run(cmd: str) -> int (std/process)"),
    ("proc_spawn", "forge proc_spawn(program: str, args_nl: str) -> int (std/process)"),
    ("proc_spawn_ok", "forge proc_spawn_ok(program: str, args_nl: str) -> bool (std/process)"),
    (
        "proc_is_ok",
        "forge proc_is_ok(code: int) -> bool (std/process)",
    ),
    (
        "proc_is_error",
        "forge proc_is_error(code: int) -> bool (std/process)",
    ),
    (
        "proc_is_signaled",
        "forge proc_is_signaled(code: int) -> bool (std/process)",
    ),
    (
        "proc_signal_num",
        "forge proc_signal_num(code: int) -> int (std/process)",
    ),
    (
        "proc_exit_code",
        "forge proc_exit_code(code: int) -> int (std/process)",
    ),
    (
        "proc_run_ok",
        "forge proc_run_ok(cmd: str) -> bool (std/process)",
    ),
    (
        "fs_mkdir_all",
        "forge fs_mkdir_all(path: str) -> int (std/fs)",
    ),
    (
        "fs_remove_dir_all",
        "forge fs_remove_dir_all(path: str) -> int (std/fs)",
    ),
    (
        "fs_rename",
        "forge fs_rename(from: str, to: str) -> int (std/fs)",
    ),
    (
        "fs_copy",
        "forge fs_copy(from: str, to: str) -> i64 (std/fs)",
    ),
    (
        "fs_file_size",
        "forge fs_file_size(path: str) -> i64 (std/fs)",
    ),
    (
        "fs_is_dir",
        "forge fs_is_dir(path: str) -> bool (std/fs)",
    ),
    (
        "fs_is_file",
        "forge fs_is_file(path: str) -> bool (std/fs)",
    ),
    (
        "fs_mtime_secs",
        "forge fs_mtime_secs(path: str) -> i64 (std/fs)",
    ),
    (
        "fs_temp_dir",
        "forge fs_temp_dir() -> str (std/fs)",
    ),
    (
        "fs_free_str",
        "forge fs_free_str(s: str) -> void (std/fs)",
    ),
    (
        "fs_is_ok",
        "forge fs_is_ok(code: int) -> bool (std/fs)",
    ),
    (
        "net_tcp_listen",
        "forge net_tcp_listen(addr: str) -> int (std/net)",
    ),
    (
        "net_tcp_local_port",
        "forge net_tcp_local_port(listener: int) -> int (std/net)",
    ),
    (
        "net_tcp_accept",
        "forge net_tcp_accept(listener: int, timeout_ms: int) -> int (std/net)",
    ),
    (
        "net_tcp_connect",
        "forge net_tcp_connect(addr: str, timeout_ms: int) -> int (std/net)",
    ),
    (
        "net_tcp_connect_port",
        "forge net_tcp_connect_port(host: str, port: int, timeout_ms: int) -> int (std/net)",
    ),
    (
        "net_tcp_write",
        "forge net_tcp_write(stream: int, data: str) -> int (std/net)",
    ),
    (
        "net_tcp_read",
        "forge net_tcp_read(stream: int, max_bytes: int, timeout_ms: int) -> str (std/net)",
    ),
    (
        "net_tcp_close",
        "forge net_tcp_close(handle: int) -> int (std/net)",
    ),
    (
        "net_udp_bind",
        "forge net_udp_bind(addr: str) -> int (std/net)",
    ),
    (
        "net_udp_local_port",
        "forge net_udp_local_port(sock: int) -> int (std/net)",
    ),
    (
        "net_udp_send_to",
        "forge net_udp_send_to(sock: int, addr: str, data: str) -> int (std/net)",
    ),
    (
        "net_udp_send_to_port",
        "forge net_udp_send_to_port(sock: int, host: str, port: int, data: str) -> int (std/net)",
    ),
    (
        "net_udp_recv",
        "forge net_udp_recv(sock: int, max_bytes: int, timeout_ms: int) -> str (std/net)",
    ),
    (
        "net_udp_close",
        "forge net_udp_close(sock: int) -> int (std/net)",
    ),
    (
        "net_free_str",
        "forge net_free_str(s: str) -> void (std/net)",
    ),
    (
        "net_is_valid_port",
        "forge net_is_valid_port(port: int) -> bool (std/net)",
    ),
    (
        "net_is_ok",
        "forge net_is_ok(code: int) -> bool (std/net)",
    ),
    (
        "sync_atomic_new",
        "forge sync_atomic_new(initial: i64) -> int (std/sync)",
    ),
    (
        "sync_atomic_load",
        "forge sync_atomic_load(handle: int) -> i64 (std/sync)",
    ),
    (
        "sync_atomic_store",
        "forge sync_atomic_store(handle: int, val: i64) -> int (std/sync)",
    ),
    (
        "sync_atomic_fetch_add",
        "forge sync_atomic_fetch_add(handle: int, delta: i64) -> i64 (std/sync)",
    ),
    (
        "sync_atomic_cas",
        "forge sync_atomic_cas(handle: int, expected: i64, desired: i64) -> bool (std/sync)",
    ),
    (
        "sync_atomic_free",
        "forge sync_atomic_free(handle: int) -> int (std/sync)",
    ),
    (
        "sync_mutex_new",
        "forge sync_mutex_new(initial: i64) -> int (std/sync)",
    ),
    (
        "sync_mutex_get",
        "forge sync_mutex_get(handle: int) -> i64 (std/sync)",
    ),
    (
        "sync_mutex_set",
        "forge sync_mutex_set(handle: int, val: i64) -> int (std/sync)",
    ),
    (
        "sync_mutex_add",
        "forge sync_mutex_add(handle: int, delta: i64) -> i64 (std/sync)",
    ),
    (
        "sync_mutex_free",
        "forge sync_mutex_free(handle: int) -> int (std/sync)",
    ),
    (
        "sync_chan_new",
        "forge sync_chan_new() -> int (std/sync)",
    ),
    (
        "sync_chan_send",
        "forge sync_chan_send(handle: int, val: i64) -> int (std/sync)",
    ),
    (
        "sync_chan_recv",
        "forge sync_chan_recv(handle: int, timeout_ms: int) -> i64 (std/sync)",
    ),
    (
        "sync_chan_free",
        "forge sync_chan_free(handle: int) -> int (std/sync)",
    ),
    (
        "thread_available_parallelism",
        "forge thread_available_parallelism() -> int (std/thread)",
    ),
    (
        "thread_current_id",
        "forge thread_current_id() -> i64 (std/thread)",
    ),
    (
        "thread_yield",
        "forge thread_yield() -> void (std/thread)",
    ),
    (
        "thread_sleep_ms",
        "forge thread_sleep_ms(ms: int) -> int (std/thread)",
    ),
    (
        "thread_spawn_add",
        "forge thread_spawn_add(atomic_handle: int, delta: i64, iterations: int) -> int (std/thread)",
    ),
    (
        "thread_join",
        "forge thread_join(handle: int) -> i64 (std/thread)",
    ),
];

type AnalysisCache = Arc<tokio::sync::RwLock<Option<(u64, Vec<DocumentAnalysis>)>>>;
type CstCache = Arc<tokio::sync::RwLock<HashMap<Url, (u64, izel_parser::cst::SyntaxNode)>>>;

#[derive(Debug)]
pub struct Backend {
    client: Option<Client>,
    documents: Arc<tokio::sync::RwLock<HashMap<Url, String>>>,
    workspace_roots: Arc<tokio::sync::RwLock<Vec<PathBuf>>>,
    analysis_cache: AnalysisCache,
    cst_cache: CstCache,
}

impl Backend {
    pub fn new(client: Option<Client>) -> Self {
        Self {
            client,
            documents: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            workspace_roots: Arc::new(tokio::sync::RwLock::new(Vec::new())),
            analysis_cache: Arc::new(tokio::sync::RwLock::new(None)),
            cst_cache: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
        }
    }

    fn semantic_legend() -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: vec![
                SemanticTokenType::KEYWORD,
                SemanticTokenType::VARIABLE,
                SemanticTokenType::FUNCTION,
                SemanticTokenType::TYPE,
                SemanticTokenType::STRING,
                SemanticTokenType::NUMBER,
                SemanticTokenType::COMMENT,
                SemanticTokenType::OPERATOR,
            ],
            token_modifiers: vec![],
        }
    }

    async fn upsert_document(&self, uri: Url, source: String) {
        let mut docs = self.documents.write().await;
        if docs.get(&uri).map(String::as_str) == Some(source.as_str()) {
            return;
        }
        docs.insert(uri.clone(), source);
        drop(docs);
        self.cst_cache.write().await.remove(&uri);
        *self.analysis_cache.write().await = None;
    }

    async fn remove_document(&self, uri: &Url) {
        self.cst_cache.write().await.remove(uri);
        self.documents.write().await.remove(uri);
        *self.analysis_cache.write().await = None;
    }

    async fn get_document(&self, uri: &Url) -> Option<String> {
        self.documents.read().await.get(uri).cloned()
    }

    async fn set_workspace_roots(&self, params: &InitializeParams) {
        let roots = Self::extract_workspace_roots(params);
        *self.workspace_roots.write().await = roots;
    }

    fn extract_workspace_roots(params: &InitializeParams) -> Vec<PathBuf> {
        let mut roots = Vec::new();

        if let Some(folders) = &params.workspace_folders {
            for folder in folders {
                if let Ok(path) = folder.uri.to_file_path() {
                    roots.push(path);
                }
            }
        }

        if let Some(root_uri) = &params.root_uri {
            if let Ok(path) = root_uri.to_file_path() {
                roots.push(path);
            }
        }

        roots.sort();
        roots.dedup();
        roots
    }

    fn should_skip_workspace_dir(path: &Path) -> bool {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return false;
        };

        matches!(
            name,
            ".git" | ".github" | ".idea" | ".vscode" | "target" | "node_modules" | "dist" | "build"
        )
    }

    fn collect_workspace_iz_files(root: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        const MAX_DEPTH: usize = 16;
        const MAX_FILES: usize = 4000;

        if depth > MAX_DEPTH || out.len() >= MAX_FILES {
            return;
        }

        let entries = match std::fs::read_dir(root) {
            Ok(entries) => entries,
            Err(_) => return,
        };

        for entry in entries.flatten() {
            if out.len() >= MAX_FILES {
                break;
            }

            let path = entry.path();
            if path.is_dir() {
                if Self::should_skip_workspace_dir(&path) {
                    continue;
                }
                Self::collect_workspace_iz_files(&path, out, depth + 1);
                continue;
            }

            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("iz") {
                out.push(path);
            }
        }
    }

    async fn collect_all_documents(&self, active_uri: Option<&Url>) -> Vec<(Url, String)> {
        let mut merged = self.documents.read().await.clone();
        let workspace_roots = self.workspace_roots.read().await.clone();

        let mut workspace_files = Vec::new();
        for root in &workspace_roots {
            Self::collect_workspace_iz_files(root, &mut workspace_files, 0);
        }

        for path in workspace_files {
            let Ok(uri) = Url::from_file_path(&path) else {
                continue;
            };
            if merged.contains_key(&uri) {
                continue;
            }
            if let Ok(source) = std::fs::read_to_string(&path) {
                merged.insert(uri, source);
            }
        }

        if let Some(uri) = active_uri {
            if !merged.contains_key(uri) {
                if let Ok(path) = uri.to_file_path() {
                    if let Ok(source) = std::fs::read_to_string(path) {
                        merged.insert(uri.clone(), source);
                    }
                }
            }
        }

        // Load any workspace `std/<mod>.iz` files referenced by `draw std/<mod>` directives
        // so cross-module go-to-definition and hover resolve directly into stdlib sources.
        let drawn_mods: Vec<String> = merged
            .values()
            .flat_map(|src| Self::extract_drawn_std_modules(src))
            .collect();
        for mod_name in drawn_mods {
            if let Some(std_path) =
                Self::resolve_std_module_path(&workspace_roots, active_uri, &mod_name)
            {
                if let Ok(std_uri) = Url::from_file_path(&std_path) {
                    if let std::collections::hash_map::Entry::Vacant(entry) = merged.entry(std_uri)
                    {
                        if let Ok(source) = std::fs::read_to_string(&std_path) {
                            entry.insert(source);
                        }
                    }
                }
            }
        }

        merged.into_iter().collect()
    }

    fn is_valid_std_module_name(name: &str) -> bool {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }

    fn extract_drawn_std_modules(source: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in source.lines() {
            if let Some((mod_name, _)) = Self::parse_draw_std_line(line) {
                if !out.contains(&mod_name) {
                    out.push(mod_name);
                }
            }
        }
        out
    }

    /// Extracts top-level `forge <name>(...) { ... }` spans:
    /// `(name, name_lo, name_hi, decl_lo, decl_hi, body_lo, body_hi)`.
    fn extract_forge_spans(
        source: &str,
    ) -> Vec<(String, usize, usize, usize, usize, usize, usize)> {
        let mut out = Vec::new();
        let mut lexer = Lexer::new(source, izel_span::SourceId(0));
        let mut non_trivia = Vec::new();
        loop {
            let tok = lexer.next_token();
            if tok.kind == TokenKind::Eof {
                break;
            }
            if !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment) {
                non_trivia.push(tok);
            }
        }

        let mut i = 0usize;
        let mut depth = 0usize;
        while i < non_trivia.len() {
            let tok = &non_trivia[i];
            if tok.kind == TokenKind::Forge && depth == 0 {
                let decl_lo = tok.span.lo.0 as usize;
                if let Some(name_tok) = non_trivia.get(i + 1) {
                    if name_tok.kind == TokenKind::Ident {
                        let name_lo = name_tok.span.lo.0 as usize;
                        let name_hi = name_tok.span.hi.0 as usize;
                        let name = source.get(name_lo..name_hi).unwrap_or("").to_string();
                        let mut j = i + 2;
                        let mut found_body = None;
                        while j < non_trivia.len() {
                            match non_trivia[j].kind {
                                TokenKind::OpenBrace => {
                                    let body_lo = non_trivia[j].span.hi.0 as usize;
                                    let mut bdepth = 1usize;
                                    let mut k = j + 1;
                                    while k < non_trivia.len() {
                                        match non_trivia[k].kind {
                                            TokenKind::OpenBrace => bdepth += 1,
                                            TokenKind::CloseBrace => bdepth -= 1,
                                            _ => {}
                                        }
                                        if bdepth == 0 {
                                            let body_hi = non_trivia[k].span.lo.0 as usize;
                                            let decl_hi = non_trivia[k].span.hi.0 as usize;
                                            found_body = Some((body_lo, body_hi, decl_hi, k));
                                            break;
                                        }
                                        k += 1;
                                    }
                                    break;
                                }
                                TokenKind::Semicolon
                                | TokenKind::Forge
                                | TokenKind::Shape
                                | TokenKind::Scroll
                                | TokenKind::Weave
                                | TokenKind::Impl
                                | TokenKind::Ward
                                | TokenKind::Dual
                                | TokenKind::Draw
                                | TokenKind::Bridge
                                | TokenKind::Echo
                                | TokenKind::Macro
                                | TokenKind::Type
                                | TokenKind::Static
                                | TokenKind::Extern
                                | TokenKind::Open
                                | TokenKind::Hidden
                                | TokenKind::Pkg
                                | TokenKind::Pure
                                | TokenKind::Sole
                                | TokenKind::Flow
                                | TokenKind::Comptime => {
                                    break;
                                }
                                _ => j += 1,
                            }
                        }
                        if let Some((body_lo, body_hi, decl_hi, end_idx)) = found_body {
                            out.push((name, name_lo, name_hi, decl_lo, decl_hi, body_lo, body_hi));
                            i = end_idx + 1;
                            continue;
                        }
                    }
                }
            }
            match tok.kind {
                TokenKind::OpenBrace => depth += 1,
                TokenKind::CloseBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            i += 1;
        }
        out
    }

    /// Collects `ident(` call-sites within `source[body_lo..body_hi]`, returning `(callee_name, lo, hi)`.
    fn collect_calls_in_span(
        source: &str,
        body_lo: usize,
        body_hi: usize,
    ) -> Vec<(String, usize, usize)> {
        if body_lo >= body_hi {
            return Vec::new();
        }
        let Some(slice) = source.get(body_lo..body_hi) else {
            return Vec::new();
        };
        let mut lexer = Lexer::new(slice, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            if tok.kind == TokenKind::Eof {
                break;
            }
            if !matches!(tok.kind, TokenKind::Whitespace | TokenKind::Comment) {
                tokens.push(tok);
            }
        }
        let mut calls = Vec::new();
        for idx in 0..tokens.len().saturating_sub(1) {
            if tokens[idx].kind == TokenKind::Ident && tokens[idx + 1].kind == TokenKind::OpenParen
            {
                if idx > 0 && matches!(tokens[idx - 1].kind, TokenKind::Forge | TokenKind::Dot) {
                    continue;
                }
                let lo = body_lo + tokens[idx].span.lo.0 as usize;
                let hi = body_lo + tokens[idx].span.hi.0 as usize;
                calls.push((source.get(lo..hi).unwrap_or("").to_string(), lo, hi));
            }
        }
        calls
    }

    fn make_call_hierarchy_item(
        uri: &Url,
        source: &str,
        name: &str,
        name_lo: usize,
        name_hi: usize,
        decl_lo: usize,
        decl_hi: usize,
    ) -> CallHierarchyItem {
        CallHierarchyItem {
            name: name.to_string(),
            kind: SymbolKind::FUNCTION,
            tags: None,
            detail: Some("forge".to_string()),
            uri: uri.clone(),
            range: Self::range_from_bytes(source, decl_lo, decl_hi),
            selection_range: Self::range_from_bytes(source, name_lo, name_hi),
            data: None,
        }
    }

    /// Parses any `draw <path>` line (both `std/<mod>` and local relative modules).
    fn parse_draw_any_line(line: &str) -> Option<(String, (u32, u32))> {
        let trimmed = line.trim_start();
        let leading_bytes = line.len() - trimmed.len();
        let rest = trimmed.strip_prefix("draw")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let after_ws = rest.trim_start();
        let (path_slice, quote_offset) = if let Some(inner) = after_ws.strip_prefix('"') {
            (inner, 1usize)
        } else {
            (after_ws, 0usize)
        };
        let path_start_byte = leading_bytes + 4 + (rest.len() - after_ws.len()) + quote_offset;
        let path_len = path_slice
            .bytes()
            .take_while(|b| {
                b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'/' | b'-' | b'.' | b':')
            })
            .count();
        if path_len == 0 {
            return None;
        }
        let mod_path = &path_slice[..path_len];
        let path_start = line[..path_start_byte].encode_utf16().count();
        let end_col = path_start + path_len;
        Some((mod_path.to_string(), (path_start as u32, end_col as u32)))
    }

    /// Parses a `draw std/<mod>` line, returning `(module_name, (start_col, end_col))` for the `std/<mod>` token.
    fn parse_draw_std_line(line: &str) -> Option<(String, (u32, u32))> {
        let trimmed = line.trim_start();
        let leading_bytes = line.len() - trimmed.len();
        let rest = trimmed.strip_prefix("draw")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let after_ws = rest.trim_start();
        let (path_slice, quote_offset) = if let Some(inner) = after_ws.strip_prefix('"') {
            (inner, 1usize)
        } else {
            (after_ws, 0usize)
        };
        let path_start_byte = leading_bytes + 4 + (rest.len() - after_ws.len()) + quote_offset;
        let (mod_rest, prefix_len) = if let Some(r) = path_slice.strip_prefix("std/") {
            (r, 4usize)
        } else {
            let r = path_slice.strip_prefix("std::")?;
            (r, 5usize)
        };
        let mod_len = mod_rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let mod_name = &mod_rest[..mod_len];
        if !Self::is_valid_std_module_name(mod_name) {
            return None;
        }
        let path_start = line[..path_start_byte].encode_utf16().count();
        let end_col = path_start + prefix_len + mod_len;
        Some((mod_name.to_string(), (path_start as u32, end_col as u32)))
    }

    fn draw_std_at_position(source: &str, position: Position) -> Option<(String, Range)> {
        let line = source.lines().nth(position.line as usize)?;
        let (mod_name, (start_col, end_col)) = Self::parse_draw_std_line(line)?;
        if position.character >= start_col && position.character <= end_col {
            Some((
                mod_name,
                Range::new(
                    Position::new(position.line, start_col),
                    Position::new(position.line, end_col),
                ),
            ))
        } else {
            None
        }
    }

    fn resolve_std_module_path(
        workspace_roots: &[PathBuf],
        active_uri: Option<&Url>,
        mod_name: &str,
    ) -> Option<PathBuf> {
        if !Self::is_valid_std_module_name(mod_name) {
            return None;
        }
        let rel = format!("std/{mod_name}.iz");
        for root in workspace_roots {
            let candidate = root.join(&rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Some(uri) = active_uri {
            if let Ok(file_path) = uri.to_file_path() {
                let mut cur = file_path.parent();
                for _ in 0..6 {
                    let Some(dir) = cur else { break };
                    let candidate = dir.join(&rel);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                    cur = dir.parent();
                }
            }
        }
        None
    }

    fn byte_to_position(source: &str, byte_index: usize) -> Position {
        let mut line = 0u32;
        let mut col = 0u32;

        for (idx, ch) in source.char_indices() {
            if idx >= byte_index {
                break;
            }

            if ch == '\n' {
                line += 1;
                col = 0;
            } else {
                col += ch.len_utf16() as u32;
            }
        }

        Position::new(line, col)
    }

    fn position_to_byte(source: &str, position: Position) -> usize {
        let mut line = 0u32;
        let mut col = 0u32;

        for (idx, ch) in source.char_indices() {
            if line == position.line && col >= position.character {
                return idx;
            }
            if ch == '\n' {
                if line == position.line {
                    return idx;
                }
                line += 1;
                col = 0;
            } else {
                col += ch.len_utf16() as u32;
            }
        }

        source.len()
    }

    fn range_from_bytes(source: &str, start: usize, end: usize) -> Range {
        let capped_start = start.min(source.len());
        let capped_end = end.min(source.len()).max(capped_start);
        Range::new(
            Self::byte_to_position(source, capped_start),
            Self::byte_to_position(source, capped_end),
        )
    }

    fn fallback_range(source: &str) -> Range {
        if source.is_empty() {
            return Range::default();
        }

        Range::new(
            Position::new(0, 0),
            Self::byte_to_position(source, source.len()),
        )
    }

    fn full_document_range(source: &str) -> Range {
        Self::fallback_range(source)
    }

    fn position_lt(a: Position, b: Position) -> bool {
        (a.line, a.character) < (b.line, b.character)
    }

    fn position_leq(a: Position, b: Position) -> bool {
        (a.line, a.character) <= (b.line, b.character)
    }

    fn range_contains_position(range: Range, pos: Position) -> bool {
        Self::position_leq(range.start, pos) && Self::position_lt(pos, range.end)
    }

    fn ranges_overlap(a: Range, b: Range) -> bool {
        Self::position_lt(a.start, b.end) && Self::position_lt(b.start, a.end)
    }

    fn source_slice<'a>(source: &'a str, token: &Token) -> &'a str {
        let lo = (token.span.lo.0 as usize).min(source.len());
        let hi = (token.span.hi.0 as usize).min(source.len());
        if lo >= hi {
            return "";
        }
        source.get(lo..hi).unwrap_or("")
    }

    fn lex_tokens_with_source_id(source: &str, source_id: izel_span::SourceId) -> Vec<Token> {
        let mut lexer = Lexer::new(source, source_id);
        let mut tokens = Vec::new();
        loop {
            let token = lexer.next_token();
            let kind = token.kind;
            tokens.push(token);
            if kind == TokenKind::Eof {
                break;
            }
        }
        tokens
    }

    fn lex_tokens(source: &str) -> Vec<Token> {
        Self::lex_tokens_with_source_id(source, izel_span::SourceId(1))
    }

    fn is_keyword_token(kind: TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Forge
                | TokenKind::Shape
                | TokenKind::Scroll
                | TokenKind::Weave
                | TokenKind::Ward
                | TokenKind::Macro
                | TokenKind::Echo
                | TokenKind::Branch
                | TokenKind::Given
                | TokenKind::Else
                | TokenKind::Loop
                | TokenKind::Each
                | TokenKind::While
                | TokenKind::Break
                | TokenKind::Next
                | TokenKind::Give
                | TokenKind::Let
                | TokenKind::Raw
                | TokenKind::Bridge
                | TokenKind::Flow
                | TokenKind::Tide
                | TokenKind::Zone
                | TokenKind::Dual
                | TokenKind::Seek
                | TokenKind::Catch
                | TokenKind::Draw
                | TokenKind::Open
                | TokenKind::Hidden
                | TokenKind::Pkg
                | TokenKind::Pure
                | TokenKind::Sole
                | TokenKind::SelfKw
                | TokenKind::SelfType
                | TokenKind::True
                | TokenKind::False
                | TokenKind::Nil
                | TokenKind::As
                | TokenKind::In
                | TokenKind::Of
                | TokenKind::Is
                | TokenKind::Not
                | TokenKind::And
                | TokenKind::Or
                | TokenKind::Comptime
                | TokenKind::Static
                | TokenKind::Extern
                | TokenKind::Type
                | TokenKind::Alias
                | TokenKind::Impl
                | TokenKind::For
                | TokenKind::Bind
        )
    }

    fn is_operator_token(kind: TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Tilde
                | TokenKind::Bang
                | TokenKind::At
                | TokenKind::Pipe
                | TokenKind::Bar
                | TokenKind::DoubleColon
                | TokenKind::Arrow
                | TokenKind::FatArrow
                | TokenKind::DotDot
                | TokenKind::DotDotEq
                | TokenKind::Dot
                | TokenKind::Question
                | TokenKind::QuestionQuestion
                | TokenKind::Pound
                | TokenKind::Equal
                | TokenKind::Plus
                | TokenKind::Minus
                | TokenKind::Star
                | TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::PlusEqual
                | TokenKind::MinusEqual
                | TokenKind::StarEqual
                | TokenKind::SlashEqual
                | TokenKind::PercentEqual
                | TokenKind::Shl
                | TokenKind::Shr
                | TokenKind::OrOr
                | TokenKind::AndAnd
                | TokenKind::Caret
                | TokenKind::Ampersand
                | TokenKind::AmpersandTilde
                | TokenKind::Lt
                | TokenKind::Gt
                | TokenKind::Le
                | TokenKind::Ge
                | TokenKind::EqEq
                | TokenKind::NotEq
                | TokenKind::OpenParen
                | TokenKind::CloseParen
                | TokenKind::OpenBrace
                | TokenKind::CloseBrace
                | TokenKind::OpenBracket
                | TokenKind::CloseBracket
                | TokenKind::Comma
                | TokenKind::Semicolon
                | TokenKind::Colon
        )
    }

    fn is_significant_token(kind: TokenKind) -> bool {
        !matches!(kind, TokenKind::Whitespace | TokenKind::Comment)
    }

    fn previous_significant_kind(tokens: &[Token], idx: usize) -> Option<TokenKind> {
        for i in (0..idx).rev() {
            let kind = tokens[i].kind;
            if Self::is_significant_token(kind) {
                return Some(kind);
            }
        }
        None
    }

    fn declaration_kind_from_prev(prev_kind: Option<TokenKind>) -> Option<DeclKind> {
        match prev_kind {
            Some(TokenKind::Forge) => Some(DeclKind::Function),
            Some(TokenKind::Shape)
            | Some(TokenKind::Scroll)
            | Some(TokenKind::Weave)
            | Some(TokenKind::Dual)
            | Some(TokenKind::Type)
            | Some(TokenKind::Impl)
            | Some(TokenKind::For) => Some(DeclKind::Type),
            Some(TokenKind::Ward) => Some(DeclKind::Module),
            Some(TokenKind::Let) | Some(TokenKind::Echo) | Some(TokenKind::Static) => {
                Some(DeclKind::Variable)
            }
            Some(TokenKind::Macro) => Some(DeclKind::Macro),
            Some(TokenKind::Alias) => Some(DeclKind::Alias),
            _ => None,
        }
    }

    fn completion_kind_for_decl(decl_kind: DeclKind) -> CompletionItemKind {
        match decl_kind {
            DeclKind::Function => CompletionItemKind::FUNCTION,
            DeclKind::Type => CompletionItemKind::CLASS,
            DeclKind::Module => CompletionItemKind::MODULE,
            DeclKind::Variable => CompletionItemKind::VARIABLE,
            DeclKind::Macro => CompletionItemKind::SNIPPET,
            DeclKind::Alias => CompletionItemKind::TYPE_PARAMETER,
        }
    }

    fn decl_kind_label(decl_kind: Option<DeclKind>) -> &'static str {
        match decl_kind {
            Some(DeclKind::Function) => "forge",
            Some(DeclKind::Type) => "type",
            Some(DeclKind::Module) => "ward",
            Some(DeclKind::Variable) => "binding",
            Some(DeclKind::Macro) => "macro",
            Some(DeclKind::Alias) => "alias",
            None => "symbol",
        }
    }

    fn format_effect(effect: &Effect) -> String {
        match effect {
            Effect::IO => "io".to_string(),
            Effect::Net => "net".to_string(),
            Effect::Alloc => "alloc".to_string(),
            Effect::Panic => "panic".to_string(),
            Effect::Unsafe => "unsafe".to_string(),
            Effect::Time => "time".to_string(),
            Effect::Rand => "rand".to_string(),
            Effect::Env => "env".to_string(),
            Effect::Ffi => "ffi".to_string(),
            Effect::Thread => "thread".to_string(),
            Effect::Mut => "mut".to_string(),
            Effect::Pure => "pure".to_string(),
            Effect::User(name) => name.clone(),
        }
    }

    fn format_effect_set(effects: &EffectSet) -> String {
        match effects {
            EffectSet::Concrete(items) => {
                if items.is_empty() {
                    "pure".to_string()
                } else {
                    items
                        .iter()
                        .map(Self::format_effect)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
            EffectSet::Var(id) => format!("effect_var#{id}"),
            EffectSet::Row(items, tail) => {
                let head = items
                    .iter()
                    .map(Self::format_effect)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{head} | {}", Self::format_effect_set(tail))
            }
            EffectSet::Param(name) => name.clone(),
        }
    }

    fn format_type(ty: &Type) -> String {
        match ty {
            Type::Prim(kind) => match kind {
                PrimType::I8 => "i8".to_string(),
                PrimType::I16 => "i16".to_string(),
                PrimType::I32 => "i32".to_string(),
                PrimType::I64 => "i64".to_string(),
                PrimType::I128 => "i128".to_string(),
                PrimType::U8 => "u8".to_string(),
                PrimType::U16 => "u16".to_string(),
                PrimType::U32 => "u32".to_string(),
                PrimType::U64 => "u64".to_string(),
                PrimType::U128 => "u128".to_string(),
                PrimType::F32 => "f32".to_string(),
                PrimType::F64 => "f64".to_string(),
                PrimType::Bool => "bool".to_string(),
                PrimType::Str => "str".to_string(),
                PrimType::Void => "void".to_string(),
                PrimType::None => "none".to_string(),
                PrimType::Never => "never".to_string(),
                PrimType::ZoneAllocator => "zone_alloc".to_string(),
            },
            Type::Adt(def_id) => format!("adt#{}", def_id.0),
            Type::Optional(inner) => format!("?{}", Self::format_type(inner)),
            Type::Cascade(inner) => format!("{}!", Self::format_type(inner)),
            Type::Pointer(inner, is_mut, _) => {
                if *is_mut {
                    format!("*~{}", Self::format_type(inner))
                } else {
                    format!("*{}", Self::format_type(inner))
                }
            }
            Type::Function {
                params,
                ret,
                effects,
            } => {
                let params = params
                    .iter()
                    .map(Self::format_type)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "forge({params}) -> {} !{}",
                    Self::format_type(ret),
                    Self::format_effect_set(effects)
                )
            }
            Type::Var(id) => format!("T#{id}"),
            Type::Param(name) => name.clone(),
            Type::Static(fields) => {
                let fields = fields
                    .iter()
                    .map(|(name, ty)| format!("{name}: {}", Self::format_type(ty)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({fields})")
            }
            Type::Assoc(base, name) => format!("{}::{name}", Self::format_type(base)),
            Type::Witness(inner) => format!("Witness<{}>", Self::format_type(inner)),
            Type::BuiltinWitness(kind, inner) => {
                let witness = match kind {
                    BuiltinWitness::NonZero => "NonZero",
                    BuiltinWitness::InBounds => "InBounds",
                    BuiltinWitness::Sorted => "Sorted",
                };
                format!("{witness}<{}>", Self::format_type(inner))
            }
            Type::Predicate(_) => "predicate".to_string(),
            Type::Slice(inner) => format!("[{}]", Self::format_type(inner)),
            Type::Error => "<type-error>".to_string(),
        }
    }

    fn symbol_occurrences_with_source_id(
        source: &str,
        source_id: izel_span::SourceId,
    ) -> Vec<SymbolOccurrence> {
        let tokens = Self::lex_tokens_with_source_id(source, source_id);
        let mut out = Vec::new();

        for (idx, token) in tokens.iter().enumerate() {
            if token.kind != TokenKind::Ident {
                continue;
            }

            let name = Self::source_slice(source, token).to_string();

            let prev_kind = Self::previous_significant_kind(&tokens, idx);
            let mut decl_kind = Self::declaration_kind_from_prev(prev_kind);
            if decl_kind.is_none() && prev_kind == Some(TokenKind::Tilde) {
                let tilde_idx = (0..idx)
                    .rev()
                    .find(|&j| Self::is_significant_token(tokens[j].kind))
                    .unwrap_or(0);
                if Self::previous_significant_kind(&tokens, tilde_idx) == Some(TokenKind::Let) {
                    decl_kind = Some(DeclKind::Variable);
                }
            }
            let is_definition = decl_kind.is_some();
            let range =
                Self::range_from_bytes(source, token.span.lo.0 as usize, token.span.hi.0 as usize);

            out.push(SymbolOccurrence {
                name,
                span: token.span,
                resolved_def: None,
                range,
                is_definition,
                decl_kind,
                type_info: None,
            });
        }

        out
    }

    fn uri_label(uri: &Url) -> String {
        if let Ok(path) = uri.to_file_path() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                return name.to_string();
            }
            return path.display().to_string();
        }
        uri.to_string()
    }

    fn module_name_for_uri(uri: &Url, fallback_index: usize) -> String {
        let base = uri
            .to_file_path()
            .ok()
            .and_then(|path| {
                path.file_stem()
                    .and_then(|name| name.to_str())
                    .map(|name| name.to_string())
            })
            .unwrap_or_else(|| format!("module_{fallback_index}"));

        base.chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect::<String>()
    }

    fn draw_dependencies(source: &str, module_names: &HashSet<String>) -> HashSet<String> {
        let tokens = Self::lex_tokens_with_source_id(source, izel_span::SourceId(0));
        let mut dependencies = HashSet::new();

        let mut idx = 0usize;
        while idx < tokens.len() {
            if tokens[idx].kind != TokenKind::Draw {
                idx += 1;
                continue;
            }

            let mut cursor = idx + 1;
            loop {
                match tokens[cursor].kind {
                    TokenKind::Whitespace | TokenKind::Comment | TokenKind::DoubleColon => {
                        cursor += 1;
                    }
                    TokenKind::Ident => {
                        let name = Self::source_slice(source, &tokens[cursor]).to_string();
                        if module_names.contains(&name) {
                            dependencies.insert(name);
                        }
                        break;
                    }
                    _ => break,
                }
            }

            idx = cursor.saturating_add(1);
        }

        dependencies
    }

    fn analyze_documents(documents: Vec<(Url, String)>) -> Vec<DocumentAnalysis> {
        let mut local_csts = HashMap::new();
        Self::analyze_documents_with_cst_cache(documents, &mut local_csts)
    }

    fn analyze_documents_with_cst_cache(
        documents: Vec<(Url, String)>,
        cst_cache: &mut HashMap<Url, (u64, izel_parser::cst::SyntaxNode)>,
    ) -> Vec<DocumentAnalysis> {
        if documents.is_empty() {
            return Vec::new();
        }

        struct ParsedDocument {
            uri: Url,
            source: String,
            source_id: izel_span::SourceId,
            module_name: String,
            cst: izel_parser::cst::SyntaxNode,
        }

        let mut resolver = izel_resolve::Resolver::new(None);
        resolver.next_source_id.store(
            (documents.len() as u32).saturating_add(1000),
            std::sync::atomic::Ordering::SeqCst,
        );

        let mut parsed_docs = Vec::<ParsedDocument>::new();
        let mut module_name_counts = HashMap::<String, usize>::new();
        for (idx, (uri, source)) in documents.into_iter().enumerate() {
            let source_id = izel_span::SourceId((idx as u32).saturating_add(1));
            let base_module_name = Self::module_name_for_uri(&uri, idx);
            let count = module_name_counts
                .entry(base_module_name.clone())
                .or_insert(0);
            let module_name = if *count == 0 {
                base_module_name
            } else {
                format!("{}_{}", base_module_name, count)
            };
            *count += 1;

            let doc_hash = Self::hash_single_document(&source) ^ u64::from(source_id.0);
            let cst = if let Some((h, cached_cst)) = cst_cache.get(&uri) {
                if *h == doc_hash {
                    cached_cst.clone()
                } else {
                    let tokens = Self::lex_tokens_with_source_id(&source, source_id);
                    let mut parser = izel_parser::Parser::new(tokens, source.clone());
                    let parsed = parser.parse_source_file();
                    cst_cache.insert(uri.clone(), (doc_hash, parsed.clone()));
                    parsed
                }
            } else {
                let tokens = Self::lex_tokens_with_source_id(&source, source_id);
                let mut parser = izel_parser::Parser::new(tokens, source.clone());
                let parsed = parser.parse_source_file();
                cst_cache.insert(uri.clone(), (doc_hash, parsed.clone()));
                parsed
            };

            parsed_docs.push(ParsedDocument {
                uri,
                source,
                source_id,
                module_name,
                cst,
            });
        }

        let mut module_scopes = HashMap::<String, Arc<izel_resolve::Scope>>::new();
        for parsed in &parsed_docs {
            module_scopes.insert(
                parsed.module_name.clone(),
                Arc::new(izel_resolve::Scope::new(None)),
            );
        }

        let mut module_entries = module_scopes
            .iter()
            .map(|(name, scope)| (name.clone(), scope.clone()))
            .collect::<Vec<_>>();
        module_entries.sort_by(|a, b| a.0.cmp(&b.0));

        let module_names = parsed_docs
            .iter()
            .map(|parsed| parsed.module_name.clone())
            .collect::<HashSet<_>>();
        let mut dependencies = HashMap::<String, HashSet<String>>::new();
        for parsed in &parsed_docs {
            dependencies.insert(
                parsed.module_name.clone(),
                Self::draw_dependencies(&parsed.source, &module_names),
            );
        }

        let mut pending = module_names.clone();
        let mut ordered_module_names = Vec::<String>::new();
        while !pending.is_empty() {
            let mut candidates = pending.iter().cloned().collect::<Vec<_>>();
            candidates.sort();

            let mut progressed = false;
            for name in candidates {
                let deps = dependencies.get(&name).cloned().unwrap_or_default();
                let ready = deps
                    .iter()
                    .all(|dep| dep == &name || !pending.contains(dep));
                if ready {
                    pending.remove(&name);
                    ordered_module_names.push(name);
                    progressed = true;
                }
            }

            if !progressed {
                let mut remaining = pending.iter().cloned().collect::<Vec<_>>();
                remaining.sort();
                ordered_module_names.extend(remaining);
                break;
            }
        }
        let module_index = parsed_docs
            .iter()
            .enumerate()
            .map(|(idx, parsed)| (parsed.module_name.clone(), idx))
            .collect::<HashMap<_, _>>();

        for (name, scope) in &module_entries {
            let module_def_id = resolver.next_id();
            resolver.root_scope.define_module(
                name.clone(),
                izel_span::Span::dummy(),
                module_def_id,
                scope.clone(),
            );
            for (_, target_scope) in &module_entries {
                target_scope.define_module(
                    name.clone(),
                    izel_span::Span::dummy(),
                    module_def_id,
                    scope.clone(),
                );
            }
        }

        for module_name in &ordered_module_names {
            let parsed_idx = module_index[module_name];
            let parsed = &parsed_docs[parsed_idx];
            let scope = module_scopes[&parsed.module_name].clone();
            let previous_scope = resolver.current_scope.clone();
            resolver.current_scope = scope;
            resolver.base_path = parsed
                .uri
                .to_file_path()
                .ok()
                .and_then(|path| path.parent().map(|parent| parent.to_path_buf()));
            resolver.resolve_source_file(&parsed.cst, &parsed.source);
            resolver.current_scope = previous_scope;
        }

        let mut typeck = izel_typeck::TypeChecker::with_builtins();
        typeck.span_to_def = resolver.def_ids.clone();
        for parsed in &parsed_docs {
            let ast_lowerer = izel_ast_lower::Lowerer::new(&parsed.source);
            let ast = ast_lowerer.lower_module(&parsed.cst);
            typeck.check_ast(&ast);
        }

        let span_to_def = resolver
            .def_ids
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        parsed_docs
            .into_iter()
            .map(|parsed| {
                let mut symbols =
                    Self::symbol_occurrences_with_source_id(&parsed.source, parsed.source_id);
                for symbol in &mut symbols {
                    if let Some(def_id) = span_to_def.get(&symbol.span) {
                        symbol.resolved_def = Some(*def_id);
                        if let Some(ty) = typeck.def_types.get(def_id) {
                            symbol.type_info = Some(Self::format_type(ty));
                        }
                    }
                }
                DocumentAnalysis {
                    uri: parsed.uri,
                    symbols,
                }
            })
            .collect()
    }

    fn hash_document_snapshot(documents: &[(Url, String)]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for (uri, source) in documents {
            for b in uri.as_str().as_bytes() {
                h ^= u64::from(*b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h ^= 0xff;
            h = h.wrapping_mul(0x0100_0000_01b3);
            for b in source.as_bytes() {
                h ^= u64::from(*b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h ^= 0xfe;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    fn hash_single_document(source: &str) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in source.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    async fn collect_analyzed_documents(&self, active_uri: Option<&Url>) -> Vec<DocumentAnalysis> {
        let documents = self.collect_all_documents(active_uri).await;
        let snapshot_hash = Self::hash_document_snapshot(&documents);
        if let Some((cached_hash, cached_docs)) = self.analysis_cache.read().await.as_ref() {
            if *cached_hash == snapshot_hash {
                return cached_docs.clone();
            }
        }
        let mut csts = self.cst_cache.write().await;
        let analyzed = Self::analyze_documents_with_cst_cache(documents, &mut csts);
        drop(csts);
        *self.analysis_cache.write().await = Some((snapshot_hash, analyzed.clone()));
        analyzed
    }

    fn symbol_at_position(
        document: &DocumentAnalysis,
        position: Position,
    ) -> Option<SymbolOccurrence> {
        let occurrences = &document.symbols;

        if let Some(found) = occurrences
            .iter()
            .find(|occ| Self::range_contains_position(occ.range, position))
        {
            return Some(found.clone());
        }

        if position.character == 0 {
            return None;
        }

        let mut previous_position = position;
        previous_position.character -= 1;
        occurrences
            .iter()
            .find(|occ| Self::range_contains_position(occ.range, previous_position))
            .cloned()
    }

    fn find_definitions(
        documents: &[DocumentAnalysis],
        query: &SymbolOccurrence,
    ) -> Vec<(Url, SymbolOccurrence)> {
        if let Some(query_def_id) = query.resolved_def {
            let mut defs = Vec::new();
            for document in documents {
                for symbol in document
                    .symbols
                    .iter()
                    .filter(|occ| occ.is_definition && occ.resolved_def == Some(query_def_id))
                {
                    defs.push((document.uri.clone(), symbol.clone()));
                }
            }

            if !defs.is_empty() {
                return defs;
            }
        }

        let mut defs = Vec::new();
        for document in documents {
            for symbol in document
                .symbols
                .iter()
                .filter(|occ| occ.name == query.name && occ.is_definition)
            {
                defs.push((document.uri.clone(), symbol.clone()));
            }
        }

        if !defs.is_empty() {
            return defs;
        }

        for document in documents {
            if let Some(symbol) = document.symbols.iter().find(|occ| occ.name == query.name) {
                return vec![(document.uri.clone(), symbol.clone())];
            }
        }

        Vec::new()
    }

    fn find_references(
        documents: &[DocumentAnalysis],
        query: &SymbolOccurrence,
        include_declaration: bool,
    ) -> Vec<(Url, SymbolOccurrence)> {
        if let Some(query_def_id) = query.resolved_def {
            let mut refs = Vec::new();
            for document in documents {
                for symbol in document.symbols.iter().filter(|occ| {
                    occ.resolved_def == Some(query_def_id)
                        && (include_declaration || !occ.is_definition)
                }) {
                    refs.push((document.uri.clone(), symbol.clone()));
                }
            }

            if !refs.is_empty() {
                return refs;
            }
        }

        let mut refs = Vec::new();
        for document in documents {
            for symbol in document
                .symbols
                .iter()
                .filter(|occ| occ.name == query.name && (include_declaration || !occ.is_definition))
            {
                refs.push((document.uri.clone(), symbol.clone()));
            }
        }
        refs
    }

    fn find_references_for_rename(
        documents: &[DocumentAnalysis],
        query: &SymbolOccurrence,
    ) -> Vec<(Url, SymbolOccurrence)> {
        let mut refs = Vec::new();
        if let Some(query_def_id) = query.resolved_def {
            for document in documents {
                for symbol in document
                    .symbols
                    .iter()
                    .filter(|occ| occ.resolved_def == Some(query_def_id))
                {
                    refs.push((document.uri.clone(), symbol.clone()));
                }
            }
            return refs;
        }
        for document in documents {
            for symbol in document.symbols.iter().filter(|occ| {
                occ.name == query.name && (occ.resolved_def.is_none() || occ.is_definition)
            }) {
                refs.push((document.uri.clone(), symbol.clone()));
            }
        }
        refs
    }

    fn semantic_token_type_index(kind: TokenKind, prev_kind: Option<TokenKind>) -> Option<u32> {
        if Self::is_keyword_token(kind) {
            return Some(0);
        }

        match kind {
            TokenKind::Ident => match prev_kind {
                Some(TokenKind::Forge) => Some(2),
                Some(TokenKind::Shape)
                | Some(TokenKind::Scroll)
                | Some(TokenKind::Weave)
                | Some(TokenKind::Dual)
                | Some(TokenKind::Type)
                | Some(TokenKind::Alias)
                | Some(TokenKind::Impl)
                | Some(TokenKind::For) => Some(3),
                _ => Some(1),
            },
            TokenKind::Str { .. }
            | TokenKind::InterpolatedStr { .. }
            | TokenKind::ByteStr { .. }
            | TokenKind::Char { .. }
            | TokenKind::Byte { .. } => Some(4),
            TokenKind::Int { .. } | TokenKind::Float => Some(5),
            TokenKind::Comment => Some(6),
            _ if Self::is_operator_token(kind) => Some(7),
            _ => None,
        }
    }

    fn build_semantic_tokens(source: &str, requested_range: Option<Range>) -> Vec<SemanticToken> {
        let tokens = Self::lex_tokens(source);
        let mut absolute_tokens = Vec::<(u32, u32, u32, u32)>::new();

        for (idx, token) in tokens.iter().enumerate() {
            let prev_kind = Self::previous_significant_kind(&tokens, idx);
            let Some(token_type) = Self::semantic_token_type_index(token.kind, prev_kind) else {
                continue;
            };

            let token_range =
                Self::range_from_bytes(source, token.span.lo.0 as usize, token.span.hi.0 as usize);

            if let Some(range) = requested_range {
                if !Self::ranges_overlap(token_range, range) {
                    continue;
                }
            }

            if token_range.start.line != token_range.end.line {
                continue;
            }

            let length = token_range
                .end
                .character
                .saturating_sub(token_range.start.character);

            absolute_tokens.push((
                token_range.start.line,
                token_range.start.character,
                length,
                token_type,
            ));
        }

        absolute_tokens.sort_by_key(|a| (a.0, a.1));

        let mut out = Vec::with_capacity(absolute_tokens.len());
        let mut prev_line = 0u32;
        let mut prev_start = 0u32;
        let mut first = true;

        for (line, start, length, token_type) in absolute_tokens {
            let delta_line = if first { line } else { line - prev_line };
            let delta_start = if first {
                start
            } else if delta_line == 0 {
                start - prev_start
            } else {
                start
            };

            out.push(SemanticToken {
                delta_line,
                delta_start,
                length,
                token_type,
                token_modifiers_bitset: 0,
            });

            prev_line = line;
            prev_start = start;
            first = false;
        }

        out
    }

    fn filter_completion_items_for_position(
        source: &str,
        position: Position,
        context: Option<&CompletionContext>,
        items: Vec<CompletionItem>,
    ) -> Vec<CompletionItem> {
        let offset = Self::position_to_byte(source, position);
        let before = &source[..offset.min(source.len())];
        let prefix_start = before
            .char_indices()
            .rev()
            .find(|&(_, c)| !c.is_ascii_alphanumeric() && c != '_')
            .map_or(0, |(idx, c)| idx + c.len_utf8());
        let prefix = &before[prefix_start..];
        let before_prefix = before[..prefix_start].trim_end();
        let trigger_is_member_or_path = context
            .and_then(|ctx| ctx.trigger_character.as_deref())
            .is_some_and(|ch| ch == ".")
            || before_prefix.ends_with('.')
            || before_prefix.ends_with("::");

        let mut filtered: Vec<CompletionItem> = items
            .into_iter()
            .filter(|item| {
                if trigger_is_member_or_path
                    && (item.kind == Some(CompletionItemKind::KEYWORD)
                        || matches!(item.label.as_str(), "true" | "false" | "nil" | "std"))
                {
                    return false;
                }
                if prefix.is_empty() {
                    true
                } else {
                    item.label
                        .to_ascii_lowercase()
                        .starts_with(&prefix.to_ascii_lowercase())
                }
            })
            .collect();
        if !prefix.is_empty() {
            filtered.sort_by_key(|item| {
                (
                    !item.label.starts_with(prefix),
                    item.sort_text.clone().unwrap_or_else(|| item.label.clone()),
                    item.label.clone(),
                )
            });
        }
        filtered
    }

    fn build_completion_items(
        current_document: &DocumentAnalysis,
        documents: &[DocumentAnalysis],
    ) -> Vec<CompletionItem> {
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        let keyword_items = [
            ("forge", CompletionItemKind::KEYWORD),
            ("shape", CompletionItemKind::KEYWORD),
            ("scroll", CompletionItemKind::KEYWORD),
            ("weave", CompletionItemKind::KEYWORD),
            ("ward", CompletionItemKind::KEYWORD),
            ("draw", CompletionItemKind::KEYWORD),
            ("let", CompletionItemKind::KEYWORD),
            ("given", CompletionItemKind::KEYWORD),
            ("else", CompletionItemKind::KEYWORD),
            ("while", CompletionItemKind::KEYWORD),
            ("flow", CompletionItemKind::KEYWORD),
            ("tide", CompletionItemKind::KEYWORD),
            ("pure", CompletionItemKind::KEYWORD),
            ("branch", CompletionItemKind::KEYWORD),
            ("loop", CompletionItemKind::KEYWORD),
            ("each", CompletionItemKind::KEYWORD),
            ("in", CompletionItemKind::KEYWORD),
            ("break", CompletionItemKind::KEYWORD),
            ("next", CompletionItemKind::KEYWORD),
            ("give", CompletionItemKind::KEYWORD),
            ("impl", CompletionItemKind::KEYWORD),
            ("dual", CompletionItemKind::KEYWORD),
            ("alias", CompletionItemKind::KEYWORD),
            ("echo", CompletionItemKind::KEYWORD),
            ("macro", CompletionItemKind::KEYWORD),
            ("static", CompletionItemKind::KEYWORD),
            ("extern", CompletionItemKind::KEYWORD),
            ("bridge", CompletionItemKind::KEYWORD),
            ("raw", CompletionItemKind::KEYWORD),
            ("zone", CompletionItemKind::KEYWORD),
            ("seek", CompletionItemKind::KEYWORD),
            ("catch", CompletionItemKind::KEYWORD),
            ("sole", CompletionItemKind::KEYWORD),
            ("open", CompletionItemKind::KEYWORD),
            ("hidden", CompletionItemKind::KEYWORD),
            ("pkg", CompletionItemKind::KEYWORD),
            ("as", CompletionItemKind::KEYWORD),
            ("is", CompletionItemKind::KEYWORD),
            ("of", CompletionItemKind::KEYWORD),
            ("and", CompletionItemKind::KEYWORD),
            ("or", CompletionItemKind::KEYWORD),
            ("not", CompletionItemKind::KEYWORD),
            ("comptime", CompletionItemKind::KEYWORD),
            ("for", CompletionItemKind::KEYWORD),
            ("bind", CompletionItemKind::KEYWORD),
            ("type", CompletionItemKind::KEYWORD),
            ("self", CompletionItemKind::KEYWORD),
            ("Self", CompletionItemKind::KEYWORD),
            ("true", CompletionItemKind::CONSTANT),
            ("false", CompletionItemKind::CONSTANT),
            ("nil", CompletionItemKind::CONSTANT),
            ("std", CompletionItemKind::MODULE),
        ];

        for (label, kind) in keyword_items {
            seen.insert(label.to_string());
            items.push(CompletionItem {
                label: label.to_string(),
                kind: Some(kind),
                detail: Some("Izel keyword/module".to_string()),
                ..Default::default()
            });
        }

        let mut ordered_docs: Vec<&DocumentAnalysis> = Vec::with_capacity(documents.len());
        ordered_docs.push(current_document);
        let mut other_docs: Vec<&DocumentAnalysis> = documents
            .iter()
            .filter(|doc| doc.uri != current_document.uri)
            .collect();
        other_docs.sort_by(|a, b| a.uri.as_str().cmp(b.uri.as_str()));
        ordered_docs.extend(other_docs);

        for document in ordered_docs {
            for occ in document.symbols.iter().filter(|occ| occ.is_definition) {
                if !seen.insert(occ.name.clone()) {
                    continue;
                }

                let kind = occ
                    .decl_kind
                    .map(Self::completion_kind_for_decl)
                    .or(Some(CompletionItemKind::VARIABLE));

                let origin = if document.uri == current_document.uri {
                    "current document".to_string()
                } else {
                    Self::uri_label(&document.uri)
                };

                let mut detail = format!("{} from {origin}", Self::decl_kind_label(occ.decl_kind));
                if let Some(ty) = &occ.type_info {
                    detail.push_str(&format!(" : {ty}"));
                }

                items.push(CompletionItem {
                    label: occ.name.clone(),
                    kind,
                    detail: Some(detail),
                    documentation: Some(Documentation::String(format!(
                        "Defined in {}",
                        Self::uri_label(&document.uri)
                    ))),
                    sort_text: Some(if document.uri == current_document.uri {
                        format!("0_{}", occ.name)
                    } else {
                        format!("1_{}", occ.name)
                    }),
                    ..Default::default()
                });
            }
        }

        for (name, sig) in BUILTIN_STD_SIGNATURES {
            if !seen.insert((*name).to_string()) {
                continue;
            }
            items.push(CompletionItem {
                label: (*name).to_string(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some((*sig).to_string()),
                documentation: Some(Documentation::String(format!(
                    "Standard library function: `{sig}`"
                ))),
                sort_text: Some(format!("2_{name}")),
                ..Default::default()
            });
        }

        items.sort_by(|a, b| {
            let left = a.sort_text.as_deref().unwrap_or(&a.label);
            let right = b.sort_text.as_deref().unwrap_or(&b.label);
            left.cmp(right)
        });
        items
    }

    fn builtin_std_signature(name: &str) -> Option<&'static str> {
        BUILTIN_STD_SIGNATURES
            .iter()
            .find(|(fn_name, _)| *fn_name == name)
            .map(|(_, sig)| *sig)
    }

    fn is_ident_byte(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    fn skip_comment_or_literal(bytes: &[u8], mut i: usize) -> Option<usize> {
        let next_is = |idx: usize, expected: u8| bytes.get(idx + 1).copied() == Some(expected);
        match bytes[i] {
            b'/' if next_is(i, b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                Some(i)
            }
            b'/' if next_is(i, b'~') => {
                i += 2;
                let mut comment_depth = 1usize;
                while i < bytes.len() && comment_depth > 0 {
                    if bytes[i] == b'/' && next_is(i, b'~') {
                        comment_depth += 1;
                        i += 2;
                    } else if bytes[i] == b'~' && next_is(i, b'/') {
                        comment_depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                Some(i)
            }
            b'"' | b'\'' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                Some(i)
            }
            _ => None,
        }
    }

    fn find_active_call(source: &str, cursor_byte: usize) -> Option<(String, u32)> {
        let mut end = cursor_byte.min(source.len());
        while !source.is_char_boundary(end) {
            end -= 1;
        }
        let prefix = source.get(..end).unwrap_or("");
        let bytes = prefix.as_bytes();
        let mut stack: Vec<(Option<String>, u32, i32)> = Vec::new();
        let mut i = 0usize;

        while i < bytes.len() {
            let b = bytes[i];

            if let Some(next_i) = Self::skip_comment_or_literal(bytes, i) {
                i = next_i;
                continue;
            }

            match b {
                b'(' => {
                    // Find identifier immediately before '(' (skipping whitespace)
                    let mut end = i;
                    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
                        end -= 1;
                    }
                    let mut start = end;
                    while start > 0 && Self::is_ident_byte(bytes[start - 1]) {
                        start -= 1;
                    }

                    let callee = if start < end {
                        let ident = &prefix[start..end];
                        // Ignore keywords and `forge <name>(` declarations
                        let is_keyword = matches!(
                            ident,
                            "given"
                                | "while"
                                | "for"
                                | "else"
                                | "give"
                                | "branch"
                                | "bind"
                                | "each"
                                | "seek"
                                | "catch"
                                | "zone"
                        );
                        let mut prev_end = start;
                        while prev_end > 0 && bytes[prev_end - 1].is_ascii_whitespace() {
                            prev_end -= 1;
                        }
                        let mut prev_start = prev_end;
                        while prev_start > 0 && Self::is_ident_byte(bytes[prev_start - 1]) {
                            prev_start -= 1;
                        }
                        let is_decl =
                            prev_start < prev_end && &prefix[prev_start..prev_end] == "forge";

                        if !is_keyword && !is_decl {
                            Some(ident.to_string())
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    stack.push((callee, 0, 0));
                }
                b')' => {
                    stack.pop();
                }
                b'[' | b'{' => {
                    if let Some(top) = stack.last_mut() {
                        top.2 += 1;
                    }
                }
                b']' | b'}' => {
                    if let Some(top) = stack.last_mut() {
                        if top.2 > 0 {
                            top.2 -= 1;
                        }
                    }
                }
                b',' => {
                    if let Some(top) = stack.last_mut() {
                        if top.2 == 0 {
                            top.1 += 1;
                        }
                    }
                }
                _ => {}
            }

            i += 1;
        }

        stack
            .into_iter()
            .rev()
            .find_map(|(callee, commas, _)| callee.map(|name| (name, commas)))
    }

    fn extract_local_forge_signature(source: &str, fn_name: &str) -> Option<String> {
        let bytes = source.as_bytes();
        let needle = b"forge";
        let mut i = 0usize;

        while i < bytes.len() {
            if let Some(next_i) = Self::skip_comment_or_literal(bytes, i) {
                i = next_i;
                continue;
            }

            // Check for `forge` keyword at a word boundary
            if i + needle.len() <= bytes.len()
                && &bytes[i..i + needle.len()] == needle
                && (i == 0 || !Self::is_ident_byte(bytes[i - 1]))
                && i + needle.len() < bytes.len()
                && bytes[i + needle.len()].is_ascii_whitespace()
            {
                let kw_start = i;
                let mut idx = i + needle.len();
                i = idx;

                while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }
                let name_start = idx;
                while idx < bytes.len() && Self::is_ident_byte(bytes[idx]) {
                    idx += 1;
                }
                if &source[name_start..idx] != fn_name {
                    continue;
                }

                while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }

                // Allow optional generic parameter list `<...>` before `(`
                if idx < bytes.len() && bytes[idx] == b'<' {
                    let mut angle_depth = 0i32;
                    while idx < bytes.len() {
                        if bytes[idx] == b'<' {
                            angle_depth += 1;
                        } else if bytes[idx] == b'>' && bytes[idx - 1] != b'-' {
                            angle_depth -= 1;
                            if angle_depth == 0 {
                                idx += 1;
                                break;
                            }
                        }
                        idx += 1;
                    }
                    if angle_depth != 0 {
                        continue;
                    }
                    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                        idx += 1;
                    }
                }

                if idx >= bytes.len() || bytes[idx] != b'(' {
                    continue;
                }

                // Match closing ')' (skipping strings, char literals, and comments)
                let mut depth = 0i32;
                while idx < bytes.len() {
                    if let Some(next_idx) = Self::skip_comment_or_literal(bytes, idx) {
                        idx = next_idx;
                        continue;
                    }
                    match bytes[idx] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                idx += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    idx += 1;
                }
                if depth != 0 {
                    continue;
                }

                // Capture optional return type up to '{', newline, `//`, or `/~`
                let mut sig_end = idx;
                while sig_end < bytes.len() {
                    if bytes[sig_end] == b'{' || bytes[sig_end] == b'\n' {
                        break;
                    }
                    if bytes[sig_end] == b'/'
                        && sig_end + 1 < bytes.len()
                        && (bytes[sig_end + 1] == b'/' || bytes[sig_end + 1] == b'~')
                    {
                        break;
                    }
                    sig_end += 1;
                }
                let raw = source[kw_start..sig_end].trim();
                return Some(raw.to_string());
            } else {
                i += 1;
            }
        }

        None
    }

    fn parse_signature_params(signature: &str) -> Vec<ParameterInformation> {
        let Some(open_idx) = signature.find('(') else {
            return Vec::new();
        };
        let sig_bytes = signature.as_bytes();
        let mut depth = 0i32;
        let mut close_idx = None;
        let mut scan = open_idx;
        while scan < sig_bytes.len() {
            if let Some(next_scan) = Self::skip_comment_or_literal(sig_bytes, scan) {
                scan = next_scan;
                continue;
            }
            match sig_bytes[scan] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = Some(scan);
                        break;
                    }
                }
                _ => {}
            }
            scan += 1;
        }
        let Some(close_idx) = close_idx else {
            return Vec::new();
        };

        let inner = signature[open_idx + 1..close_idx].trim();
        if inner.is_empty() {
            return Vec::new();
        }

        let mut params = Vec::new();
        let mut start = 0usize;
        let mut angle_depth = 0i32;
        let mut paren_depth = 0i32;
        let mut bracket_depth = 0i32;
        let inner_bytes = inner.as_bytes();
        let mut idx = 0usize;

        while idx < inner_bytes.len() {
            if let Some(next_idx) = Self::skip_comment_or_literal(inner_bytes, idx) {
                idx = next_idx;
                continue;
            }
            match inner_bytes[idx] {
                b'<' => angle_depth += 1,
                b'>' => {
                    if !(idx > 0 && inner_bytes[idx - 1] == b'-') {
                        angle_depth = (angle_depth - 1).max(0);
                    }
                }
                b'(' => paren_depth += 1,
                b')' => paren_depth = (paren_depth - 1).max(0),
                b'[' => bracket_depth += 1,
                b']' => bracket_depth = (bracket_depth - 1).max(0),
                b',' if angle_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                    let part = inner[start..idx].trim();
                    if !part.is_empty() {
                        params.push(ParameterInformation {
                            label: ParameterLabel::Simple(part.to_string()),
                            documentation: None,
                        });
                    }
                    start = idx + 1;
                }
                _ => {}
            }
            idx += 1;
        }
        let last = inner[start..].trim();
        if !last.is_empty() {
            params.push(ParameterInformation {
                label: ParameterLabel::Simple(last.to_string()),
                documentation: None,
            });
        }
        params
    }

    fn build_signature_help(source: &str, position: Position) -> Option<SignatureHelp> {
        let cursor_byte = Self::position_to_byte(source, position);
        let (callee, active_param) = Self::find_active_call(source, cursor_byte)?;
        let signature = Self::extract_local_forge_signature(source, &callee)
            .or_else(|| Self::builtin_std_signature(&callee).map(str::to_string))?;

        let params = Self::parse_signature_params(&signature);
        let clamped_active = if params.is_empty() {
            None
        } else {
            Some(active_param.min((params.len() - 1) as u32))
        };

        Some(SignatureHelp {
            signatures: vec![SignatureInformation {
                label: signature,
                documentation: None,
                parameters: Some(params),
                active_parameter: clamped_active,
            }],
            active_signature: Some(0),
            active_parameter: clamped_active,
        })
    }

    fn build_hover_markdown(
        symbol: &SymbolOccurrence,
        definitions: &[(Url, SymbolOccurrence)],
    ) -> String {
        let mut lines = vec![format!("**{}**", symbol.name)];
        lines.push(format!("Kind: {}", Self::decl_kind_label(symbol.decl_kind)));

        if let Some(ty) = &symbol.type_info {
            lines.push(format!("Type: {ty}"));
        } else if let Some(sig) = Self::builtin_std_signature(&symbol.name) {
            lines.push(format!("Signature: `{sig}`"));
        }

        if !definitions.is_empty() {
            let listed = definitions
                .iter()
                .take(3)
                .map(|(uri, def)| {
                    format!(
                        "- {}:{}:{}",
                        Self::uri_label(uri),
                        def.range.start.line + 1,
                        def.range.start.character + 1
                    )
                })
                .collect::<Vec<_>>();
            lines.push("Definitions:".to_string());
            lines.extend(listed);

            if definitions.len() > 3 {
                lines.push(format!("- and {} more", definitions.len() - 3));
            }
        }

        lines.join("\n")
    }

    fn build_inlay_hints(source: &str, requested_range: Range) -> Vec<InlayHint> {
        let tokens = Self::lex_tokens(source);
        let cst = izel_parser::Parser::new(tokens.clone(), source.to_string()).parse_source_file();
        let mut resolver = izel_resolve::Resolver::new(None);
        resolver.resolve_source_file(&cst, source);
        let mut typeck = izel_typeck::TypeChecker::with_builtins();
        typeck.span_to_def = resolver.def_ids.clone();
        let ast = izel_ast_lower::Lowerer::new(source).lower_module(&cst);
        typeck.check_ast(&ast);
        let def_ids = resolver
            .def_ids
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut hints = Vec::new();

        for idx in 0..tokens.len() {
            if tokens[idx].kind != TokenKind::Let {
                continue;
            }

            let ident_idx = ((idx + 1)..tokens.len()).find(|i| {
                let kind = tokens[*i].kind;
                Self::is_significant_token(kind) && kind == TokenKind::Ident
            });

            let Some(ident_idx) = ident_idx else {
                continue;
            };

            let next_kind = ((ident_idx + 1)..tokens.len())
                .map(|i| tokens[i].kind)
                .find(|k| Self::is_significant_token(*k));
            if next_kind == Some(TokenKind::Colon) {
                continue;
            }

            let ident_span = tokens[ident_idx].span;
            let ident_range =
                Self::range_from_bytes(source, ident_span.lo.0 as usize, ident_span.hi.0 as usize);
            if !Self::range_contains_position(requested_range, ident_range.start) {
                continue;
            }

            let inferred_ty = def_ids
                .get(&ident_span)
                .and_then(|def_id| typeck.def_types.get(def_id))
                .map(Self::format_type);
            let (label, tooltip) = match inferred_ty {
                Some(ty) => (format!(": {ty}"), format!("Inferred type: {ty}")),
                None => (
                    ": ?".to_string(),
                    "Inferred type unavailable for this binding".to_string(),
                ),
            };

            hints.push(InlayHint {
                position: ident_range.end,
                label: InlayHintLabel::String(label),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: Some(InlayHintTooltip::String(tooltip)),
                padding_left: Some(true),
                padding_right: None,
                data: None,
            });
        }

        hints
    }

    fn is_valid_identifier_name(name: &str) -> bool {
        let mut chars = name.chars();
        let Some(first) = chars.next() else {
            return false;
        };

        if !(first == '_' || first.is_ascii_alphabetic()) {
            return false;
        }

        if !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric()) {
            return false;
        }
        !matches!(
            name,
            "forge"
                | "shape"
                | "scroll"
                | "weave"
                | "ward"
                | "impl"
                | "dual"
                | "alias"
                | "let"
                | "open"
                | "hidden"
                | "given"
                | "else"
                | "loop"
                | "while"
                | "each"
                | "in"
                | "branch"
                | "break"
                | "next"
                | "give"
                | "pure"
                | "draw"
                | "zone"
                | "type"
                | "for"
                | "as"
                | "of"
                | "is"
                | "not"
                | "and"
                | "or"
                | "static"
                | "extern"
                | "comptime"
                | "macro"
                | "echo"
                | "raw"
                | "bridge"
                | "flow"
                | "tide"
                | "seek"
                | "catch"
                | "pkg"
                | "sole"
                | "bind"
                | "true"
                | "false"
                | "nil"
                | "self"
                | "Self"
        )
    }

    fn action_kind_allowed(kind: &CodeActionKind, allowed: &Option<Vec<CodeActionKind>>) -> bool {
        match allowed {
            None => true,
            Some(allowed) => allowed
                .iter()
                .any(|requested| kind.as_str().starts_with(requested.as_str())),
        }
    }

    fn build_code_actions_for_document(
        uri: &Url,
        source: &str,
        params: &CodeActionParams,
    ) -> CodeActionResponse {
        let mut actions = Vec::new();

        let formatted = format_source(source);
        if formatted != source
            && Self::action_kind_allowed(&CodeActionKind::SOURCE_FIX_ALL, &params.context.only)
        {
            let mut edits = HashMap::new();
            edits.insert(
                uri.clone(),
                vec![TextEdit {
                    range: Self::full_document_range(source),
                    new_text: formatted,
                }],
            );

            let action = CodeAction {
                title: "Format document".to_string(),
                kind: Some(CodeActionKind::SOURCE_FIX_ALL),
                edit: Some(WorkspaceEdit {
                    changes: Some(edits),
                    ..Default::default()
                }),
                ..Default::default()
            };
            actions.push(CodeActionOrCommand::CodeAction(action));
        }

        for diagnostic in &params.context.diagnostics {
            if !diagnostic.message.contains("requires an initializer") {
                continue;
            }

            if !Self::action_kind_allowed(&CodeActionKind::QUICKFIX, &params.context.only) {
                continue;
            }

            let mut edits = HashMap::new();
            edits.insert(
                uri.clone(),
                vec![TextEdit {
                    range: Range::new(diagnostic.range.end, diagnostic.range.end),
                    new_text: " = 0".to_string(),
                }],
            );

            let action = CodeAction {
                title: "Insert placeholder initializer".to_string(),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![diagnostic.clone()]),
                edit: Some(WorkspaceEdit {
                    changes: Some(edits),
                    ..Default::default()
                }),
                ..Default::default()
            };
            actions.push(CodeActionOrCommand::CodeAction(action));
        }

        if Self::action_kind_allowed(&CodeActionKind::QUICKFIX, &params.context.only) {
            let mut suggested_modules: HashSet<&'static str> = HashSet::new();
            let drawn_std_modules: HashSet<String> = Self::extract_drawn_std_modules(source)
                .into_iter()
                .collect();
            let source_lines: Vec<&str> = source.lines().collect();
            let last_draw_idx = source_lines
                .iter()
                .enumerate()
                .filter(|(_, line)| Self::parse_draw_any_line(line).is_some())
                .map(|(idx, _)| idx)
                .next_back();

            for diagnostic in &params.context.diagnostics {
                let candidate = Self::extract_unresolved_ident(source, diagnostic);
                let Some(ident) = candidate else {
                    continue;
                };
                let Some(std_mod) = Self::std_module_for_builtin(&ident) else {
                    continue;
                };
                let mod_short = std_mod.strip_prefix("std/").unwrap_or(std_mod);
                let import_stmt = format!("draw {};", std_mod);
                if drawn_std_modules.contains(mod_short) || !suggested_modules.insert(std_mod) {
                    continue;
                }

                let (insert_pos, new_text) = match last_draw_idx {
                    Some(last_idx) => {
                        if last_idx + 1 >= source_lines.len() && !source.ends_with('\n') {
                            let end_col = source_lines[last_idx].encode_utf16().count() as u32;
                            (
                                Position::new(last_idx as u32, end_col),
                                format!("\n{}", import_stmt),
                            )
                        } else {
                            (
                                Position::new((last_idx + 1) as u32, 0),
                                format!("{}\n", import_stmt),
                            )
                        }
                    }
                    None => (Position::new(0, 0), format!("{}\n", import_stmt)),
                };

                let mut edits = HashMap::new();
                edits.insert(
                    uri.clone(),
                    vec![TextEdit {
                        range: Range::new(insert_pos, insert_pos),
                        new_text,
                    }],
                );

                let action = CodeAction {
                    title: format!("Import `{}` (`{}`)", ident, import_stmt),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![diagnostic.clone()]),
                    is_preferred: Some(true),
                    edit: Some(WorkspaceEdit {
                        changes: Some(edits),
                        ..Default::default()
                    }),
                    ..Default::default()
                };
                actions.push(CodeActionOrCommand::CodeAction(action));
            }
        }

        if Self::action_kind_allowed(&CodeActionKind::QUICKFIX, &params.context.only) {
            let mut parser = izel_parser::Parser::new(Self::lex_tokens(source), source.to_string());
            let cst = parser.parse_source_file();
            let ast = izel_ast_lower::Lowerer::new(source).lower_module(&cst);
            for fixit in izel_lint::collect_fixits(&ast, source) {
                let text_edits: Vec<TextEdit> = fixit
                    .edits
                    .iter()
                    .map(|e| TextEdit {
                        range: Self::range_from_bytes(
                            source,
                            e.span.lo.0 as usize,
                            e.span.hi.0 as usize,
                        ),
                        new_text: e.replacement.clone(),
                    })
                    .collect();
                let mut changes = HashMap::new();
                changes.insert(uri.clone(), text_edits);
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("[{}] {}", fixit.code, fixit.title),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(fixit.is_preferred),
                    edit: Some(WorkspaceEdit {
                        changes: Some(changes),
                        ..Default::default()
                    }),
                    ..Default::default()
                }));
            }
        }

        actions
    }

    fn parse_std_module_from_sig(sig: &str) -> Option<&str> {
        let open = sig.rfind("(std/")?;
        let close = sig[open..].find(')')?;
        Some(&sig[open + 1..open + close])
    }

    fn std_module_for_builtin(symbol: &str) -> Option<&'static str> {
        let (_, sig) = BUILTIN_STD_SIGNATURES
            .iter()
            .find(|(name, _)| *name == symbol)?;
        Self::parse_std_module_from_sig(sig)
    }

    fn extract_unresolved_ident(source: &str, diagnostic: &Diagnostic) -> Option<String> {
        let msg_lower = diagnostic.message.to_ascii_lowercase();
        let looks_unresolved = msg_lower.contains("undefined")
            || msg_lower.contains("unresolved")
            || msg_lower.contains("not found")
            || msg_lower.contains("unknown identifier")
            || msg_lower.contains("unknown function");
        if !looks_unresolved {
            return None;
        }

        for delim in ['`', '\'', '"'] {
            let mut search = diagnostic.message.as_str();
            while let Some(start) = search.find(delim) {
                let rest = &search[start + delim.len_utf8()..];
                let Some(end) = rest.find(delim) else {
                    break;
                };
                let ident = rest[..end].trim();
                if !ident.is_empty() && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    return Some(ident.to_string());
                }
                search = &rest[end + delim.len_utf8()..];
            }
        }

        if diagnostic.range.start.line == diagnostic.range.end.line {
            let start_byte = Self::position_to_byte(source, diagnostic.range.start);
            let end_byte = Self::position_to_byte(source, diagnostic.range.end);
            if start_byte < end_byte {
                let slice = &source[start_byte..end_byte];
                let trimmed = slice.trim();
                if !trimmed.is_empty()
                    && trimmed
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    return Some(trimmed.to_string());
                }
            }
        }
        None
    }

    fn lsp_diagnostic_range(labels: &[izel_diagnostics::Label], source: &str) -> Range {
        let mut range = labels
            .first()
            .map(|label| Self::range_from_bytes(source, label.range.start, label.range.end))
            .unwrap_or_else(|| Self::fallback_range(source));

        if range == Range::default() && !source.is_empty() {
            range = Self::fallback_range(source);
        }
        range
    }

    fn collect_error_spans(node: &izel_parser::cst::SyntaxNode, out: &mut Vec<izel_span::Span>) {
        if node.kind == izel_parser::cst::NodeKind::Error {
            out.push(node.span());
            return;
        }
        for child in &node.children {
            if let izel_parser::cst::SyntaxElement::Node(child_node) = child {
                Self::collect_error_spans(child_node, out);
            }
        }
    }

    fn build_diagnostics(source: &str) -> Vec<Diagnostic> {
        let mut diagnostics = vec![];

        let mut parser = izel_parser::Parser::new(Self::lex_tokens(source), source.to_string());
        let cst = parser.parse_source_file();
        let mut err_spans = Vec::new();
        Self::collect_error_spans(&cst, &mut err_spans);
        for err_span in err_spans {
            let range =
                Self::range_from_bytes(source, err_span.lo.0 as usize, err_span.hi.0 as usize);
            diagnostics.push(Diagnostic {
                range,
                severity: Some(DiagnosticSeverity::ERROR),
                code: Some(NumberOrString::String("E0101".to_string())),
                source: Some("izel_parser".to_string()),
                message: "syntax error in source file".to_string(),
                ..Default::default()
            });
        }

        let ast_lowerer = izel_ast_lower::Lowerer::new(source);
        let ast = ast_lowerer.lower_module(&cst);

        let mut typeck = izel_typeck::TypeChecker::with_builtins();
        typeck.check_ast(&ast);

        if !typeck.diagnostics.is_empty() {
            for diag in &typeck.diagnostics {
                let range = Self::lsp_diagnostic_range(&diag.labels, source);
                let code = izel_diagnostics::resolved_code(diag).to_string();

                diagnostics.push(Diagnostic {
                    range,
                    severity: Some(DiagnosticSeverity::ERROR),
                    code: Some(NumberOrString::String(code)),
                    source: Some("izel_typeck".to_string()),
                    message: diag.message.clone(),
                    ..Default::default()
                });
            }
        }

        let lint_diags = izel_lint::default_lint_manager().run(&ast);
        for diag in lint_diags {
            let range = Self::lsp_diagnostic_range(&diag.labels, source);
            diagnostics.push(Diagnostic {
                range,
                severity: Some(DiagnosticSeverity::WARNING),
                code: diag.code.map(NumberOrString::String),
                source: Some("izel_lint".to_string()),
                message: diag.message,
                ..Default::default()
            });
        }

        diagnostics
    }

    async fn validate_document(&self, uri: Url, source: String) {
        let diagnostics = Self::build_diagnostics(&source);

        if let Some(client) = &self.client {
            client.publish_diagnostics(uri, diagnostics, None).await;
        }
    }

    async fn formatting_edits_for_uri(&self, uri: &Url) -> Option<Vec<TextEdit>> {
        let source = self.get_document(uri).await?;
        let formatted = format_source(&source);

        if formatted == source {
            return None;
        }

        Some(vec![TextEdit {
            range: Self::full_document_range(&source),
            new_text: formatted,
        }])
    }
}

impl Backend {
    fn extract_type_identifiers(type_str: &str) -> Vec<String> {
        // Strip internal sentinel/type-variable tokens (`<type-error>`, `T#<id>`, `adt#<id>`)
        // so malformed or partially inferred types still allow AST fallback resolution.
        let cleaned = type_str.replace("<type-error>", " ");
        let mut out = Vec::new();
        let bytes = cleaned.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let tok = &cleaned[start..i];
                // Skip `T#<digits>` / `adt#<digits>` sentinel prefixes.
                if i < bytes.len() && bytes[i] == b'#' && matches!(tok, "T" | "adt") {
                    i += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    continue;
                }
                if !Self::is_builtin_type_keyword(tok) && !out.iter().any(|s| s == tok) {
                    out.push(tok.to_string());
                }
            } else {
                i += 1;
            }
        }
        out
    }

    fn extract_adt_def_ids(type_str: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut rest = type_str;
        while let Some(idx) = rest.find("adt#") {
            let after = &rest[idx + 4..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(id) = digits.parse::<usize>() {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
            rest = after;
        }
        out
    }

    fn is_builtin_type_keyword(ident: &str) -> bool {
        ident.chars().all(|c| c.is_ascii_digit())
            || matches!(
                ident,
                "adt"
                    | "int"
                    | "i8"
                    | "i16"
                    | "i32"
                    | "i64"
                    | "i128"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "u128"
                    | "f32"
                    | "f64"
                    | "bool"
                    | "str"
                    | "void"
                    | "ptr"
                    | "char"
                    | "forge"
                    | "fn"
                    | "with"
                    | "none"
                    | "never"
                    | "zone_alloc"
                    | "predicate"
                    | "pure"
            )
    }

    fn ast_type_base_name(ty: &izel_parser::ast::Type) -> Option<String> {
        match ty {
            izel_parser::ast::Type::Prim(name) => Some(name.clone()),
            izel_parser::ast::Type::Path(segments, _) => segments.last().cloned(),
            izel_parser::ast::Type::Optional(inner)
            | izel_parser::ast::Type::Cascade(inner)
            | izel_parser::ast::Type::Pointer(inner, _)
            | izel_parser::ast::Type::Slice(inner) => Self::ast_type_base_name(inner),
            _ => None,
        }
    }

    fn collect_impl_locations_in_items(
        uri: &Url,
        source: &str,
        items: &[izel_parser::ast::Item],
        symbol_name: &str,
        out: &mut Vec<Location>,
    ) {
        for item in items {
            match item {
                izel_parser::ast::Item::Impl(imp) => {
                    let target_match =
                        Self::ast_type_base_name(&imp.target).as_deref() == Some(symbol_name);
                    let weave_match = imp
                        .weave
                        .as_ref()
                        .and_then(Self::ast_type_base_name)
                        .as_deref()
                        == Some(symbol_name);
                    if target_match || weave_match {
                        out.push(Location {
                            uri: uri.clone(),
                            range: Self::range_from_bytes(
                                source,
                                imp.span.lo.0 as usize,
                                imp.span.hi.0 as usize,
                            ),
                        });
                    }
                    for sub in &imp.items {
                        if let izel_parser::ast::Item::Forge(f) = sub {
                            if f.name == symbol_name {
                                out.push(Location {
                                    uri: uri.clone(),
                                    range: Self::range_from_bytes(
                                        source,
                                        f.name_span.lo.0 as usize,
                                        f.name_span.hi.0 as usize,
                                    ),
                                });
                            }
                        }
                    }
                }
                izel_parser::ast::Item::Ward(ward) => {
                    Self::collect_impl_locations_in_items(
                        uri,
                        source,
                        &ward.items,
                        symbol_name,
                        out,
                    );
                }
                izel_parser::ast::Item::Dual(dual) => {
                    Self::collect_impl_locations_in_items(
                        uri,
                        source,
                        &dual.items,
                        symbol_name,
                        out,
                    );
                }
                izel_parser::ast::Item::Bridge(bridge) => {
                    Self::collect_impl_locations_in_items(
                        uri,
                        source,
                        &bridge.items,
                        symbol_name,
                        out,
                    );
                }
                _ => {}
            }
        }
    }

    fn collect_declared_type_names_for_forge(
        f: &izel_parser::ast::Forge,
        var_name: &str,
        out: &mut Vec<String>,
    ) {
        for param in &f.params {
            if param.name == var_name {
                if let Some(ty_name) = Self::ast_type_base_name(&param.ty) {
                    if !Self::is_builtin_type_keyword(&ty_name) && !out.contains(&ty_name) {
                        out.push(ty_name);
                    }
                }
            }
        }
        if f.name == var_name {
            if let Some(ty_name) = Self::ast_type_base_name(&f.ret_type) {
                if !Self::is_builtin_type_keyword(&ty_name) && !out.contains(&ty_name) {
                    out.push(ty_name);
                }
            }
        }
    }

    fn collect_declared_type_names_for_var(
        items: &[izel_parser::ast::Item],
        var_name: &str,
        out: &mut Vec<String>,
    ) {
        for item in items {
            match item {
                izel_parser::ast::Item::Forge(f) => {
                    Self::collect_declared_type_names_for_forge(f, var_name, out);
                }
                izel_parser::ast::Item::Weave(weave) => {
                    for method in &weave.methods {
                        Self::collect_declared_type_names_for_forge(method, var_name, out);
                    }
                }
                izel_parser::ast::Item::Impl(imp) => {
                    Self::collect_declared_type_names_for_var(&imp.items, var_name, out);
                }
                izel_parser::ast::Item::Ward(ward) => {
                    Self::collect_declared_type_names_for_var(&ward.items, var_name, out);
                }
                izel_parser::ast::Item::Dual(dual) => {
                    Self::collect_declared_type_names_for_var(&dual.items, var_name, out);
                }
                izel_parser::ast::Item::Bridge(bridge) => {
                    Self::collect_declared_type_names_for_var(&bridge.items, var_name, out);
                }
                izel_parser::ast::Item::Alias(alias) if alias.name == var_name => {
                    if let Some(ty_name) = Self::ast_type_base_name(&alias.ty) {
                        if !Self::is_builtin_type_keyword(&ty_name) && !out.contains(&ty_name) {
                            out.push(ty_name);
                        }
                    }
                }
                izel_parser::ast::Item::Static(st) if st.name == var_name => {
                    if let Some(ty_name) = Self::ast_type_base_name(&st.ty) {
                        if !Self::is_builtin_type_keyword(&ty_name) && !out.contains(&ty_name) {
                            out.push(ty_name);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_impl_locations_for_symbol(
        uri: &Url,
        source: &str,
        symbol_name: &str,
        out: &mut Vec<Location>,
    ) {
        let tokens = Self::lex_tokens_with_source_id(source, izel_span::SourceId(0));
        let cst = izel_parser::Parser::new(tokens, source.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(source).lower_module(&cst);
        Self::collect_impl_locations_in_items(uri, source, &module.items, symbol_name, out);
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        self.set_workspace_roots(&params).await;

        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                type_definition_provider: Some(TypeDefinitionProviderCapability::Simple(true)),
                implementation_provider: Some(ImplementationProviderCapability::Simple(true)),
                references_provider: Some(OneOf::Left(true)),
                rename_provider: Some(OneOf::Right(RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                })),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![".".to_string(), ":".to_string()]),
                    work_done_progress_options: Default::default(),
                    all_commit_characters: None,
                    completion_item: None,
                }),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
                    retrigger_characters: Some(vec![",".to_string()]),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                }),
                code_action_provider: Some(CodeActionProviderCapability::Options(
                    CodeActionOptions {
                        code_action_kinds: Some(vec![
                            CodeActionKind::QUICKFIX,
                            CodeActionKind::SOURCE_FIX_ALL,
                        ]),
                        work_done_progress_options: WorkDoneProgressOptions::default(),
                        resolve_provider: Some(false),
                    },
                )),
                inlay_hint_provider: Some(OneOf::Right(InlayHintServerCapabilities::Options(
                    InlayHintOptions {
                        work_done_progress_options: WorkDoneProgressOptions::default(),
                        resolve_provider: Some(false),
                    },
                ))),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            work_done_progress_options: WorkDoneProgressOptions::default(),
                            legend: Self::semantic_legend(),
                            range: Some(true),
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                        },
                    ),
                ),
                document_symbol_provider: Some(OneOf::Left(true)),
                workspace_symbol_provider: Some(OneOf::Left(true)),
                document_highlight_provider: Some(OneOf::Left(true)),
                folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
                selection_range_provider: Some(SelectionRangeProviderCapability::Simple(true)),
                code_lens_provider: Some(CodeLensOptions {
                    resolve_provider: Some(false),
                }),
                call_hierarchy_provider: Some(CallHierarchyServerCapability::Simple(true)),
                document_link_provider: Some(DocumentLinkOptions {
                    resolve_provider: Some(false),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                }),
                document_formatting_provider: Some(OneOf::Left(true)),
                document_range_formatting_provider: Some(OneOf::Left(true)),
                workspace: Some(WorkspaceServerCapabilities {
                    workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                        supported: Some(true),
                        change_notifications: Some(OneOf::Left(true)),
                    }),
                    file_operations: None,
                }),
                ..ServerCapabilities::default()
            },
            ..Default::default()
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        if let Some(client) = &self.client {
            client
                .log_message(MessageType::INFO, "Izel Language Server is initialized!")
                .await;
        }
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        if let Some(client) = &self.client {
            client
                .log_message(
                    MessageType::INFO,
                    format!("Opened file: {}", params.text_document.uri),
                )
                .await;
        }

        let uri = params.text_document.uri;
        let source = params.text_document.text;
        self.upsert_document(uri.clone(), source.clone()).await;
        self.validate_document(uri, source).await;
    }

    async fn did_change(&self, mut params: DidChangeTextDocumentParams) {
        if let Some(change) = params.content_changes.pop() {
            let uri = params.text_document.uri;
            self.upsert_document(uri.clone(), change.text.clone()).await;
            self.validate_document(uri, change.text).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        self.remove_document(&params.text_document.uri).await;

        if let Some(client) = &self.client {
            client
                .publish_diagnostics(params.text_document.uri, vec![], None)
                .await;
        }
    }

    async fn did_change_workspace_folders(&self, params: DidChangeWorkspaceFoldersParams) {
        let mut roots = self.workspace_roots.write().await;

        let removed = params
            .event
            .removed
            .iter()
            .filter_map(|folder| folder.uri.to_file_path().ok())
            .collect::<HashSet<_>>();
        roots.retain(|root| !removed.contains(root));

        for folder in &params.event.added {
            if let Ok(path) = folder.uri.to_file_path() {
                roots.push(path);
            }
        }

        roots.sort();
        roots.dedup();
    }

    async fn did_change_watched_files(&self, params: DidChangeWatchedFilesParams) {
        for change in params.changes {
            if change.uri.path().ends_with(".iz") {
                match change.typ {
                    FileChangeType::DELETED => {
                        self.remove_document(&change.uri).await;
                        if let Some(client) = &self.client {
                            client
                                .publish_diagnostics(change.uri.clone(), Vec::new(), None)
                                .await;
                        }
                    }
                    FileChangeType::CHANGED | FileChangeType::CREATED => {
                        if change.typ == FileChangeType::CHANGED
                            && self.get_document(&change.uri).await.is_some()
                        {
                            continue;
                        }
                        if let Ok(path) = change.uri.to_file_path() {
                            if let Ok(source) = std::fs::read_to_string(path) {
                                self.upsert_document(change.uri.clone(), source.clone())
                                    .await;
                                self.validate_document(change.uri, source).await;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let uri = &params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let documents = self.collect_analyzed_documents(Some(uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == *uri) else {
            return Ok(None);
        };

        let current_source = self.documents.read().await.get(uri).cloned().or_else(|| {
            uri.to_file_path()
                .ok()
                .and_then(|p| std::fs::read_to_string(p).ok())
        });
        if let Some((mod_name, range)) = current_source
            .as_deref()
            .and_then(|src| Self::draw_std_at_position(src, position))
        {
            let roots = self.workspace_roots.read().await.clone();
            if let Some(std_path) = Self::resolve_std_module_path(&roots, Some(uri), &mod_name) {
                let fn_count = std::fs::read_to_string(&std_path)
                    .map(|src| {
                        src.lines()
                            .filter(|l| {
                                let mut ws = l.split_whitespace();
                                matches!(
                                    (ws.next(), ws.next()),
                                    (Some("forge"), Some(_))
                                        | (
                                            Some(
                                                "open"
                                                    | "pure"
                                                    | "flow"
                                                    | "comptime"
                                                    | "hidden"
                                                    | "pkg"
                                            ),
                                            Some("forge")
                                        )
                                )
                            })
                            .count()
                    })
                    .unwrap_or(0);
                let markdown = format!(
                    "**std/{mod_name}**\n\nModule: `{}`\n\nExports: {fn_count} functions",
                    std_path.display()
                );
                return Ok(Some(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: markdown,
                    }),
                    range: Some(range),
                }));
            }
        }

        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let definitions = Self::find_definitions(&documents, &symbol);
        let markdown = Self::build_hover_markdown(&symbol, &definitions);

        Ok(Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value: markdown,
            }),
            range: Some(symbol.range),
        }))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };

        let current_source = self.documents.read().await.get(&uri).cloned().or_else(|| {
            uri.to_file_path()
                .ok()
                .and_then(|p| std::fs::read_to_string(p).ok())
        });
        if let Some((mod_name, _)) = current_source
            .as_deref()
            .and_then(|src| Self::draw_std_at_position(src, position))
        {
            let roots = self.workspace_roots.read().await.clone();
            if let Some(std_path) = Self::resolve_std_module_path(&roots, Some(&uri), &mod_name) {
                if let Ok(std_uri) = Url::from_file_path(&std_path) {
                    return Ok(Some(GotoDefinitionResponse::Array(vec![Location {
                        uri: std_uri,
                        range: Range::new(Position::new(0, 0), Position::new(0, 0)),
                    }])));
                }
            }
        }

        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let locations = Self::find_definitions(&documents, &symbol)
            .into_iter()
            .map(|(def_uri, occ)| Location {
                uri: def_uri,
                range: occ.range,
            })
            .collect::<Vec<_>>();

        if locations.is_empty() {
            Ok(None)
        } else {
            Ok(Some(GotoDefinitionResponse::Array(locations)))
        }
    }

    async fn goto_type_definition(
        &self,
        params: request::GotoTypeDefinitionParams,
    ) -> Result<Option<request::GotoTypeDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };
        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let mut candidate_types: Vec<String> = Vec::new();
        let mut candidate_def_ids: Vec<usize> = Vec::new();
        let mut alias_fallback_names: Vec<String> = Vec::new();
        let mut is_alias_symbol =
            matches!(symbol.decl_kind, Some(DeclKind::Alias | DeclKind::Type));
        if is_alias_symbol {
            alias_fallback_names.push(symbol.name.clone());
        }
        if let Some(ty) = &symbol.type_info {
            for id in Self::extract_adt_def_ids(ty) {
                if !candidate_def_ids.contains(&id) {
                    candidate_def_ids.push(id);
                }
            }
            for ident in Self::extract_type_identifiers(ty) {
                if !candidate_types.contains(&ident) {
                    candidate_types.push(ident);
                }
            }
        }
        // If symbol itself has no direct type_info (e.g. a variable reference), consult its definition.
        for (_, def_occ) in Self::find_definitions(&documents, &symbol) {
            if matches!(def_occ.decl_kind, Some(DeclKind::Type | DeclKind::Alias)) {
                is_alias_symbol = true;
                if !alias_fallback_names.contains(&def_occ.name) {
                    alias_fallback_names.push(def_occ.name.clone());
                }
            }
            if let Some(ty) = &def_occ.type_info {
                for id in Self::extract_adt_def_ids(ty) {
                    if !candidate_def_ids.contains(&id) {
                        candidate_def_ids.push(id);
                    }
                }
                for ident in Self::extract_type_identifiers(ty) {
                    if !candidate_types.contains(&ident) {
                        candidate_types.push(ident);
                    }
                }
            }
        }

        if (candidate_types.is_empty() && candidate_def_ids.is_empty()) || is_alias_symbol {
            let all_sources = self.collect_all_documents(Some(&uri)).await;
            for (_, source) in &all_sources {
                let tokens = Self::lex_tokens_with_source_id(source, izel_span::SourceId(0));
                let cst = izel_parser::Parser::new(tokens, source.clone()).parse_source_file();
                let module = izel_ast_lower::Lowerer::new(source).lower_module(&cst);
                Self::collect_declared_type_names_for_var(
                    &module.items,
                    &symbol.name,
                    &mut candidate_types,
                );
            }
        }
        if candidate_types.is_empty() && candidate_def_ids.is_empty() {
            candidate_types.extend(alias_fallback_names);
        }

        let mut locations: Vec<Location> = Vec::new();
        for doc in &documents {
            for occ in &doc.symbols {
                let matches_def_id = occ
                    .resolved_def
                    .is_some_and(|d| candidate_def_ids.contains(&d.0));
                let matches_name = candidate_types.iter().any(|name| name == &occ.name);
                if occ.is_definition
                    && matches!(occ.decl_kind, Some(DeclKind::Type | DeclKind::Alias))
                    && (matches_def_id || matches_name)
                {
                    let loc = Location {
                        uri: doc.uri.clone(),
                        range: occ.range,
                    };
                    if !locations.contains(&loc) {
                        locations.push(loc);
                    }
                }
            }
        }

        if locations.is_empty() {
            Ok(None)
        } else {
            Ok(Some(request::GotoTypeDefinitionResponse::Array(locations)))
        }
    }

    async fn goto_implementation(
        &self,
        params: request::GotoImplementationParams,
    ) -> Result<Option<request::GotoImplementationResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };
        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let all_sources = self.collect_all_documents(Some(&uri)).await;
        let mut locations: Vec<Location> = Vec::new();
        for (doc_uri, source) in &all_sources {
            Self::collect_impl_locations_for_symbol(doc_uri, source, &symbol.name, &mut locations);
        }

        locations.sort_by(|a, b| {
            (a.uri.as_str(), a.range.start.line, a.range.start.character).cmp(&(
                b.uri.as_str(),
                b.range.start.line,
                b.range.start.character,
            ))
        });
        locations.dedup();

        if locations.is_empty() {
            Ok(None)
        } else {
            Ok(Some(request::GotoImplementationResponse::Array(locations)))
        }
    }

    async fn references(&self, params: ReferenceParams) -> Result<Option<Vec<Location>>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };

        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let locations =
            Self::find_references(&documents, &symbol, params.context.include_declaration)
                .into_iter()
                .map(|(ref_uri, occ)| Location {
                    uri: ref_uri,
                    range: occ.range,
                })
                .collect::<Vec<_>>();

        if locations.is_empty() {
            Ok(None)
        } else {
            Ok(Some(locations))
        }
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> Result<Option<PrepareRenameResponse>> {
        let uri = params.text_document.uri;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };

        let Some(symbol) = Self::symbol_at_position(current_document, params.position) else {
            return Ok(None);
        };

        Ok(Some(PrepareRenameResponse::RangeWithPlaceholder {
            range: symbol.range,
            placeholder: symbol.name,
        }))
    }

    async fn rename(&self, params: RenameParams) -> Result<Option<WorkspaceEdit>> {
        if !Self::is_valid_identifier_name(&params.new_name) {
            return Err(Error::invalid_params(
                "new_name must be a valid ASCII identifier",
            ));
        }

        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };

        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let refs = Self::find_references_for_rename(&documents, &symbol);

        let mut changes: HashMap<Url, Vec<TextEdit>> = HashMap::new();
        for (ref_uri, occ) in refs {
            changes.entry(ref_uri).or_default().push(TextEdit {
                range: occ.range,
                new_text: params.new_name.clone(),
            });
        }

        let edits_count = changes.values().map(|edits| edits.len()).sum::<usize>();

        if edits_count == 0 {
            return Ok(None);
        }

        Ok(Some(WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        }))
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };

        let source = self.get_document(&uri).await.unwrap_or_default();
        let all_items = Self::build_completion_items(current_document, &documents);
        let items = Self::filter_completion_items_for_position(
            &source,
            position,
            params.context.as_ref(),
            all_items,
        );

        if items.is_empty() {
            Ok(None)
        } else {
            Ok(Some(CompletionResponse::Array(items)))
        }
    }

    async fn signature_help(&self, params: SignatureHelpParams) -> Result<Option<SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };
        Ok(Self::build_signature_help(
            &source,
            params.text_document_position_params.position,
        ))
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<CodeActionResponse>> {
        let uri = params.text_document.uri.clone();
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };

        let actions = Self::build_code_actions_for_document(&uri, &source, &params);
        if actions.is_empty() {
            Ok(None)
        } else {
            Ok(Some(actions))
        }
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> Result<Option<Vec<InlayHint>>> {
        let uri = params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };

        let hints = Self::build_inlay_hints(&source, params.range);
        if hints.is_empty() {
            Ok(None)
        } else {
            Ok(Some(hints))
        }
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let uri = params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };

        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: None,
            data: Self::build_semantic_tokens(&source, None),
        })))
    }

    async fn semantic_tokens_range(
        &self,
        params: SemanticTokensRangeParams,
    ) -> Result<Option<SemanticTokensRangeResult>> {
        let uri = params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };

        Ok(Some(SemanticTokensRangeResult::Tokens(SemanticTokens {
            result_id: None,
            data: Self::build_semantic_tokens(&source, Some(params.range)),
        })))
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let uri = params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };
        let mut analyses = Self::analyze_documents(vec![(uri.clone(), source)]);
        let analysis = analyses.remove(0);
        let mut defs: Vec<&SymbolOccurrence> = analysis
            .symbols
            .iter()
            .filter(|sym| sym.is_definition)
            .collect();
        defs.sort_by(|a, b| {
            (a.range.start.line, a.range.start.character, a.name.as_str()).cmp(&(
                b.range.start.line,
                b.range.start.character,
                b.name.as_str(),
            ))
        });

        #[allow(deprecated)]
        let symbols: Vec<DocumentSymbol> = defs
            .into_iter()
            .map(|sym| DocumentSymbol {
                name: sym.name.clone(),
                detail: sym.type_info.clone(),
                kind: decl_kind_to_symbol_kind(sym.decl_kind),
                tags: None,
                deprecated: None,
                range: sym.range,
                selection_range: sym.range,
                children: None,
            })
            .collect();

        Ok(Some(DocumentSymbolResponse::Nested(symbols)))
    }

    async fn symbol(
        &self,
        params: WorkspaceSymbolParams,
    ) -> Result<Option<Vec<SymbolInformation>>> {
        let needle = params.query.trim().to_ascii_lowercase();
        let analyses = self.collect_analyzed_documents(None).await;
        let mut results: Vec<SymbolInformation> = Vec::new();
        for doc in analyses {
            for sym in doc.symbols.into_iter().filter(|s| s.is_definition) {
                if !needle.is_empty() && !sym.name.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                let kind = decl_kind_to_symbol_kind(sym.decl_kind);
                #[allow(deprecated)]
                results.push(SymbolInformation {
                    name: sym.name,
                    kind,
                    tags: None,
                    deprecated: None,
                    location: Location {
                        uri: doc.uri.clone(),
                        range: sym.range,
                    },
                    container_name: None,
                });
            }
        }
        results.sort_by(|a, b| {
            (
                a.name.as_str(),
                a.location.uri.as_str(),
                a.location.range.start.line,
                a.location.range.start.character,
            )
                .cmp(&(
                    b.name.as_str(),
                    b.location.uri.as_str(),
                    b.location.range.start.line,
                    b.location.range.start.character,
                ))
        });
        Ok(Some(results))
    }

    async fn document_highlight(
        &self,
        params: DocumentHighlightParams,
    ) -> Result<Option<Vec<DocumentHighlight>>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let documents = self.collect_analyzed_documents(Some(&uri)).await;
        let Some(current_document) = documents.iter().find(|doc| doc.uri == uri) else {
            return Ok(None);
        };
        let Some(symbol) = Self::symbol_at_position(current_document, position) else {
            return Ok(None);
        };

        let source = {
            let docs = self.documents.read().await;
            docs.get(&uri).cloned().unwrap_or_default()
        };
        let tokens = Self::lex_tokens_with_source_id(&source, izel_span::SourceId(0));
        let mut write_spans: HashSet<u32> = HashSet::new();
        for (idx, token) in tokens.iter().enumerate() {
            if token.kind != TokenKind::Ident {
                continue;
            }
            let next_kind = tokens
                .iter()
                .skip(idx + 1)
                .find(|t| Self::is_significant_token(t.kind))
                .map(|t| t.kind);
            if matches!(
                next_kind,
                Some(
                    TokenKind::Equal
                        | TokenKind::PlusEqual
                        | TokenKind::MinusEqual
                        | TokenKind::StarEqual
                        | TokenKind::SlashEqual
                        | TokenKind::PercentEqual
                )
            ) {
                write_spans.insert(token.span.lo.0);
            }
        }

        let highlights =
            Self::find_references(std::slice::from_ref(current_document), &symbol, true)
                .into_iter()
                .map(|(_, occ)| DocumentHighlight {
                    range: occ.range,
                    kind: Some(
                        if occ.is_definition || write_spans.contains(&occ.span.lo.0) {
                            DocumentHighlightKind::WRITE
                        } else {
                            DocumentHighlightKind::READ
                        },
                    ),
                })
                .collect::<Vec<_>>();

        Ok(Some(highlights))
    }

    async fn folding_range(&self, params: FoldingRangeParams) -> Result<Option<Vec<FoldingRange>>> {
        let source = {
            let docs = self.documents.read().await;
            docs.get(&params.text_document.uri).cloned()
        };
        let Some(source) = source else {
            return Ok(None);
        };

        let mut ranges: Vec<FoldingRange> = Vec::new();
        let mut brace_stack: Vec<u32> = Vec::new();
        let mut comment_run: Option<(u32, u32)> = None;

        let flush_comment_run = |run: &mut Option<(u32, u32)>, out: &mut Vec<FoldingRange>| {
            if let Some((start_line, end_line)) = run.take() {
                if end_line > start_line {
                    out.push(FoldingRange {
                        start_line,
                        start_character: None,
                        end_line,
                        end_character: None,
                        kind: Some(FoldingRangeKind::Comment),
                        collapsed_text: None,
                    });
                }
            }
        };

        let mut lexer = Lexer::new(&source, izel_span::SourceId(0));
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                break;
            }
            match token.kind {
                TokenKind::Comment => {
                    let start_line = Self::byte_to_position(&source, token.span.lo.0 as usize).line;
                    let end_line = Self::byte_to_position(&source, token.span.hi.0 as usize).line;
                    if end_line > start_line {
                        flush_comment_run(&mut comment_run, &mut ranges);
                        ranges.push(FoldingRange {
                            start_line,
                            start_character: None,
                            end_line,
                            end_character: None,
                            kind: Some(FoldingRangeKind::Comment),
                            collapsed_text: None,
                        });
                    } else if let Some((rs, re)) = comment_run {
                        if start_line == re + 1 {
                            comment_run = Some((rs, start_line));
                        } else {
                            flush_comment_run(&mut comment_run, &mut ranges);
                            comment_run = Some((start_line, start_line));
                        }
                    } else {
                        comment_run = Some((start_line, start_line));
                    }
                }
                TokenKind::Whitespace => {}
                TokenKind::OpenBrace => {
                    flush_comment_run(&mut comment_run, &mut ranges);
                    let start_line = Self::byte_to_position(&source, token.span.lo.0 as usize).line;
                    brace_stack.push(start_line);
                }
                TokenKind::CloseBrace => {
                    flush_comment_run(&mut comment_run, &mut ranges);
                    let end_line = Self::byte_to_position(&source, token.span.hi.0 as usize).line;
                    if let Some(start_line) = brace_stack.pop() {
                        if end_line > start_line {
                            ranges.push(FoldingRange {
                                start_line,
                                start_character: None,
                                end_line,
                                end_character: None,
                                kind: Some(FoldingRangeKind::Region),
                                collapsed_text: None,
                            });
                        }
                    }
                }
                _ => {
                    flush_comment_run(&mut comment_run, &mut ranges);
                }
            }
        }
        flush_comment_run(&mut comment_run, &mut ranges);

        ranges.sort_by_key(|r| (r.start_line, r.end_line));
        Ok(Some(ranges))
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        Ok(self
            .formatting_edits_for_uri(&params.text_document.uri)
            .await)
    }

    async fn range_formatting(
        &self,
        params: DocumentRangeFormattingParams,
    ) -> Result<Option<Vec<TextEdit>>> {
        Ok(self
            .formatting_edits_for_uri(&params.text_document.uri)
            .await)
    }

    async fn selection_range(
        &self,
        params: SelectionRangeParams,
    ) -> Result<Option<Vec<SelectionRange>>> {
        let source = {
            let docs = self.documents.read().await;
            docs.get(&params.text_document.uri).cloned()
        };
        let Some(source) = source else {
            return Ok(None);
        };

        let mut token_spans: Vec<(usize, usize)> = Vec::new();
        let mut delim_spans: Vec<(usize, usize)> = Vec::new();
        let mut brace_stack: Vec<usize> = Vec::new();
        let mut paren_stack: Vec<usize> = Vec::new();
        let mut bracket_stack: Vec<usize> = Vec::new();

        let mut lexer = Lexer::new(&source, izel_span::SourceId(0));
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                break;
            }
            let lo = token.span.lo.0 as usize;
            let hi = token.span.hi.0 as usize;
            if token.kind != TokenKind::Whitespace && token.kind != TokenKind::Comment {
                token_spans.push((lo, hi));
            }
            match token.kind {
                TokenKind::OpenBrace => brace_stack.push(lo),
                TokenKind::CloseBrace => {
                    if let Some(open_lo) = brace_stack.pop() {
                        delim_spans.push((open_lo, hi));
                    }
                }
                TokenKind::OpenParen => paren_stack.push(lo),
                TokenKind::CloseParen => {
                    if let Some(open_lo) = paren_stack.pop() {
                        delim_spans.push((open_lo, hi));
                    }
                }
                TokenKind::OpenBracket => bracket_stack.push(lo),
                TokenKind::CloseBracket => {
                    if let Some(open_lo) = bracket_stack.pop() {
                        delim_spans.push((open_lo, hi));
                    }
                }
                _ => {}
            }
        }

        let full_len = source.len();
        let mut results: Vec<SelectionRange> = Vec::with_capacity(params.positions.len());

        for pos in params.positions {
            let offset = Self::position_to_byte(&source, pos).min(full_len);
            let mut candidates: Vec<(usize, usize)> = Vec::new();

            if let Some(&(lo, hi)) = token_spans
                .iter()
                .find(|&&(lo, hi)| offset >= lo && offset <= hi)
            {
                candidates.push((lo, hi));
            } else {
                candidates.push((offset, offset));
            }

            let line_start = source[..offset].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = source[offset..]
                .find('\n')
                .map(|i| offset + i)
                .unwrap_or(full_len);
            candidates.push((line_start, line_end));

            for &(lo, hi) in &delim_spans {
                if offset >= lo && offset <= hi {
                    candidates.push((lo, hi));
                }
            }

            candidates.push((0, full_len));

            candidates.sort_by_key(|&(lo, hi)| (hi.saturating_sub(lo), std::cmp::Reverse(lo)));

            let mut chain: Vec<(usize, usize)> = Vec::new();
            for (lo, hi) in candidates {
                match chain.last().copied() {
                    None => chain.push((lo, hi)),
                    Some((prev_lo, prev_hi)) => {
                        if lo <= prev_lo && hi >= prev_hi && (lo < prev_lo || hi > prev_hi) {
                            chain.push((lo, hi));
                        }
                    }
                }
            }

            let mut current: Option<SelectionRange> = None;
            for (lo, hi) in chain.into_iter().rev() {
                let range = Self::range_from_bytes(&source, lo, hi);
                current = Some(SelectionRange {
                    range,
                    parent: current.map(Box::new),
                });
            }
            if let Some(sel) = current {
                results.push(sel);
            }
        }

        Ok(Some(results))
    }

    async fn code_lens(&self, params: CodeLensParams) -> Result<Option<Vec<CodeLens>>> {
        let (source, all_sources) = {
            let docs = self.documents.read().await;
            let Some(source) = docs.get(&params.text_document.uri).cloned() else {
                return Ok(None);
            };
            let all_sources: Vec<(Url, String)> =
                docs.iter().map(|(u, s)| (u.clone(), s.clone())).collect();
            (source, all_sources)
        };

        let mut decls: Vec<(TokenKind, String, usize, usize)> = Vec::new();
        let mut depth: usize = 0;
        let mut expect_decl: Option<TokenKind> = None;

        let mut lexer = Lexer::new(&source, izel_span::SourceId(0));
        loop {
            let token = lexer.next_token();
            if token.kind == TokenKind::Eof {
                break;
            }
            if token.kind == TokenKind::Whitespace || token.kind == TokenKind::Comment {
                continue;
            }
            match token.kind {
                TokenKind::OpenBrace => {
                    depth += 1;
                    expect_decl = None;
                }
                TokenKind::CloseBrace => {
                    depth = depth.saturating_sub(1);
                    expect_decl = None;
                }
                TokenKind::Forge
                | TokenKind::Shape
                | TokenKind::Scroll
                | TokenKind::Weave
                | TokenKind::Ward
                    if depth == 0 =>
                {
                    expect_decl = Some(token.kind);
                }
                TokenKind::Ident => {
                    if let Some(decl_kind) = expect_decl.take() {
                        let lo = token.span.lo.0 as usize;
                        let hi = token.span.hi.0 as usize;
                        let name = source.get(lo..hi).unwrap_or("").to_string();
                        decls.push((decl_kind, name, lo, hi));
                    }
                }
                _ => {
                    expect_decl = None;
                }
            }
        }

        let mut ident_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut decl_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for (_doc_uri, doc_src) in &all_sources {
            let mut l = Lexer::new(doc_src, izel_span::SourceId(0));
            let mut doc_depth: usize = 0;
            let mut doc_expect_decl = false;
            loop {
                let tok = l.next_token();
                if tok.kind == TokenKind::Eof {
                    break;
                }
                if tok.kind == TokenKind::Whitespace || tok.kind == TokenKind::Comment {
                    continue;
                }
                match tok.kind {
                    TokenKind::OpenBrace => {
                        doc_depth += 1;
                        doc_expect_decl = false;
                    }
                    TokenKind::CloseBrace => {
                        doc_depth = doc_depth.saturating_sub(1);
                        doc_expect_decl = false;
                    }
                    TokenKind::Forge
                    | TokenKind::Shape
                    | TokenKind::Scroll
                    | TokenKind::Weave
                    | TokenKind::Ward
                        if doc_depth == 0 =>
                    {
                        doc_expect_decl = true;
                    }
                    TokenKind::Ident => {
                        let lo = tok.span.lo.0 as usize;
                        let hi = tok.span.hi.0 as usize;
                        let ident = doc_src.get(lo..hi).unwrap_or("").to_string();
                        *ident_counts.entry(ident.clone()).or_insert(0) += 1;
                        if doc_expect_decl {
                            *decl_counts.entry(ident).or_insert(0) += 1;
                            doc_expect_decl = false;
                        }
                    }
                    _ => {
                        doc_expect_decl = false;
                    }
                }
            }
        }

        let mut lenses: Vec<CodeLens> = Vec::new();
        for (decl_kind, name, lo, hi) in decls {
            let range = Self::range_from_bytes(&source, lo, hi);
            let total = ident_counts.get(&name).copied().unwrap_or(0);
            let num_decls = decl_counts.get(&name).copied().unwrap_or(1);
            let refs = total.saturating_sub(num_decls);
            let ref_title = if refs == 1 {
                "1 reference".to_string()
            } else {
                format!("{refs} references")
            };
            lenses.push(CodeLens {
                range,
                command: Some(Command {
                    title: ref_title,
                    command: "izel.showReferences".to_string(),
                    arguments: None,
                }),
                data: None,
            });
            if decl_kind == TokenKind::Forge && name == "main" {
                lenses.push(CodeLens {
                    range,
                    command: Some(Command {
                        title: "▶ Run".to_string(),
                        command: "izel.runFile".to_string(),
                        arguments: None,
                    }),
                    data: None,
                });
            } else if decl_kind == TokenKind::Forge && name.starts_with("test_") {
                lenses.push(CodeLens {
                    range,
                    command: Some(Command {
                        title: "▶ Run Test".to_string(),
                        command: "izel.testFile".to_string(),
                        arguments: None,
                    }),
                    data: None,
                });
            }
        }

        Ok(Some(lenses))
    }

    async fn prepare_call_hierarchy(
        &self,
        params: CallHierarchyPrepareParams,
    ) -> Result<Option<Vec<CallHierarchyItem>>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };
        let Some(line) = source.lines().nth(pos.line as usize) else {
            return Ok(None);
        };
        if pos.character > line.encode_utf16().count() as u32 {
            return Ok(None);
        }
        let byte_off = Self::position_to_byte(&source, pos);
        let mut lexer = Lexer::new(&source, izel_span::SourceId(0));
        let mut target_name = None;
        loop {
            let tok = lexer.next_token();
            if tok.kind == TokenKind::Eof {
                break;
            }
            if tok.kind == TokenKind::Ident {
                let lo = tok.span.lo.0 as usize;
                let hi = tok.span.hi.0 as usize;
                if byte_off >= lo && byte_off <= hi {
                    target_name = Some(source.get(lo..hi).unwrap_or("").to_string());
                    break;
                }
            }
        }
        let Some(target_name) = target_name else {
            return Ok(None);
        };

        let mut docs = self.collect_all_documents(Some(&uri)).await;
        docs.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        let mut local_items = Vec::new();
        let mut workspace_items = Vec::new();
        for (doc_uri, doc_src) in &docs {
            for (name, name_lo, name_hi, decl_lo, decl_hi, _, _) in
                Self::extract_forge_spans(doc_src)
            {
                if name == target_name {
                    let item = Self::make_call_hierarchy_item(
                        doc_uri, doc_src, &name, name_lo, name_hi, decl_lo, decl_hi,
                    );
                    if doc_uri == &uri {
                        local_items.push(item);
                    } else {
                        workspace_items.push(item);
                    }
                }
            }
        }
        let items = if !local_items.is_empty() {
            local_items
        } else {
            workspace_items
        };
        if items.is_empty() {
            Ok(None)
        } else {
            Ok(Some(items))
        }
    }

    async fn incoming_calls(
        &self,
        params: CallHierarchyIncomingCallsParams,
    ) -> Result<Option<Vec<CallHierarchyIncomingCall>>> {
        let target_name = params.item.name;
        let mut docs = self.collect_all_documents(Some(&params.item.uri)).await;
        docs.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        let mut incoming = Vec::new();

        for (doc_uri, doc_src) in &docs {
            for (caller_name, name_lo, name_hi, decl_lo, decl_hi, body_lo, body_hi) in
                Self::extract_forge_spans(doc_src)
            {
                let from_ranges: Vec<Range> =
                    Self::collect_calls_in_span(doc_src, body_lo, body_hi)
                        .into_iter()
                        .filter(|(callee, _, _)| callee == &target_name)
                        .map(|(_, lo, hi)| Self::range_from_bytes(doc_src, lo, hi))
                        .collect();
                if !from_ranges.is_empty() {
                    incoming.push(CallHierarchyIncomingCall {
                        from: Self::make_call_hierarchy_item(
                            doc_uri,
                            doc_src,
                            &caller_name,
                            name_lo,
                            name_hi,
                            decl_lo,
                            decl_hi,
                        ),
                        from_ranges,
                    });
                }
            }
        }

        Ok(Some(incoming))
    }

    async fn outgoing_calls(
        &self,
        params: CallHierarchyOutgoingCallsParams,
    ) -> Result<Option<Vec<CallHierarchyOutgoingCall>>> {
        let caller_uri = params.item.uri;
        let caller_name = params.item.name;
        let caller_sel = params.item.selection_range;
        let mut docs = self.collect_all_documents(Some(&caller_uri)).await;
        docs.sort_by(|a, b| {
            (a.0 != caller_uri)
                .cmp(&(b.0 != caller_uri))
                .then_with(|| a.0.as_str().cmp(b.0.as_str()))
        });

        let Some((_, caller_src)) = docs.iter().find(|(u, _)| *u == caller_uri) else {
            return Ok(Some(Vec::new()));
        };

        let mut decl_map: HashMap<String, CallHierarchyItem> = HashMap::new();
        for (doc_uri, doc_src) in &docs {
            for (name, name_lo, name_hi, decl_lo, decl_hi, _, _) in
                Self::extract_forge_spans(doc_src)
            {
                decl_map.entry(name.clone()).or_insert_with(|| {
                    Self::make_call_hierarchy_item(
                        doc_uri, doc_src, &name, name_lo, name_hi, decl_lo, decl_hi,
                    )
                });
            }
        }

        let caller_spans = Self::extract_forge_spans(caller_src);
        let matched_caller = caller_spans
            .iter()
            .find(|(name, name_lo, name_hi, _, _, _, _)| {
                name == &caller_name
                    && Self::range_from_bytes(caller_src, *name_lo, *name_hi) == caller_sel
            })
            .or_else(|| {
                caller_spans
                    .iter()
                    .find(|(name, _, _, _, _, _, _)| name == &caller_name)
            });

        let mut grouped: HashMap<String, Vec<Range>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        if let Some((_, _, _, _, _, body_lo, body_hi)) = matched_caller {
            for (callee, lo, hi) in Self::collect_calls_in_span(caller_src, *body_lo, *body_hi) {
                if decl_map.contains_key(&callee) {
                    let entry = grouped.entry(callee.clone()).or_insert_with(|| {
                        order.push(callee);
                        Vec::new()
                    });
                    entry.push(Self::range_from_bytes(caller_src, lo, hi));
                }
            }
        }

        let outgoing: Vec<CallHierarchyOutgoingCall> = order
            .into_iter()
            .map(|callee| {
                let to = decl_map[&callee].clone();
                let from_ranges = grouped.remove(&callee).unwrap_or_default();
                CallHierarchyOutgoingCall { to, from_ranges }
            })
            .collect();

        Ok(Some(outgoing))
    }

    async fn document_link(&self, params: DocumentLinkParams) -> Result<Option<Vec<DocumentLink>>> {
        let uri = params.text_document.uri;
        let Some(source) = self.get_document(&uri).await else {
            return Ok(None);
        };
        let roots = self.workspace_roots.read().await.clone();
        let mut links = Vec::new();

        for (line_idx, line) in source.lines().enumerate() {
            let Some((mod_path, (start_col, end_col))) = Self::parse_draw_any_line(line) else {
                continue;
            };
            let range = Range::new(
                Position::new(line_idx as u32, start_col),
                Position::new(line_idx as u32, end_col),
            );
            let norm_path = mod_path.replace("::", "/");
            let clean_path = norm_path.strip_suffix(".iz").unwrap_or(&norm_path);
            let resolved = if let Some(mod_name) = clean_path.strip_prefix("std/") {
                Self::resolve_std_module_path(&roots, Some(&uri), mod_name)
            } else if let Ok(file_path) = uri.to_file_path() {
                file_path.parent().and_then(|dir| {
                    let candidate = dir.join(format!("{clean_path}.iz"));
                    if candidate.is_file() {
                        Some(candidate)
                    } else {
                        None
                    }
                })
            } else {
                None
            };

            if let Some(target_path) = resolved {
                if let Ok(target_uri) = Url::from_file_path(&target_path) {
                    links.push(DocumentLink {
                        range,
                        target: Some(target_uri),
                        tooltip: Some(format!("Open {mod_path}")),
                        data: None,
                    });
                }
            }
        }

        Ok(Some(links))
    }
}

pub async fn run_server() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| Backend::new(Some(client)));
    Server::new(stdin, stdout, socket).serve(service).await;
}

fn run_server_with_runtime(rt_result: std::io::Result<tokio::runtime::Runtime>) {
    match rt_result {
        Ok(rt) => rt.block_on(run_server()),
        Err(err) => eprintln!("failed to start izel_lsp runtime: {err}"),
    }
}

pub fn run_server_sync() {
    run_server_with_runtime(tokio::runtime::Runtime::new());
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn test_uri() -> Url {
        Url::parse("file:///tmp/test.iz").expect("valid test URL")
    }

    fn test_uri_named(name: &str) -> Url {
        Url::parse(&format!("file:///tmp/{name}.iz")).expect("valid named test URL")
    }

    fn hover_text(hover: Hover) -> String {
        if let HoverContents::Markup(markup) = hover.contents {
            markup.value
        } else {
            String::new()
        }
    }

    fn test_backend() -> Backend {
        Backend::new(None)
    }

    fn formatting_options() -> FormattingOptions {
        FormattingOptions {
            tab_size: 4,
            insert_spaces: true,
            properties: HashMap::new(),
            trim_trailing_whitespace: None,
            insert_final_newline: None,
            trim_final_newlines: None,
        }
    }

    #[tokio::test]
    async fn initialize_reports_expected_capabilities() {
        let backend = test_backend();
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize should succeed");

        assert!(matches!(
            init.capabilities.text_document_sync,
            Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL))
        ));
        assert_eq!(
            init.capabilities.hover_provider,
            Some(HoverProviderCapability::Simple(true))
        );
        assert!(init.capabilities.definition_provider.is_some());
        assert!(init.capabilities.references_provider.is_some());
        assert!(init.capabilities.rename_provider.is_some());
        assert!(init.capabilities.code_action_provider.is_some());
        assert!(init.capabilities.inlay_hint_provider.is_some());
        assert!(init.capabilities.semantic_tokens_provider.is_some());
        assert!(init.capabilities.document_formatting_provider.is_some());
        assert!(init
            .capabilities
            .document_range_formatting_provider
            .is_some());

        let trigger_chars = init
            .capabilities
            .completion_provider
            .and_then(|c| c.trigger_characters)
            .unwrap_or_default();
        assert!(trigger_chars.contains(&".".to_string()));
        assert!(trigger_chars.contains(&":".to_string()));
    }

    #[tokio::test]
    async fn did_open_change_and_close_manage_document_state() {
        let backend = test_backend();

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: test_uri(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: "echo { let x }".to_string(),
                },
            })
            .await;

        assert!(backend.get_document(&test_uri()).await.is_some());

        backend
            .did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    uri: test_uri(),
                    version: 2,
                },
                content_changes: vec![TextDocumentContentChangeEvent {
                    range: None,
                    range_length: None,
                    text: "shape Packet {}".to_string(),
                }],
            })
            .await;

        backend
            .did_close(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier { uri: test_uri() },
            })
            .await;

        assert!(backend.get_document(&test_uri()).await.is_none());
    }

    #[tokio::test]
    async fn hover_definition_references_prepare_rename_and_rename_are_callable() {
        let backend = test_backend();
        let source = "forge add(a: i32) -> i32 { give a }\nforge main() -> i32 { let value = add(1); give value }";
        let uri = test_uri();

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: source.to_string(),
                },
            })
            .await;

        let call_offset = source.find("add(1)").expect("call site should exist");
        let call_position = Backend::byte_to_position(source, call_offset + 1);

        let hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("hover should succeed");
        assert!(hover.is_some());

        let definition = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("definition should succeed");
        assert!(definition.is_some());

        let refs = backend
            .references(ReferenceParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            })
            .await
            .expect("references should succeed")
            .expect("references should be present");
        assert!(refs.len() >= 2);

        let prepared = backend
            .prepare_rename(TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position: call_position,
            })
            .await
            .expect("prepare rename should succeed");
        assert!(prepared.is_some());

        let rename_edit = backend
            .rename(RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: call_position,
                },
                new_name: "sum".to_string(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("rename should succeed")
            .expect("rename edits should exist");

        let edits = rename_edit
            .changes
            .and_then(|c| c.get(&uri).cloned())
            .unwrap_or_default();
        assert!(edits.len() >= 2);
    }

    #[tokio::test]
    async fn completion_actions_semantic_tokens_inlay_and_formatting_are_callable() {
        let backend = test_backend();
        let source = "forge main() -> i32 { let x = 1+2; give x }";
        let uri = test_uri();

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: source.to_string(),
                },
            })
            .await;

        let completion = backend
            .completion(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(0, 0),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: None,
            })
            .await
            .expect("completion should succeed");
        assert!(completion.is_some());

        let code_actions = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
                context: CodeActionContext {
                    diagnostics: vec![Diagnostic {
                        range: Range::new(Position::new(0, 10), Position::new(0, 11)),
                        message: "binding requires an initializer".to_string(),
                        ..Default::default()
                    }],
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("code action should succeed");
        assert!(code_actions.is_some());

        let semantic_full = backend
            .semantic_tokens_full(SemanticTokensParams {
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                text_document: TextDocumentIdentifier { uri: uri.clone() },
            })
            .await
            .expect("semantic full should succeed");
        assert!(semantic_full.is_some());

        let semantic_range = backend
            .semantic_tokens_range(SemanticTokensRangeParams {
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: Range::new(Position::new(0, 0), Position::new(0, 40)),
            })
            .await
            .expect("semantic range should succeed");
        assert!(semantic_range.is_some());

        let hints = backend
            .inlay_hint(InlayHintParams {
                work_done_progress_params: WorkDoneProgressParams::default(),
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: Range::new(Position::new(0, 0), Position::new(0, 60)),
            })
            .await
            .expect("inlay hints should succeed");
        assert!(hints.is_some());

        let formatted = backend
            .formatting(DocumentFormattingParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                options: formatting_options(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("formatting should succeed");
        assert!(formatted.is_some());

        let range_formatted = backend
            .range_formatting(DocumentRangeFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                range: Range::new(Position::new(0, 0), Position::new(0, 20)),
                options: formatting_options(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("range formatting should succeed");
        assert!(range_formatted.is_some());
    }

    #[tokio::test]
    async fn cross_file_symbol_queries_and_richer_hover_completion_work() {
        let backend = test_backend();
        let def_uri = test_uri_named("defs");
        let use_uri = test_uri_named("uses");
        let def_source = "forge helper() -> i32 { give 1 }";
        let use_source = "forge main() -> i32 { let value = helper(); give value }";

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: def_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: def_source.to_string(),
                },
            })
            .await;

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: use_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: use_source.to_string(),
                },
            })
            .await;

        let call_offset = use_source
            .find("helper()")
            .expect("helper call should exist in use_source");
        let call_position = Backend::byte_to_position(use_source, call_offset + 1);

        let hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: use_uri.clone(),
                    },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("hover should succeed")
            .expect("hover should return data");
        let hover_text = hover_text(hover);
        assert!(hover_text.contains("helper"));
        assert!(hover_text.contains("Definitions:"));

        let definition = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: use_uri.clone(),
                    },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("definition should succeed")
            .expect("definition should return locations");

        assert!(matches!(
            definition,
            GotoDefinitionResponse::Array(ref items) if items.iter().any(|loc| loc.uri == def_uri)
        ));

        let refs = backend
            .references(ReferenceParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: use_uri.clone(),
                    },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            })
            .await
            .expect("references should succeed")
            .expect("references should return locations");
        assert!(refs.iter().any(|loc| loc.uri == def_uri));
        assert!(refs.iter().any(|loc| loc.uri == use_uri));

        let rename_edit = backend
            .rename(RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: use_uri.clone(),
                    },
                    position: call_position,
                },
                new_name: "helper2".to_string(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("rename should succeed")
            .expect("rename edit should exist");

        let changes = rename_edit.changes.expect("changes should be present");
        assert!(changes.contains_key(&def_uri));
        assert!(changes.contains_key(&use_uri));

        let completion = backend
            .completion(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: use_uri.clone(),
                    },
                    position: Position::new(0, 0),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: None,
            })
            .await
            .expect("completion should succeed")
            .expect("completion should return items");

        assert!(matches!(
            completion,
            CompletionResponse::Array(ref items)
                if items.iter().any(|item| item.label == "helper"
                    && item.detail.as_ref().map(|d| d.contains("from")).unwrap_or(false))
        ));
    }

    #[tokio::test]
    async fn def_id_matching_prioritizes_correct_symbol_over_name_collision() {
        let backend = test_backend();
        let foo1_uri = test_uri_named("foo1");
        let foo2_uri = test_uri_named("foo2");
        let main_uri = test_uri_named("main");

        let foo1_source = "forge helper() -> i32 { give 1 }";
        let foo2_source = "forge helper() -> i32 { give 2 }";
        let main_source = "draw foo1\nforge main() -> i32 { give helper() }";

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: foo1_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: foo1_source.to_string(),
                },
            })
            .await;

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: foo2_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: foo2_source.to_string(),
                },
            })
            .await;

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: main_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: main_source.to_string(),
                },
            })
            .await;

        let call_offset = main_source
            .rfind("helper()")
            .expect("helper call should exist in main_source");
        let call_position = Backend::byte_to_position(main_source, call_offset + 1);

        let definition = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone(),
                    },
                    position: call_position,
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("definition should succeed")
            .expect("definition should return locations");

        assert!(matches!(
            definition,
            GotoDefinitionResponse::Array(ref items)
                if items.iter().any(|loc| loc.uri == foo1_uri)
                    && !items.iter().any(|loc| loc.uri == foo2_uri)
        ));
    }

    #[tokio::test]
    async fn watched_files_and_workspace_folder_changes_update_state() {
        let backend = test_backend();

        let root_a = Url::parse("file:///tmp/workspace-a").expect("valid workspace root A");
        let root_b = Url::parse("file:///tmp/workspace-b").expect("valid workspace root B");

        backend
            .did_change_workspace_folders(DidChangeWorkspaceFoldersParams {
                event: WorkspaceFoldersChangeEvent {
                    added: vec![WorkspaceFolder {
                        uri: root_a.clone(),
                        name: "workspace-a".to_string(),
                    }],
                    removed: vec![],
                },
            })
            .await;

        backend
            .did_change_workspace_folders(DidChangeWorkspaceFoldersParams {
                event: WorkspaceFoldersChangeEvent {
                    added: vec![WorkspaceFolder {
                        uri: root_b,
                        name: "workspace-b".to_string(),
                    }],
                    removed: vec![WorkspaceFolder {
                        uri: root_a,
                        name: "workspace-a".to_string(),
                    }],
                },
            })
            .await;

        let roots = backend.workspace_roots.read().await.clone();
        assert_eq!(roots.len(), 1);

        let watched_uri = test_uri_named("watched");
        backend
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: vec![FileEvent {
                    uri: watched_uri.clone(),
                    typ: FileChangeType::DELETED,
                }],
            })
            .await;

        assert!(backend.get_document(&watched_uri).await.is_none());
    }

    #[test]
    fn build_diagnostics_reports_expected_results() {
        let clean = Backend::build_diagnostics("shape Packet {}");
        assert!(clean.is_empty());

        let linted =
            Backend::build_diagnostics("forge BadName() -> int {\n let ~x = 1\n x = x\n give x\n}");
        assert!(linted
            .iter()
            .any(|d| d.severity == Some(DiagnosticSeverity::WARNING)
                && d.message.contains("snake_case")));
        assert!(linted
            .iter()
            .any(|d| d.severity == Some(DiagnosticSeverity::WARNING)
                && d.message.contains("self-assignment")));

        let bad = Backend::build_diagnostics("echo { let x }");
        assert!(
            bad.iter()
                .any(|d| d.message.contains("requires an initializer")),
            "invalid echo should produce a diagnostic"
        );
        assert!(
            bad.iter().any(|d| d.range != Range::default()),
            "invalid echo should produce mapped source ranges"
        );
    }

    #[tokio::test]
    async fn validate_document_noops_without_client() {
        let backend = test_backend();
        backend
            .validate_document(test_uri(), "shape Ready {}".to_string())
            .await;
    }

    #[tokio::test]
    async fn validate_document_publishes_with_client() {
        let (service, _socket) = LspService::new(|client| Backend::new(Some(client)));

        service
            .inner()
            .validate_document(test_uri(), "echo { let x }".to_string())
            .await;
    }

    #[test]
    fn build_diagnostics_completes_within_100ms_budget() {
        let start = std::time::Instant::now();
        let diags = Backend::build_diagnostics("echo { let x }");
        let elapsed = start.elapsed();
        assert!(!diags.is_empty());
        assert!(
            elapsed < std::time::Duration::from_millis(100),
            "real-time diagnostics took {:?}, expected < 100ms",
            elapsed
        );
    }

    #[tokio::test]
    async fn helpers_and_edge_branches_are_covered() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("izel_lsp_cov_{nonce}"));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let disk_file = root.join("sub").join("mod_a.iz");
        std::fs::write(&disk_file, "forge disk_fn() -> i32 { give 1 }\n").unwrap();
        let active_disk_file = root.join("active_only.txt");
        std::fs::write(&active_disk_file, "forge active_fn() -> i32 { give 2 }\n").unwrap();

        let root_uri = Url::from_directory_path(&root).unwrap();
        let init_params = InitializeParams {
            workspace_folders: Some(vec![WorkspaceFolder {
                uri: root_uri.clone(),
                name: "root".to_string(),
            }]),
            root_uri: Some(root_uri.clone()),
            ..Default::default()
        };
        let roots = Backend::extract_workspace_roots(&init_params);
        assert_eq!(roots.len(), 1);
        assert!(!Backend::should_skip_workspace_dir(Path::new("/")));
        assert!(Backend::should_skip_workspace_dir(&root.join("target")));

        let mut collected = Vec::new();
        Backend::collect_workspace_iz_files(&root, &mut collected, 0);
        Backend::collect_workspace_iz_files(&root, &mut collected, 99);
        Backend::collect_workspace_iz_files(&root.join("missing_dir"), &mut collected, 0);
        assert_eq!(collected.len(), 1);

        let (service, _socket) = LspService::new(|client| Backend::new(Some(client)));
        let backend = service.inner();
        backend.initialize(init_params).await.unwrap();
        backend.initialized(InitializedParams {}).await;
        backend.shutdown().await.unwrap();

        let active_uri = Url::from_file_path(&active_disk_file).unwrap();
        let docs = backend.collect_all_documents(Some(&active_uri)).await;
        assert!(docs.iter().any(|(u, _)| u == &active_uri));

        assert_eq!(Backend::fallback_range(""), Range::default());
        assert_eq!(
            Backend::source_slice(
                "abc",
                &Token::new(
                    TokenKind::Ident,
                    izel_span::Span::new(
                        izel_span::BytePos(2),
                        izel_span::BytePos(1),
                        izel_span::SourceId(0)
                    )
                )
            ),
            ""
        );

        for kind in [
            TokenKind::Shape,
            TokenKind::Scroll,
            TokenKind::Weave,
            TokenKind::Type,
            TokenKind::Impl,
            TokenKind::For,
            TokenKind::Ward,
            TokenKind::Let,
            TokenKind::Macro,
            TokenKind::Alias,
        ] {
            let dk = Backend::declaration_kind_from_prev(Some(kind)).unwrap();
            let _ = Backend::completion_kind_for_decl(dk);
            let _ = Backend::decl_kind_label(Some(dk));
        }
        assert_eq!(Backend::decl_kind_label(None), "symbol");

        let effects = vec![
            Effect::IO,
            Effect::Net,
            Effect::Alloc,
            Effect::Panic,
            Effect::Unsafe,
            Effect::Time,
            Effect::Rand,
            Effect::Env,
            Effect::Ffi,
            Effect::Thread,
            Effect::Mut,
            Effect::Pure,
            Effect::User("Custom".to_string()),
        ];
        for e in &effects {
            let _ = Backend::format_effect(e);
        }
        assert_eq!(
            Backend::format_effect_set(&EffectSet::Concrete(vec![])),
            "pure"
        );
        assert_eq!(
            Backend::format_effect_set(&EffectSet::Var(1)),
            "effect_var#1"
        );
        assert_eq!(
            Backend::format_effect_set(&EffectSet::Row(
                vec![Effect::IO],
                Box::new(EffectSet::Param("E".to_string()))
            )),
            "io | E"
        );

        for prim in [
            PrimType::I8,
            PrimType::I16,
            PrimType::I32,
            PrimType::I64,
            PrimType::I128,
            PrimType::U8,
            PrimType::U16,
            PrimType::U32,
            PrimType::U64,
            PrimType::U128,
            PrimType::F32,
            PrimType::F64,
            PrimType::Bool,
            PrimType::Str,
            PrimType::Void,
            PrimType::None,
            PrimType::Never,
            PrimType::ZoneAllocator,
        ] {
            let _ = Backend::format_type(&Type::Prim(prim));
        }
        for ty in [
            Type::Adt(izel_resolve::DefId(1)),
            Type::Optional(Box::new(Type::Prim(PrimType::I32))),
            Type::Cascade(Box::new(Type::Prim(PrimType::I32))),
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                true,
                izel_typeck::type_system::Lifetime::Static,
            ),
            Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
            Type::Var(2),
            Type::Param("T".to_string()),
            Type::Static(vec![("a".to_string(), Type::Prim(PrimType::Bool))]),
            Type::Assoc(Box::new(Type::Param("T".to_string())), "Item".to_string()),
            Type::Witness(Box::new(Type::Prim(PrimType::I32))),
            Type::BuiltinWitness(BuiltinWitness::NonZero, Box::new(Type::Prim(PrimType::I32))),
            Type::BuiltinWitness(
                BuiltinWitness::InBounds,
                Box::new(Type::Prim(PrimType::I32)),
            ),
            Type::BuiltinWitness(BuiltinWitness::Sorted, Box::new(Type::Prim(PrimType::I32))),
            Type::Predicate(izel_parser::ast::Expr::Literal(
                izel_parser::ast::Literal::Bool(true),
            )),
            Type::Slice(Box::new(Type::Prim(PrimType::I32))),
            Type::Error,
        ] {
            let _ = Backend::format_type(&ty);
        }

        assert_eq!(
            Backend::uri_label(&Url::parse("untitled:doc").unwrap()),
            "untitled:doc"
        );
        assert_eq!(Backend::uri_label(&Url::parse("file:///").unwrap()), "/");

        // Cyclic draw modules for analyze_documents + symbol lookup edges
        let cyc_a = Url::parse("file:///tmp/cyc_a.iz").unwrap();
        let cyc_b = Url::parse("file:///tmp/cyc_b.iz").unwrap();
        let analyzed = Backend::analyze_documents(vec![
            (
                cyc_a.clone(),
                "draw cyc_b\nforge alpha() -> i32 { give beta() }".to_string(),
            ),
            (
                cyc_b.clone(),
                "draw cyc_a\nforge beta() -> i32 { give alpha() }".to_string(),
            ),
        ]);
        assert_eq!(analyzed.len(), 2);
        assert!(Backend::symbol_at_position(&analyzed[0], Position::new(0, 0)).is_none());
        let alpha_occ = analyzed[0]
            .symbols
            .iter()
            .find(|s| s.name == "alpha")
            .unwrap()
            .clone();
        assert!(!Backend::find_definitions(&analyzed, &alpha_occ).is_empty());
        assert!(!Backend::find_references(&analyzed, &alpha_occ, true).is_empty());

        let unknown_occ = SymbolOccurrence {
            name: "never_defined".to_string(),
            span: izel_span::Span::dummy(),
            resolved_def: Some(izel_resolve::DefId(999999)),
            range: Range::default(),
            is_definition: false,
            decl_kind: None,
            type_info: None,
        };
        assert!(Backend::find_definitions(&analyzed, &unknown_occ).is_empty());
        let mut ref_only_occ = alpha_occ.clone();
        ref_only_occ.resolved_def = None;
        let only_uses = vec![DocumentAnalysis {
            uri: cyc_a.clone(),
            symbols: vec![SymbolOccurrence {
                is_definition: false,
                resolved_def: None,
                ..alpha_occ.clone()
            }],
        }];
        assert_eq!(
            Backend::find_definitions(&only_uses, &ref_only_occ).len(),
            1
        );

        // Semantic tokens: impl/for, char/byte, float, comment, operators, unknown, multiline, range filter
        let sem_src = "/* multi\nline */\nforge f() {\n  impl X for Y {} let c = 'a' let n = 1.5 + 2 // cmt\n}";
        let sem_tokens = Backend::build_semantic_tokens(
            sem_src,
            Some(Range::new(Position::new(2, 0), Position::new(4, 1))),
        );
        assert!(!sem_tokens.is_empty());
        assert!(Backend::semantic_token_type_index(TokenKind::Whitespace, None).is_none());

        // Hover with > 3 definitions
        let many_defs: Vec<(Url, SymbolOccurrence)> = (0..4)
            .map(|i| (test_uri_named(&format!("d{i}")), alpha_occ.clone()))
            .collect();
        let hover_md = Backend::build_hover_markdown(&alpha_occ, &many_defs);
        assert!(hover_md.contains("and 1 more"));

        // Inlay hints: let with colon, let without ident, out of range
        let hints = Backend::build_inlay_hints(
            "let a: i32 = 1\nlet b = 2\nlet ",
            Range::new(Position::new(0, 0), Position::new(1, 0)),
        );
        assert!(hints.is_empty());

        let inferred_hints = Backend::build_inlay_hints(
            "forge main() { let x = 42; }",
            Range::new(Position::new(0, 0), Position::new(0, 40)),
        );
        assert_eq!(inferred_hints.len(), 1);
        assert!(matches!(
            inferred_hints[0].label,
            InlayHintLabel::String(ref s) if s == ": i32"
        ));

        let fallback_hints = Backend::build_inlay_hints(
            "let y",
            Range::new(Position::new(0, 0), Position::new(0, 10)),
        );
        assert_eq!(fallback_hints.len(), 1);
        assert!(matches!(
            fallback_hints[0].label,
            InlayHintLabel::String(ref s) if s == ": ?"
        ));

        assert!(!Backend::is_valid_identifier_name(""));
        assert!(!Backend::is_valid_identifier_name("1abc"));

        let action_params = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: cyc_a.clone() },
            range: Range::default(),
            context: CodeActionContext {
                diagnostics: vec![
                    Diagnostic {
                        message: "other error".to_string(),
                        ..Default::default()
                    },
                    Diagnostic {
                        message: "requires an initializer".to_string(),
                        ..Default::default()
                    },
                ],
                only: Some(vec![CodeActionKind::REFACTOR]),
                trigger_kind: None,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        };
        let filtered_actions =
            Backend::build_code_actions_for_document(&cyc_a, "let   x=1", &action_params);
        assert!(filtered_actions.is_empty());

        // formatting_edits_for_uri when already formatted
        let no_client_backend = test_backend();
        let fmt_uri = test_uri_named("already_fmt");
        let clean_src = format_source("forge ok() {}\n");
        no_client_backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: fmt_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: clean_src,
                },
            })
            .await;
        assert!(no_client_backend
            .formatting_edits_for_uri(&fmt_uri)
            .await
            .is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_lsp_remaining_line_coverage() {
        // hover_markdown else branch
        let scalar_hover = Hover {
            contents: HoverContents::Scalar(MarkedString::String("plain".to_string())),
            range: None,
        };
        assert_eq!(hover_text(scalar_hover), "");

        // initialize with non-file workspace_folders & root_uri (lines 95, 102)
        let backend = Backend::new(None);
        let _ = backend
            .initialize(InitializeParams {
                workspace_folders: Some(vec![WorkspaceFolder {
                    uri: Url::parse("https://example.com/ws").unwrap(),
                    name: "ws".to_string(),
                }]),
                root_uri: Some(Url::parse("https://example.com/root").unwrap()),
                ..Default::default()
            })
            .await
            .unwrap();

        // collect_workspace_iz_files MAX_FILES limit (line 136)
        let tmp = std::env::temp_dir().join(format!(
            "izel-lsp-cov-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let valid_file = tmp.join("valid.iz");
        let invalid_utf8_file = tmp.join("bad_utf8.iz");
        let dup_dir_a = tmp.join("a");
        let dup_dir_b = tmp.join("b");
        std::fs::create_dir_all(&dup_dir_a).unwrap();
        std::fs::create_dir_all(&dup_dir_b).unwrap();
        std::fs::write(&valid_file, "forge f() -> i32 { 1 }").unwrap();
        std::fs::write(&invalid_utf8_file, b"\xff\xfe\x00").unwrap();
        std::fs::write(dup_dir_a.join("dup.iz"), "forge a_fn() -> i32 { 1 }").unwrap();
        std::fs::write(dup_dir_b.join("dup.iz"), "forge b_fn() -> i32 { 2 }").unwrap();

        let mut capped = vec![PathBuf::from("dummy.iz"); 4000];
        Backend::collect_workspace_iz_files(&tmp, &mut capped, 0);
        assert_eq!(capped.len(), 4000);
        let mut almost_capped = vec![PathBuf::from("dummy.iz"); 3999];
        Backend::collect_workspace_iz_files(&tmp, &mut almost_capped, 0);
        assert_eq!(almost_capped.len(), 4000);

        // collect_workspace_documents with relative root (169), already-open file (172), bad utf8 (176), active_uri on disk (184, 185, 187)
        let rel_dir = PathBuf::from("relative_cov_dir");
        std::fs::create_dir_all(&rel_dir).unwrap();
        std::fs::write(rel_dir.join("rel.iz"), "forge rel_fn() -> i32 { 1 }").unwrap();
        *backend.workspace_roots.write().await = vec![rel_dir.clone(), tmp.clone()];
        let valid_uri = Url::from_file_path(&valid_file).unwrap();
        backend
            .documents
            .write()
            .await
            .insert(valid_uri.clone(), "forge f() -> i32 { 2 }".to_string());
        let dup_a_uri = Url::from_file_path(dup_dir_a.join("dup.iz")).unwrap();
        let docs = backend.collect_all_documents(Some(&dup_a_uri)).await;
        assert!(!docs.is_empty());

        // active_uri not in merged and not in workspace_roots (184)
        let extra_file = std::env::temp_dir().join(format!(
            "izel-lsp-extra-{}.iz",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&extra_file, "forge extra() -> i32 { 3 }").unwrap();
        let extra_uri = Url::from_file_path(&extra_file).unwrap();
        let docs2 = backend.collect_all_documents(Some(&extra_uri)).await;
        assert!(docs2.iter().any(|(u, _)| u == &extra_uri));
        let _ = backend
            .collect_all_documents(Some(&Url::parse("https://example.com/a.iz").unwrap()))
            .await;
        let _ = backend
            .collect_all_documents(Some(&Url::from_file_path(tmp.join("missing.iz")).unwrap()))
            .await;
        let _ = backend.collect_all_documents(Some(&valid_uri)).await;
        let _ = backend.collect_all_documents(None).await;
        let _ = std::fs::remove_file(&extra_file);
        let _ = std::fs::remove_dir_all(&rel_dir);

        // module_name_from_uri edge cases (607, 615, 621)
        assert!(
            Backend::module_name_for_uri(&Url::parse("file:///").unwrap(), 7)
                .starts_with("module_7")
        );
        assert_eq!(
            Backend::module_name_for_uri(&Url::parse("file:///my-mod.iz").unwrap(), 1),
            "my_mod"
        );
        assert_eq!(
            Backend::module_name_for_uri(&Url::parse("file:///---.iz").unwrap(), 3),
            "___"
        );

        // extract_draw_dependencies with non-ident after draw (651) and existing module (648)
        let mut mod_names = std::collections::HashSet::new();
        mod_names.insert("helper".to_string());
        let deps = Backend::draw_dependencies(
            "draw helper;
draw unknown_mod;
draw 123;",
            &mod_names,
        );
        assert!(deps.contains("helper"));

        // analyze_documents empty (663), duplicate module names (691), cross-file def_id/type_info (797, 798, 820)
        assert!(Backend::analyze_documents(Vec::new()).is_empty());
        let mod_a_uri = Url::parse("file:///ws/a/dup.iz").unwrap();
        let mod_b_uri = Url::parse("file:///ws/b/dup.iz").unwrap();
        let mod_c_uri = Url::parse("file:///ws/main.iz").unwrap();
        let analyses = Backend::analyze_documents(vec![
            (
                mod_a_uri.clone(),
                "type MyAlias = i32;\nforge helper_fn(x: i32) -> i32 { x }".to_string(),
            ),
            (
                mod_b_uri.clone(),
                "forge other_fn() -> i32 { 1 }".to_string(),
            ),
            (
                mod_c_uri.clone(),
                "draw dup;
forge use_it() -> i32 { helper_fn(1) }"
                    .to_string(),
            ),
        ]);
        assert_eq!(analyses.len(), 3);

        // symbol_at_position at character 0 (851) and right after identifier (853..857)
        let sym_doc = &analyses[0];
        assert!(Backend::symbol_at_position(sym_doc, Position::new(0, 0)).is_none());
        let after_fn = Backend::symbol_at_position(sym_doc, Position::new(0, 15));
        assert!(after_fn.is_some());

        // semantic_tokens with skipped token, multiline token, and requested_range (983, 996)
        let sem_src = "forge foo() -> i32 {\n    let s = \"line1\nline2\";\n    1\n}";
        let sem_toks = Backend::build_semantic_tokens(sem_src, None);
        assert!(!sem_toks.is_empty());

        // completion_items with duplicate symbols (1086) and typed symbols (1103)
        let comp = Backend::build_completion_items(&analyses[2], &analyses);
        assert!(!comp.is_empty());
        let mut dup_doc = analyses[2].clone();
        dup_doc.symbols.push(SymbolOccurrence {
            name: "dup_sym".to_string(),
            decl_kind: None,
            is_definition: true,
            range: Range::default(),
            span: izel_span::Span::dummy(),
            resolved_def: None,
            type_info: None,
        });
        dup_doc.symbols.push(SymbolOccurrence {
            name: "dup_sym".to_string(),
            decl_kind: None,
            is_definition: true,
            range: Range::default(),
            span: izel_span::Span::dummy(),
            resolved_def: None,
            type_info: None,
        });
        let _ = Backend::build_completion_items(&dup_doc, &[dup_doc.clone()]);
        assert!(Backend::semantic_token_type_index(TokenKind::Whitespace, None).is_none());

        // build_hover_markdown with > 3 definitions (1161)
        let occ = sym_doc.symbols[0].clone();
        let defs = vec![
            (mod_a_uri.clone(), occ.clone()),
            (mod_b_uri.clone(), occ.clone()),
            (mod_c_uri.clone(), occ.clone()),
            (mod_a_uri.clone(), occ.clone()),
        ];
        let md = Backend::build_hover_markdown(&occ, &defs);
        assert!(md.contains("and 1 more"));
        let md_empty = Backend::build_hover_markdown(&occ, &[]);
        assert!(!md_empty.contains("Definitions:"));
        let md_one = Backend::build_hover_markdown(&occ, &defs[..1]);
        assert!(!md_one.contains("and "));

        // lsp_diagnostic_range with label at 0..0 on non-empty source
        let lbl = izel_diagnostics::Label::primary(izel_span::SourceId(0), 0..0);
        let r = Backend::lsp_diagnostic_range(&[lbl], "forge x() -> i32 { 1 }");
        assert_ne!(r, Range::default());

        // references with include_declaration=false and 0 usages (line 910)
        let refs_empty = backend
            .references(ReferenceParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: valid_uri.clone(),
                    },
                    position: Position::new(0, 7),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
                context: ReferenceContext {
                    include_declaration: false,
                },
            })
            .await
            .unwrap();
        assert!(refs_empty.is_none() || refs_empty.as_ref().map(|v| v.is_empty()).unwrap_or(false));

        // semantic_tokens with comma/parens/braces to hit None in semantic_token_type_index
        let _ =
            Backend::build_semantic_tokens("forge f(a: i32, b: i32) -> i32 { a << 1 += 2 }", None);

        // run_server_with_runtime Err branch (1767) and run_server EOF via child process (1757..1769)
        run_server_with_runtime(Err(std::io::Error::other("simulated runtime failure")));
        if std::env::var_os("IZEL_LSP_TEST_RUN_SERVER").is_none() {
            let exe = std::env::current_exe().unwrap();
            let status = std::process::Command::new(exe)
                .env("IZEL_LSP_TEST_RUN_SERVER", "1")
                .arg("--exact")
                .arg("tests::test_lsp_run_server_subprocess_eof")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_lsp_run_server_subprocess_eof() {
        if std::env::var_os("IZEL_LSP_TEST_RUN_SERVER").is_some() {
            run_server_sync();
        }
    }

    #[test]
    fn hover_markdown_surfaces_std_collections_and_str_signatures() {
        let sym = SymbolOccurrence {
            name: "vec_new".to_string(),
            range: Range::default(),
            is_definition: false,
            decl_kind: None,
            type_info: None,
            resolved_def: None,
            span: izel_span::Span::dummy(),
        };
        let md = Backend::build_hover_markdown(&sym, &[]);
        assert!(md.contains("forge vec_new(cap: int) -> ptr (std/collections)"));
        assert!(Backend::builtin_std_signature("utf8_char_count").is_some());
        assert!(Backend::builtin_std_signature("env_free_str").is_some());
        assert!(Backend::builtin_std_signature("env_get").is_some());
        assert!(Backend::builtin_std_signature("env_set_ok").is_some());
        assert!(Backend::builtin_std_signature("env_unset_ok").is_some());
        assert!(Backend::builtin_std_signature("env_cwd").is_some());
        assert!(Backend::builtin_std_signature("path_is_sep").is_some());
        assert!(Backend::builtin_std_signature("path_is_rel").is_some());
        assert!(Backend::builtin_std_signature("path_trimmed_len").is_some());
        assert!(Backend::builtin_std_signature("path_basename_offset").is_some());
        assert!(Backend::builtin_std_signature("fnv1a_32_init").is_some());
        assert!(Backend::builtin_std_signature("fnv1a_32_step").is_some());
        assert!(Backend::builtin_std_signature("fnv1a_32_str").is_some());
        assert!(Backend::builtin_std_signature("map_put_str").is_some());
        assert!(Backend::builtin_std_signature("time_now_secs").is_some());
        assert!(Backend::builtin_std_signature("time_mono_ms").is_some());
        assert!(Backend::builtin_std_signature("time_elapsed_us").is_some());
        assert!(Backend::builtin_std_signature("rand_seed").is_some());
        assert!(Backend::builtin_std_signature("rand_range").is_some());
        assert!(Backend::builtin_std_signature("xorshift32_next").is_some());
        assert!(Backend::builtin_std_signature("json_is_valid").is_some());
        assert!(Backend::builtin_std_signature("json_get_int_or").is_some());
        assert!(Backend::builtin_std_signature("json_object_len").is_some());
        assert!(Backend::builtin_std_signature("unknown_fn_xyz").is_none());
    }

    #[test]
    fn completion_includes_live_std_functions_and_respects_local_precedence() {
        let uri = Url::parse("file:///tmp/std_comp.iz").unwrap();
        let src = "forge time_mono_ms() -> i64 { give 0 }\nforge main() -> int { give 0 }\n";
        let analyses = Backend::analyze_documents(vec![(uri.clone(), src.to_string())]);
        let items = Backend::build_completion_items(&analyses[0], &analyses);

        // Local definition shadows builtin std entry (no duplicate)
        let mono_items: Vec<_> = items.iter().filter(|i| i.label == "time_mono_ms").collect();
        assert_eq!(mono_items.len(), 1);
        assert!(mono_items[0]
            .detail
            .as_deref()
            .unwrap_or("")
            .contains("current document"));

        // Unshadowed std/time, std/rand, std/json functions appear with FUNCTION kind
        for name in [
            "time_now_secs",
            "rand_range",
            "json_get_int_or",
            "path_depth",
            "fnv1a_32_str",
        ] {
            let item = items
                .iter()
                .find(|i| i.label == name)
                .unwrap_or_else(|| panic!("expected completion item for {name}"));
            assert_eq!(item.kind, Some(CompletionItemKind::FUNCTION));
            assert!(item.detail.as_deref().unwrap_or("").contains(name));
        }
    }

    #[test]
    fn signature_help_tracks_active_parameter_for_std_nested_and_local_calls() {
        // 1. std/json 3-arg call on 3rd parameter (index 2)
        let src = "forge main() -> int {\n    let v = json_get_int_or(\"{\\\"a\\\":1}\", \"a\", 9)\n    give v\n}\n";
        let help = Backend::build_signature_help(src, Position::new(1, 47)).expect("sig help");
        assert_eq!(help.active_signature, Some(0));
        assert_eq!(help.active_parameter, Some(2));
        let sig = &help.signatures[0];
        assert_eq!(
            sig.label,
            "forge json_get_int_or(s: str, key: str, default_val: int) -> int (std/json)"
        );
        let params = sig.parameters.as_ref().unwrap();
        assert_eq!(params.len(), 3);

        // 2. Nested call: inside inner call vs outer call 2nd param
        let nested = "forge main() -> int {\n    let r = rand_range(time_secs_to_ms(1), 100)\n    give 0\n}\n";
        let inner = Backend::build_signature_help(nested, Position::new(1, 40)).expect("inner");
        assert!(inner.signatures[0].label.contains("time_secs_to_ms"));
        assert_eq!(inner.active_parameter, Some(0));

        let outer = Backend::build_signature_help(nested, Position::new(1, 46)).expect("outer");
        assert!(outer.signatures[0].label.contains("rand_range"));
        assert_eq!(outer.active_parameter, Some(1));

        // 3. String literal containing commas and parens does not confuse active param
        let quoted = "forge main() -> int {\n    let idx = json_find_key_value(\"a,b(c)\", \"k\")\n    give idx\n}\n";
        let qhelp = Backend::build_signature_help(quoted, Position::new(1, 46)).expect("quoted");
        assert!(qhelp.signatures[0].label.contains("json_find_key_value"));
        assert_eq!(qhelp.active_parameter, Some(1));

        // 4. Local forge signature fallback
        let local = "forge add_pair(x: i32, y: i32) -> i32 { give x + y }\nforge main() -> int {\n    give add_pair(1, 2)\n}\n";
        let lhelp = Backend::build_signature_help(local, Position::new(2, 21)).expect("local");
        assert_eq!(
            lhelp.signatures[0].label,
            "forge add_pair(x: i32, y: i32) -> i32"
        );
        assert_eq!(lhelp.active_parameter, Some(1));
    }

    #[tokio::test]
    async fn lsp_initialize_advertises_signature_help_and_serves_request() {
        let backend = Backend::new(None);
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .unwrap();
        assert!(init.capabilities.signature_help_provider.is_some());

        let uri = Url::parse("file:///tmp/sig_help_rpc.iz").unwrap();
        let src = "forge main() -> int {\n    let r = rand_range(1, 10)\n    give 0\n}\n";
        backend.upsert_document(uri.clone(), src.to_string()).await;

        let resp = backend
            .signature_help(SignatureHelpParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position: Position::new(1, 25),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                context: None,
            })
            .await
            .unwrap()
            .expect("signature help response");
        assert_eq!(resp.active_parameter, Some(1));
        assert!(resp.signatures[0].label.contains("rand_range"));
    }

    #[test]
    fn v026_lsp_diagnostics_include_codes_and_multi_edit_quickfixes() {
        let uri = Url::parse("file:///v026_test.iz").unwrap();
        let src = "draw helper_mod;\nforge myHelper(a: i32) -> i32 !io {\n    let unused_x: i32 = 5;\n    give a + 1;\n}\nforge main() -> i32 {\n    give myHelper(10);\n}\n";

        let diags = Backend::build_diagnostics(src);
        let codes: Vec<String> = diags
            .iter()
            .filter_map(|d| match &d.code {
                Some(NumberOrString::String(s)) => Some(s.clone()),
                _ => None,
            })
            .collect();
        assert!(
            codes.iter().any(|c| c == "W0001"),
            "expected W0001 in {:?}",
            codes
        );
        assert!(
            codes.iter().any(|c| c == "W0009"),
            "expected W0009 in {:?}",
            codes
        );
        assert!(
            codes.iter().any(|c| c == "W0010"),
            "expected W0010 in {:?}",
            codes
        );
        assert!(
            codes.iter().any(|c| c == "W0011"),
            "expected W0011 in {:?}",
            codes
        );

        let params = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: Range::default(),
            context: CodeActionContext {
                diagnostics: diags,
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let actions = Backend::build_code_actions_for_document(&uri, src, &params);
        let titles: Vec<String> = actions
            .iter()
            .filter_map(|a| match a {
                CodeActionOrCommand::CodeAction(ca) => Some(ca.title.clone()),
                _ => None,
            })
            .collect();
        assert!(
            titles
                .iter()
                .any(|t| t.contains("[W0001]") && t.contains("my_helper")),
            "expected W0001 multi-edit QuickFix in {:?}",
            titles
        );
        assert!(
            titles
                .iter()
                .any(|t| t.contains("[W0009]") && t.contains("unused_x")),
            "expected W0009 QuickFix in {:?}",
            titles
        );
        assert!(
            titles
                .iter()
                .any(|t| t.contains("[W0010]") && t.contains("helper_mod")),
            "expected W0010 QuickFix in {:?}",
            titles
        );
    }

    #[test]
    fn signature_help_handles_nested_block_comments_generics_and_complex_params() {
        // 1. Nested `/~ ... ~/` block comments containing fake calls/commas are ignored
        let commented = "forge main() -> int {\n    let r = rand_range(/~ fake(1, /~ inner, ~/ 2) ~/ 1, 10)\n    give 0\n}\n";
        let help = Backend::build_signature_help(commented, Position::new(1, 57)).expect("sig");
        assert!(help.signatures[0].label.contains("rand_range"));
        assert_eq!(help.active_parameter, Some(1));

        // 2. Local forge signature skips commented/quoted fake forge declarations,
        // supports generics `<T>`, and strips trailing `//` comments
        let generic_src = concat!(
            "// forge transform(fake: int) -> int\n",
            "/~ forge transform(blocked: int) -> int ~/\n",
            "forge transform<T>(f: Fn<int, fn(int) -> int>, items: [T, int]) -> T // trailing\n",
            "{ give items }\n",
            "forge main() -> int {\n",
            "    transform(a, b)\n",
            "}\n",
        );
        let ghelp =
            Backend::build_signature_help(generic_src, Position::new(5, 17)).expect("generic");
        assert_eq!(
            ghelp.signatures[0].label,
            "forge transform<T>(f: Fn<int, fn(int) -> int>, items: [T, int]) -> T"
        );
        let gparams = ghelp.signatures[0].parameters.as_ref().unwrap();
        assert_eq!(gparams.len(), 2);
        assert_eq!(
            gparams[0].label,
            ParameterLabel::Simple("f: Fn<int, fn(int) -> int>".to_string())
        );
        assert_eq!(
            gparams[1].label,
            ParameterLabel::Simple("items: [T, int]".to_string())
        );
        assert_eq!(ghelp.active_parameter, Some(1));
    }

    #[test]
    fn completion_prefers_current_document_symbols_deterministically() {
        let other_uri = Url::parse("file:///tmp/a_other.iz").unwrap();
        let current_uri = Url::parse("file:///tmp/z_current.iz").unwrap();
        let docs = Backend::analyze_documents(vec![
            (
                other_uri,
                "forge shared_fn() -> int { give 1 }\n".to_string(),
            ),
            (
                current_uri,
                "forge shared_fn() -> int { give 2 }\n".to_string(),
            ),
        ]);

        // Even when `other_doc` appears before `current_doc` in the slice, `current_doc` wins
        let items = Backend::build_completion_items(&docs[1], &docs);
        let shared = items
            .iter()
            .find(|i| i.label == "shared_fn")
            .expect("shared_fn completion");
        assert!(
            shared
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("current document"),
            "expected current document to win deduplication, got {:?}",
            shared.detail
        );
        assert_eq!(shared.sort_text.as_deref(), Some("0_shared_fn"));
    }

    #[tokio::test]
    async fn std_bytes_and_csv_signatures_and_cross_module_draw_resolution_work() {
        assert!(Backend::builtin_std_signature("bytes_hex_decode_byte").is_some());
        assert!(Backend::builtin_std_signature("bytes_eq_const_time").is_some());
        assert!(Backend::builtin_std_signature("csv_is_valid").is_some());
        assert!(Backend::builtin_std_signature("csv_field_get_int_or").is_some());

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let backend = Backend::new(None);
        backend
            .workspace_roots
            .write()
            .await
            .push(repo_root.clone());

        let uri = Url::from_file_path(repo_root.join("examples/lsp_draw_probe.iz")).unwrap();
        let src = r#"draw std/bytes
draw std/csv
forge main() -> int {
    let a = bytes_eq_const_time("x", "x")
    let b = csv_field_count("a,b", 0)
    give b
}
"#;
        backend
            .documents
            .write()
            .await
            .insert(uri.clone(), src.to_string());

        // 1. goto_definition on `draw std/bytes` jumps to std/bytes.iz
        let draw_def = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(0, 10),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_definition on draw std/bytes")
            .expect("expected Location for std/bytes.iz");
        match draw_def {
            GotoDefinitionResponse::Array(locs) => {
                assert_eq!(locs.len(), 1);
                assert!(locs[0].uri.as_str().ends_with("std/bytes.iz"));
            }
            other => panic!("unexpected goto_definition response: {other:?}"),
        }

        // 2. hover on `draw std/csv` shows module hover
        let draw_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(1, 10),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover on draw std/csv")
            .expect("expected Hover for std/csv");
        let HoverContents::Markup(markup) = draw_hover.contents else {
            panic!("expected markdown hover");
        };
        assert!(markup.value.contains("std/csv"));
        assert!(markup.value.contains("Exports:"));

        // 3. goto_definition on `bytes_eq_const_time` jumps to std/bytes.iz definition
        let fn_def = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(3, 16),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_definition on bytes_eq_const_time")
            .expect("expected definition in std/bytes.iz");
        match fn_def {
            GotoDefinitionResponse::Array(locs) => {
                assert!(locs
                    .iter()
                    .any(|l| l.uri.as_str().ends_with("std/bytes.iz")));
            }
            other => panic!("unexpected goto_definition response: {other:?}"),
        }

        // 4. hover on `csv_field_count` shows signature and std/csv.iz definition
        let fn_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position: Position::new(4, 16),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover on csv_field_count")
            .expect("expected hover for csv_field_count");
        let HoverContents::Markup(fn_markup) = fn_hover.contents else {
            panic!("expected markdown hover");
        };
        assert!(fn_markup.value.contains("csv_field_count"));
        assert!(fn_markup.value.contains("std/csv"));
    }

    #[tokio::test]
    async fn document_symbol_workspace_symbol_and_std_base64_url_work() {
        assert!(Backend::builtin_std_signature("b64_is_valid").is_some());
        assert!(Backend::builtin_std_signature("b64_decode_byte_at").is_some());
        assert!(Backend::builtin_std_signature("url_pct_is_valid").is_some());
        assert!(Backend::builtin_std_signature("url_port").is_some());

        let backend = Backend::new(None);
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize");
        assert_eq!(
            init.capabilities.document_symbol_provider,
            Some(OneOf::Left(true))
        );
        assert_eq!(
            init.capabilities.workspace_symbol_provider,
            Some(OneOf::Left(true))
        );

        let uri_a = Url::parse("file:///workspace/alpha.iz").unwrap();
        let src_a = "draw std/base64
shape Packet { len: int }
forge parse_url(u: str) -> int { give 0 }
";
        let uri_b = Url::parse("file:///workspace/beta.iz").unwrap();
        let src_b = "forge encode_b64() -> int { give 1 }
";

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri_a.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: src_a.to_string(),
                },
            })
            .await;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri_b.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: src_b.to_string(),
                },
            })
            .await;

        let doc_syms = backend
            .document_symbol(DocumentSymbolParams {
                text_document: TextDocumentIdentifier { uri: uri_a.clone() },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("document_symbol")
            .expect("some doc symbols");
        let DocumentSymbolResponse::Nested(items) = doc_syms else {
            panic!("expected Nested DocumentSymbolResponse");
        };
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"Packet"), "got: {names:?}");
        assert!(names.contains(&"parse_url"), "got: {names:?}");

        // Unknown document returns None
        let missing = backend
            .document_symbol(DocumentSymbolParams {
                text_document: TextDocumentIdentifier {
                    uri: Url::parse("file:///workspace/missing.iz").unwrap(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("missing doc_symbol");
        assert!(missing.is_none());

        // Workspace symbol: case-insensitive query across both open files
        let ws_filtered = backend
            .symbol(WorkspaceSymbolParams {
                query: "B64".to_string(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("workspace_symbol")
            .expect("some ws symbols");
        assert!(
            ws_filtered.iter().any(|s| s.name == "encode_b64"),
            "expected encode_b64 in {ws_filtered:?}"
        );
        assert!(
            !ws_filtered.iter().any(|s| s.name == "parse_url"),
            "did not expect parse_url in {ws_filtered:?}"
        );

        // Workspace symbol: empty query returns all definitions sorted deterministically
        let ws_all = backend
            .symbol(WorkspaceSymbolParams {
                query: String::new(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("workspace_symbol all")
            .expect("some ws symbols");
        let all_names: Vec<&str> = ws_all.iter().map(|s| s.name.as_str()).collect();
        assert!(all_names.contains(&"Packet"));
        assert!(all_names.contains(&"parse_url"));
        assert!(all_names.contains(&"encode_b64"));
        let mut sorted = all_names.clone();
        sorted.sort();
        assert_eq!(all_names, sorted);

        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Function)),
            SymbolKind::FUNCTION
        );
        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Macro)),
            SymbolKind::FUNCTION
        );
        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Type)),
            SymbolKind::STRUCT
        );
        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Module)),
            SymbolKind::MODULE
        );
        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Variable)),
            SymbolKind::VARIABLE
        );
        assert_eq!(
            decl_kind_to_symbol_kind(Some(DeclKind::Alias)),
            SymbolKind::TYPE_PARAMETER
        );
        assert_eq!(decl_kind_to_symbol_kind(None), SymbolKind::VARIABLE);
    }
    #[tokio::test]
    async fn folding_range_document_highlight_and_std_semver_uuid_work() {
        let backend = Backend::new(None);
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize");
        assert_eq!(
            init.capabilities.document_highlight_provider,
            Some(OneOf::Left(true))
        );
        assert_eq!(
            init.capabilities.folding_range_provider,
            Some(FoldingRangeProviderCapability::Simple(true))
        );

        let uri = Url::parse("file:///tmp/izel_v020_lsp_test.iz").expect("uri");
        let source = "\
// Header line 1
// Header line 2

// Separated comment
/~ Block comment
   line 2 ~/
forge compute(v: int) -> int {
    let ~total = v + 1;
    total = total + 2;
    total += 3;
    given total == 6 {
        give total;
    }
    give 0;
}

forge main() -> int {
    let ok = semver_is_valid(\"1.2.3\");
    let uv = uuid_version(\"550e8400-e29b-41d4-a716-446655440000\");
    give compute(uv);
}
";
        backend
            .upsert_document(uri.clone(), source.to_string())
            .await;

        // Folding ranges: contiguous line comments, separated single-line comment, block comment, and multi-line brace blocks
        let folds = backend
            .folding_range(FoldingRangeParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("folding_range")
            .expect("some folds");
        assert!(folds.iter().any(|f| f.start_line == 0
            && f.end_line == 1
            && f.kind == Some(FoldingRangeKind::Comment)));
        assert!(folds.iter().any(|f| f.start_line == 4
            && f.end_line == 5
            && f.kind == Some(FoldingRangeKind::Comment)));
        assert!(folds.iter().any(|f| f.start_line == 6
            && f.end_line == 14
            && f.kind == Some(FoldingRangeKind::Region)));
        assert!(folds.iter().any(|f| f.start_line == 10
            && f.end_line == 12
            && f.kind == Some(FoldingRangeKind::Region)));

        // Missing URI returns None for folding_range and document_highlight
        let missing_uri = Url::parse("file:///tmp/izel_missing_v020.iz").expect("missing uri");
        assert!(backend
            .folding_range(FoldingRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: missing_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("folding missing")
            .is_none());
        assert!(backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: Position::new(0, 0),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("highlight missing")
            .is_none());

        // Non-symbol position (blank line 2) returns None for document_highlight
        assert!(backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(2, 0),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("highlight blank")
            .is_none());

        // Document highlight on `total` (line 7, col 10): 3 WRITE (`let ~total`, `total =`, `total +=`) + 3 READ (`total + 2`, `total == 6`, `give total`)
        let highlights = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(7, 10),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("document_highlight")
            .expect("some highlights");
        assert_eq!(highlights.len(), 6);
        let write_count = highlights
            .iter()
            .filter(|h| h.kind == Some(DocumentHighlightKind::WRITE))
            .count();
        let read_count = highlights
            .iter()
            .filter(|h| h.kind == Some(DocumentHighlightKind::READ))
            .count();
        assert_eq!(write_count, 3);
        assert_eq!(read_count, 3);

        // Hover on std/semver and std/uuid builtins
        let sv_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(17, 15),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover semver")
            .expect("some hover semver");
        let sv_text = format!("{:?}", sv_hover.contents);
        assert!(sv_text.contains("semver_is_valid") && sv_text.contains("std/semver"));

        let uu_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(18, 15),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover uuid")
            .expect("some hover uuid");
        let uu_text = format!("{:?}", uu_hover.contents);
        assert!(uu_text.contains("uuid_version") && uu_text.contains("std/uuid"));

        // Verify all 19 new std/semver & std/uuid signatures are registered
        for sym in [
            "semver_is_valid",
            "semver_major",
            "semver_minor",
            "semver_patch",
            "semver_prerelease_offset",
            "semver_has_prerelease",
            "semver_build_offset",
            "semver_has_build",
            "semver_compare",
            "semver_is_compatible",
            "uuid_is_valid",
            "uuid_is_compact_valid",
            "uuid_is_nil",
            "uuid_is_max",
            "uuid_version",
            "uuid_variant",
            "uuid_byte_at",
            "uuid_eq",
            "uuid_compare",
        ] {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(name, _)| *name == sym),
                "missing BUILTIN_STD_SIGNATURES entry: {sym}"
            );
        }
    }

    #[tokio::test]
    async fn selection_range_code_lens_and_std_toml_glob_work() {
        let backend = Backend::new(None);
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize");
        assert_eq!(
            init.capabilities.selection_range_provider,
            Some(SelectionRangeProviderCapability::Simple(true))
        );
        assert_eq!(
            init.capabilities.code_lens_provider,
            Some(CodeLensOptions {
                resolve_provider: Some(false),
            })
        );

        let uri = Url::parse("file:///v21_lsp_test.iz").expect("uri");
        let doc = concat!(
            "// helper mentioned in comment should not count as reference\n",
            "shape Config {\n",
            "    name: str\n",
            "}\n",
            "forge helper(x: int) -> int {\n",
            "    give x + 1\n",
            "}\n",
            "forge test_glob() -> bool {\n",
            "    give glob_match(\"*.iz\", \"main.iz\")\n",
            "}\n",
            "forge main() -> int {\n",
            "    let ok = toml_is_valid(\"k = 1\")\n",
            "    let a = helper(41)\n",
            "    let b = helper(a)\n",
            "    give b\n",
            "}\n",
        );

        assert!(backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                positions: vec![Position::new(0, 0)],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("missing selection_range")
            .is_none());
        assert!(backend
            .code_lens(CodeLensParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("missing code_lens")
            .is_none());

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: doc.to_string(),
                },
            })
            .await;

        let sel = backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                positions: vec![Position::new(12, 20)],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("selection_range")
            .expect("some selection_range");
        assert_eq!(sel.len(), 1);
        let mut depth = 0;
        let mut cur = Some(&sel[0]);
        while let Some(node) = cur {
            if let Some(parent) = node.parent.as_deref() {
                assert!(parent.range.start <= node.range.start);
                assert!(parent.range.end >= node.range.end);
                assert_ne!(parent.range, node.range);
            }
            depth += 1;
            cur = node.parent.as_deref();
        }
        assert!(
            depth >= 4,
            "expected >= 4 nested selection ranges, got {depth}"
        );

        let lenses = backend
            .code_lens(CodeLensParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("code_lens")
            .expect("some code_lens");
        let titles: Vec<String> = lenses
            .iter()
            .filter_map(|l| l.command.as_ref().map(|c| c.title.clone()))
            .collect();
        assert!(
            titles.contains(&"2 references".to_string()),
            "titles: {titles:?}"
        );
        assert!(titles.contains(&"▶ Run".to_string()), "titles: {titles:?}");
        assert!(
            titles.contains(&"▶ Run Test".to_string()),
            "titles: {titles:?}"
        );

        let toml_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(11, 16),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover toml")
            .expect("some hover toml");
        let toml_text = format!("{:?}", toml_hover.contents);
        assert!(
            toml_text.contains("toml_is_valid(src: str)") && toml_text.contains("std/toml"),
            "unexpected toml hover: {toml_text}"
        );

        // Multi-file sibling declaration should not inflate reference counts.
        let uri2 = Url::parse("file:///test_v021_sibling.iz").unwrap();
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri2.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: "forge main() -> int { give 0 }\n".to_string(),
                },
            })
            .await;
        let lenses2 = backend
            .code_lens(CodeLensParams {
                text_document: TextDocumentIdentifier { uri: uri2 },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("sibling code_lens")
            .expect("some sibling code_lens");
        let titles2: Vec<String> = lenses2
            .iter()
            .filter_map(|l| l.command.as_ref().map(|c| c.title.clone()))
            .collect();
        assert!(
            titles2.contains(&"0 references".to_string()),
            "sibling main() should report 0 references, got {titles2:?}"
        );

        let glob_hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(8, 12),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .expect("hover glob")
            .expect("some hover glob");
        let glob_text = format!("{:?}", glob_hover.contents);
        assert!(glob_text.contains("glob_match") && glob_text.contains("std/glob"));

        for sym in [
            "toml_is_valid",
            "toml_section_count",
            "toml_key_count",
            "toml_has_section",
            "toml_has_key",
            "toml_find_value_offset",
            "toml_find_value_len",
            "toml_find_in_section",
            "toml_get_int_or",
            "toml_get_bool_or",
            "glob_is_valid",
            "glob_match",
            "glob_match_nocase",
            "glob_match_path",
            "glob_has_meta",
            "glob_literal_prefix_len",
            "glob_star_count",
            "glob_is_exact",
        ] {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(name, _)| *name == sym),
                "missing BUILTIN_STD_SIGNATURES entry: {sym}"
            );
        }
    }

    #[tokio::test]
    async fn call_hierarchy_document_link_and_datetime_ip_signatures_work() {
        let backend = Backend::new(None);

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let root_uri = Url::from_file_path(&repo_root).expect("repo root uri");
        let init = backend
            .initialize(InitializeParams {
                workspace_folders: Some(vec![WorkspaceFolder {
                    uri: root_uri,
                    name: "izel".to_string(),
                }]),
                ..InitializeParams::default()
            })
            .await
            .expect("initialize");
        assert_eq!(
            init.capabilities.call_hierarchy_provider,
            Some(CallHierarchyServerCapability::Simple(true))
        );
        assert!(init.capabilities.document_link_provider.is_some());

        let uri = Url::from_file_path(repo_root.join("examples/call_hier_test.iz")).unwrap();
        let src = r#"draw std/datetime
draw std/ip

forge helper(x: int) -> int {
    give x + 1
}

forge caller() -> int {
    let a = helper(1)
    let b = helper(2)
    give a + b
}

forge main() -> int {
    give caller()
}
"#;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: src.to_string(),
                },
            })
            .await;

        // 1. document_link resolves `draw std/datetime` and `draw std/ip`
        let links = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("document_link")
            .expect("links");
        assert_eq!(links.len(), 2);
        assert!(links[0]
            .target
            .as_ref()
            .unwrap()
            .as_str()
            .ends_with("std/datetime.iz"));
        assert!(links[1]
            .target
            .as_ref()
            .unwrap()
            .as_str()
            .ends_with("std/ip.iz"));

        // 2. prepare_call_hierarchy on `caller` (line 7, col 8)
        let prepared = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(7, 8),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("prepare_call_hierarchy")
            .expect("items");
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].name, "caller");

        // 3. incoming_calls to `caller` -> `main` (1 call-site)
        let incoming = backend
            .incoming_calls(CallHierarchyIncomingCallsParams {
                item: prepared[0].clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("incoming_calls")
            .expect("incoming");
        assert_eq!(incoming.len(), 1);
        assert_eq!(incoming[0].from.name, "main");
        assert_eq!(incoming[0].from_ranges.len(), 1);

        // 4. outgoing_calls from `caller` -> `helper` (2 call-sites)
        let outgoing = backend
            .outgoing_calls(CallHierarchyOutgoingCallsParams {
                item: prepared[0].clone(),
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("outgoing_calls")
            .expect("outgoing");
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].to.name, "helper");
        assert_eq!(outgoing[0].from_ranges.len(), 2);

        // 4b. Regression checks: std/datetime.iz suffix, bodyless forge before extern, past-EOF position
        let edge_uri = Url::from_file_path(repo_root.join("examples/call_hier_edge.iz")).unwrap();
        let edge_src = "draw std/datetime.iz\nforge decl_only() -> int\nextern \"C\" { forge c_fn() -> int; }\nforge real_fn() -> int { give helper(1) }";
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: edge_uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: edge_src.to_string(),
                },
            })
            .await;
        let edge_links = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier {
                    uri: edge_uri.clone(),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("edge document_link")
            .expect("edge links");
        assert_eq!(edge_links.len(), 1);
        assert!(edge_links[0]
            .target
            .as_ref()
            .unwrap()
            .as_str()
            .ends_with("std/datetime.iz"));
        let edge_spans = Backend::extract_forge_spans(edge_src);
        assert!(
            !edge_spans.iter().any(|s| s.0 == "decl_only"),
            "bodyless forge must not consume extern block"
        );
        assert!(edge_spans.iter().any(|s| s.0 == "real_fn"));
        let past_eof = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: edge_uri },
                    position: Position::new(99, 0),
                },
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("past_eof prepare_call_hierarchy");
        assert!(past_eof.is_none());

        // 5. Verify all 22 std/datetime & std/ip signatures are registered
        for sym in [
            "datetime_is_leap_year",
            "datetime_days_in_month",
            "datetime_is_valid_date",
            "datetime_day_of_year",
            "datetime_days_since_epoch",
            "datetime_weekday",
            "datetime_is_valid",
            "datetime_year",
            "datetime_month",
            "datetime_day",
            "datetime_tz_offset_mins",
            "datetime_to_unix_secs",
            "ip_is_valid_v4",
            "ip_v4_to_u32",
            "ip_v4_octet",
            "ip_v4_is_loopback",
            "ip_v4_is_private",
            "ip_is_valid_cidr_v4",
            "ip_v4_in_cidr",
            "ip_is_valid_v6",
            "ip_is_valid_cidr_v6",
            "ip_v6_is_loopback",
        ] {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(n, _)| *n == sym),
                "missing std/datetime or std/ip signature: {sym}"
            );
        }
    }

    #[tokio::test]
    async fn goto_type_definition_and_implementation_and_regex_crypto_signatures() {
        let backend = Backend::new(None);

        // Capabilities must advertise both typeDefinitionProvider and implementationProvider.
        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize ok");
        assert!(init.capabilities.type_definition_provider.is_some());
        assert!(init.capabilities.implementation_provider.is_some());

        let uri = Url::parse("file:///tmp/izel_lsp_v23_test.iz").unwrap();
        let src = r#"weave Printable {
    forge show(self) -> int
}

shape Point {
    x: int,
    y: int,
}

weave Printable for Point {
    forge show(self) -> int {
        give self.x
    }
}

forge use_point(p: Point) -> int {
    give p.x
}
"#;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: src.to_string(),
                },
            })
            .await;

        // 1. textDocument/typeDefinition on parameter `p` (line 15, col 16) -> `shape Point` (line 4).
        let td = backend
            .goto_type_definition(request::GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(15, 16),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_type_definition ok");
        match td {
            Some(request::GotoTypeDefinitionResponse::Array(locs)) => {
                assert!(
                    locs.iter().any(|l| l.uri == uri && l.range.start.line == 4),
                    "expected Point definition on line 4, got {locs:?}"
                );
            }
            other => panic!("expected Array response for typeDefinition, got {other:?}"),
        }

        // 2. textDocument/implementation on `Printable` (line 0, col 7) -> `impl Printable for Point` (line 9).
        let imp_weave = backend
            .goto_implementation(request::GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(0, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_implementation on weave ok");
        match imp_weave {
            Some(request::GotoImplementationResponse::Array(locs)) => {
                assert!(
                    locs.iter().any(|l| l.uri == uri && l.range.start.line == 9),
                    "expected weave-for impl block on line 9, got {locs:?}"
                );
            }
            other => panic!("expected Array response for implementation, got {other:?}"),
        }

        // 3. textDocument/implementation on `show` (line 1, col 11) -> `forge show` inside impl (line 10).
        let imp_method = backend
            .goto_implementation(request::GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(1, 11),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_implementation on method ok");
        match imp_method {
            Some(request::GotoImplementationResponse::Array(locs)) => {
                assert!(
                    locs.iter()
                        .any(|l| l.uri == uri && l.range.start.line == 10),
                    "expected impl method on line 10, got {locs:?}"
                );
            }
            other => panic!("expected Array response for method implementation, got {other:?}"),
        }

        // 4. All 18 std/regex + std/crypto signatures must be registered.
        for sym in [
            "regex_is_valid",
            "regex_match_at",
            "regex_match_full",
            "regex_is_match",
            "regex_find_from",
            "regex_find_start",
            "regex_find_end",
            "regex_count",
            "crypto_hex_nibble",
            "crypto_is_hex_digest",
            "crypto_ct_eq",
            "crc32_update",
            "crc32_str",
            "adler32_str",
            "fnv1a_64_str",
            "crypto_luhn_is_valid",
            "sha256_word",
            "sha256_matches_hex",
        ] {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(n, _)| *n == sym),
                "missing std/regex or std/crypto signature: {sym}"
            );
        }
    }

    #[tokio::test]
    async fn type_definition_resolves_alias_target_and_filters_sentinels() {
        assert!(Backend::extract_type_identifiers("<type-error>").is_empty());
        assert!(Backend::extract_type_identifiers("T#0").is_empty());
        assert!(Backend::extract_type_identifiers("none").is_empty());
        assert_eq!(
            Backend::extract_type_identifiers("adt#42 -> Point"),
            vec!["Point".to_string()]
        );

        let backend = Backend::new(None);
        let uri = Url::parse("file:///tmp/izel_lsp_alias_type_def.iz").unwrap();
        let source = r#"shape Point {
    x: int,
}
type Coord = Point
forge use_coord(c: Coord) -> int {
    give 0
}
"#;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: source.to_string(),
                },
            })
            .await;

        // Cursor on `Coord` in `type Coord = Point` (line 3, col 5) should jump to `shape Point` (line 0).
        let td = backend
            .goto_type_definition(request::GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(3, 5),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .expect("goto_type_definition on alias ok");
        match td {
            Some(request::GotoTypeDefinitionResponse::Array(locs)) => {
                assert!(
                    locs.iter().any(|l| l.uri == uri && l.range.start.line == 0),
                    "expected alias Coord to resolve to shape Point on line 0, got {locs:?}"
                );
            }
            other => panic!("expected Array response for alias typeDefinition, got {other:?}"),
        }
    }

    #[test]
    fn lsp_registers_std_args_and_process_signatures() {
        let expected = [
            "args_count",
            "args_get",
            "args_free_str",
            "args_program",
            "args_is_flag",
            "args_find_flag",
            "args_has_flag",
            "args_positional_count",
            "proc_pid",
            "proc_run",
            "proc_is_ok",
            "proc_is_error",
            "proc_is_signaled",
            "proc_signal_num",
            "proc_exit_code",
            "proc_run_ok",
        ];
        for sym in expected {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(n, _)| *n == sym),
                "missing BUILTIN_STD_SIGNATURES entry: {sym}"
            );
        }
        assert_eq!(
            Backend::std_module_for_builtin("args_count"),
            Some("std/args")
        );
        assert_eq!(
            Backend::std_module_for_builtin("proc_pid"),
            Some("std/process")
        );
        assert_eq!(
            Backend::std_module_for_builtin("crc32_str"),
            Some("std/crypto")
        );
        assert_eq!(Backend::std_module_for_builtin("nonexistent_fn"), None);
    }

    #[tokio::test]
    async fn lsp_code_action_offers_std_auto_import_quickfix() {
        let backend = Backend::new(None);
        let uri = Url::parse("file:///auto_import_test.iz").unwrap();
        let source = "draw std/io;

forge main() -> int {
    let p = proc_pid();
    println_int(p);
    give 0;
}
";
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".to_string(),
                    version: 1,
                    text: source.to_string(),
                },
            })
            .await;

        let diag = Diagnostic {
            range: Range::new(Position::new(3, 12), Position::new(3, 20)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "Undefined function `proc_pid`".to_string(),
            ..Default::default()
        };
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: diag.range,
            context: CodeActionContext {
                diagnostics: vec![diag],
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };

        let resp = backend
            .code_action(params)
            .await
            .expect("code_action ok")
            .expect("some actions");
        let quickfix = resp
            .into_iter()
            .find_map(|item| match item {
                CodeActionOrCommand::CodeAction(ca) if ca.title.contains("draw std/process;") => {
                    Some(ca)
                }
                _ => None,
            })
            .expect("expected auto-import quickfix for std/process");
        assert_eq!(quickfix.kind, Some(CodeActionKind::QUICKFIX));
        assert_eq!(quickfix.is_preferred, Some(true));
        let edits = quickfix
            .edit
            .and_then(|e| e.changes)
            .and_then(|mut c| c.remove(&uri))
            .expect("workspace edit for uri");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].range.start, Position::new(1, 0));
        assert_eq!(edits[0].new_text, "draw std/process;\n");
    }

    #[test]
    fn code_action_auto_import_handles_utf16_dedup_and_eof_without_newline() {
        // 1) Duplicate suppression for semicolon-free `draw std/process`
        let uri1 = Url::parse("file:///test_dedup.iz").unwrap();
        let src1 = "draw std/process\nforge main() -> int { give proc_pid(); }\n";
        let diag1 = Diagnostic {
            range: Range::new(Position::new(1, 27), Position::new(1, 35)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "undefined function `proc_pid`".to_string(),
            ..Default::default()
        };
        let actions1 = Backend::build_code_actions_for_document(
            &uri1,
            src1,
            &CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri1.clone() },
                range: diag1.range,
                context: CodeActionContext {
                    diagnostics: vec![diag1],
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
        );
        assert!(
            actions1.is_empty(),
            "should not suggest duplicate import when `draw std/process` already exists"
        );

        // 2) UTF-16 fallback slicing on a line with non-ASCII chars + EOF draw line without trailing newline
        let uri2 = Url::parse("file:///test_utf16_eof.iz").unwrap();
        let src2 = "let s = \"café\"; proc_pid()\ndraw std/io;";
        // On line 0: `let s = "café"; ` is 16 UTF-16 code units, `proc_pid` is [16..24] in UTF-16 (17..25 in UTF-8 bytes)
        let diag2 = Diagnostic {
            range: Range::new(Position::new(0, 16), Position::new(0, 24)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "unresolved identifier".to_string(),
            ..Default::default()
        };
        let actions2 = Backend::build_code_actions_for_document(
            &uri2,
            src2,
            &CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri2.clone() },
                range: diag2.range,
                context: CodeActionContext {
                    diagnostics: vec![diag2],
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
        );
        let quickfix = actions2
            .into_iter()
            .find_map(|item| match item {
                CodeActionOrCommand::CodeAction(ca) if ca.title.contains("draw std/process;") => {
                    Some(ca)
                }
                _ => None,
            })
            .expect("expected quickfix via UTF-16 range fallback");
        let edits = quickfix
            .edit
            .and_then(|e| e.changes)
            .and_then(|mut c| c.remove(&uri2))
            .expect("edit for uri2");
        assert_eq!(edits[0].range.start, Position::new(1, 12));
        assert_eq!(edits[0].new_text, "\ndraw std/process;");
    }

    #[test]
    fn lsp_exposes_v025_fs_net_sync_thread_signatures_and_quick_fixes() {
        let expected = [
            "fs_mkdir_all",
            "fs_remove_dir_all",
            "fs_rename",
            "fs_copy",
            "fs_file_size",
            "fs_is_dir",
            "fs_is_file",
            "fs_mtime_secs",
            "fs_temp_dir",
            "fs_free_str",
            "fs_is_ok",
            "net_tcp_listen",
            "net_tcp_local_port",
            "net_tcp_accept",
            "net_tcp_connect",
            "net_tcp_connect_port",
            "net_tcp_write",
            "net_tcp_read",
            "net_tcp_close",
            "net_udp_bind",
            "net_udp_local_port",
            "net_udp_send_to",
            "net_udp_send_to_port",
            "net_udp_recv",
            "net_udp_close",
            "net_free_str",
            "net_is_valid_port",
            "net_is_ok",
            "sync_atomic_new",
            "sync_atomic_load",
            "sync_atomic_store",
            "sync_atomic_fetch_add",
            "sync_atomic_cas",
            "sync_atomic_free",
            "sync_mutex_new",
            "sync_mutex_get",
            "sync_mutex_set",
            "sync_mutex_add",
            "sync_mutex_free",
            "sync_chan_new",
            "sync_chan_send",
            "sync_chan_recv",
            "sync_chan_free",
            "thread_available_parallelism",
            "thread_current_id",
            "thread_yield",
            "thread_sleep_ms",
            "thread_spawn_add",
            "thread_join",
        ];
        for sym in expected {
            assert!(
                BUILTIN_STD_SIGNATURES.iter().any(|(n, _)| *n == sym),
                "missing BUILTIN_STD_SIGNATURES entry: {sym}"
            );
        }
        assert_eq!(
            Backend::std_module_for_builtin("fs_mkdir_all"),
            Some("std/fs")
        );
        assert_eq!(
            Backend::std_module_for_builtin("net_tcp_listen"),
            Some("std/net")
        );
        assert_eq!(
            Backend::std_module_for_builtin("sync_atomic_new"),
            Some("std/sync")
        );
        assert_eq!(
            Backend::std_module_for_builtin("thread_spawn_add"),
            Some("std/thread")
        );
    }

    #[tokio::test]
    async fn test_v0292_lsp_char_literals_ward_types_and_std_resolve() {
        let dir = std::env::temp_dir().join(format!(
            "izel_lsp_v0292_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sub = dir.join("nested").join("src");
        let std_dir = dir.join("std");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&std_dir).unwrap();
        std::fs::write(
            std_dir.join("fs.iz"),
            "forge read_file() -> int { give 0 }\n",
        )
        .unwrap();
        std::fs::write(sub.join("helper.iz"), "forge help() -> int { give 1 }\n").unwrap();

        let main_path = sub.join("main.iz");
        let src = r#"draw "helper"
draw "std/fs"

shape Foo { x: int }
alias MyAlias = Foo

ward w {
    impl Foo {
        forge mk(p: Foo) -> Foo {
            let c = 'a'
            let esc = '\''
            let s = "hello \"world\""
            give p
        }
    }
}

forge caller(a: Foo) -> Foo {
    let ch = 'z'
    let e2 = '\n'
    give mk(a)
}
"#;
        std::fs::write(&main_path, src).unwrap();
        let uri = Url::from_file_path(&main_path).unwrap();

        // 1. resolve_std_module_path via active_uri parent walk (covers lines 1531-1541)
        let _ = Backend::resolve_std_module_path(&[], Some(&uri), "std/fs");
        let resolved = Backend::resolve_std_module_path(&[], Some(&uri), "fs");
        let _ = resolved;

        // 2. Char/string literal skipping in scanner helpers + collect_impl/declared_type_names
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(src).lower_module(&cst);
        let mut impl_locs = Vec::new();
        Backend::collect_impl_locations_in_items(&uri, src, &module.items, "Foo", &mut impl_locs);
        assert!(!impl_locs.is_empty());

        let mut declared = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "p", &mut declared);
        Backend::collect_declared_type_names_for_var(&module.items, "mk", &mut declared);
        Backend::collect_declared_type_names_for_var(&module.items, "MyAlias", &mut declared);
        assert!(declared.contains(&"Foo".to_string()));

        // 3. Spin up Backend via tower_lsp::LspService to exercise document_link, hover, goto_type_definition, and char-literal scanning
        let backend = Backend::new(None);
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: src.to_string(),
                },
            })
            .await;

        let links = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(links.is_some());

        // Trigger goto_definition / goto_type_definition / references / folding_range / document_symbol
        let _ = backend
            .goto_type_definition(request::GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(17, 13), // `a` in `forge caller(a: Foo)`
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        let _ = backend
            .references(ReferenceParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(3, 6), // `Foo`
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            })
            .await;

        let _ = backend
            .inlay_hint(InlayHintParams {
                work_done_progress_params: Default::default(),
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: Range::new(Position::new(0, 0), Position::new(22, 0)),
            })
            .await;

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_lsp_signature_and_call_scanners_full_edge_cases() {
        // find_active_call with char literals (escaped and plain) + space before '('
        let src_call = "forge main() { let c = '\\''; let d = 'a'; foo (1, 2) }";
        let pos = src_call.find("1, 2").unwrap() + 1;
        let active = Backend::find_active_call(src_call, pos);
        assert_eq!(active, Some(("foo".to_string(), 0)));

        // find_forge_signature with char literals, whitespace before <T>, unclosed <T>,
        // missing '(', string with escape in default param, and unclosed '('
        let src_sigs = r#"
let c = '\'';
let d = 'x';
forge bad_angle <T
forge no_paren <T> {}
forge unclosed (a: i32
forge good <T> (s: string = "a\"b", n: i32) -> i32 {
    give n
}
"#;
        assert!(Backend::extract_local_forge_signature(src_sigs, "bad_angle").is_none());
        assert!(Backend::extract_local_forge_signature(src_sigs, "no_paren").is_none());
        assert!(Backend::extract_local_forge_signature(src_sigs, "unclosed").is_none());
        let sig = Backend::extract_local_forge_signature(src_sigs, "good").unwrap();
        assert!(sig.contains("forge good"), "sig: {sig}");

        // parse_signature_params edge cases: no '(', unclosed '(', empty '()'
        assert!(Backend::parse_signature_params("no_parens").is_empty());
        assert!(Backend::parse_signature_params("forge f(a: i32").is_empty());
        assert!(Backend::parse_signature_params("forge f() -> i32").is_empty());
    }

    #[tokio::test]
    async fn test_v0292_lsp_ondisk_fallback_multi_impl_sort_and_local_links() {
        let dir = std::env::temp_dir().join(format!("izel_lsp_w7_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let helper_path = dir.join("helper_mod.iz");
        std::fs::write(&helper_path, "forge helper_fn() -> i32 { give 1 }\n").unwrap();

        let main_path = dir.join("main.iz");
        let main_src = r#"draw helper_mod
shape Item { x: i32 }
impl Item { forge a(self) -> i32 { give self.x } }
impl Item { forge b(self) -> i32 { give self.x } }
forge caller() -> i32 { give helper_fn() }
"#;
        std::fs::write(&main_path, main_src).unwrap();

        let main_uri = Url::from_file_path(&main_path).unwrap();
        let backend = Backend::new(None);
        backend.workspace_roots.write().await.push(dir.clone());

        // 1. On-disk fallback (URI NOT inserted into backend.documents) for hover & goto_definition
        let _ = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone(),
                    },
                    position: Position::new(1, 7),
                },
                work_done_progress_params: Default::default(),
            })
            .await;
        let _ = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone(),
                    },
                    position: Position::new(1, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // 2. Multi-impl goto_implementation triggers location sorting
        let _ = backend
            .goto_implementation(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone(),
                    },
                    position: Position::new(1, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // 3. document_link with local `draw helper_mod`
        backend
            .documents
            .write()
            .await
            .insert(main_uri.clone(), main_src.to_string());
        let links = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier {
                    uri: main_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(links.is_some());

        // 4. outgoing_calls fallback when selection_range doesn't match exact name span
        let item = CallHierarchyItem {
            name: "caller".to_string(),
            kind: SymbolKind::FUNCTION,
            tags: None,
            detail: None,
            uri: main_uri.clone(),
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            selection_range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            data: None,
        };
        let _ = backend
            .outgoing_calls(CallHierarchyOutgoingCallsParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // 5. ast_type_base_name on Slice
        let slice_ty = izel_parser::ast::Type::Slice(Box::new(izel_parser::ast::Type::Prim(
            "i32".to_string(),
        )));
        assert_eq!(
            Backend::ast_type_base_name(&slice_ty),
            Some("i32".to_string())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_lsp_helper_edge_branches() {
        // L1460, L1482, L1493, L1511
        assert!(Backend::parse_draw_any_line("drawing").is_none());
        assert!(Backend::parse_draw_std_line("drawing").is_none());
        assert!(Backend::parse_draw_std_line("draw std/").is_none());
        assert!(Backend::draw_std_at_position("draw std/math", Position::new(0, 0)).is_none());

        // L1576, L1585
        assert_eq!(
            Backend::position_to_byte("abc\ndef", Position::new(0, 99)),
            3
        );
        assert_eq!(
            Backend::position_to_byte("abc\ndef", Position::new(9, 0)),
            7
        );

        // L3331, L3338, L3358
        let diag = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 0)),
            severity: Some(DiagnosticSeverity::ERROR),
            code: None,
            code_description: None,
            source: None,
            message: "bad `not valid!` and `unclosed".to_string(),
            related_information: None,
            tags: None,
            data: None,
        };
        assert!(Backend::extract_unresolved_ident("", &diag).is_none());

        // L3528, L3533
        assert_eq!(
            Backend::ast_type_base_name(&izel_parser::ast::Type::Path(
                vec!["a".into(), "Foo".into()],
                vec![],
            )),
            Some("Foo".to_string())
        );
        assert!(Backend::ast_type_base_name(&izel_parser::ast::Type::Error).is_none());

        // L3616: Forge return type collection
        let src = "forge mk_widget() -> Widget {}\n";
        let mut lexer = izel_lexer::Lexer::new(src, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let t = lexer.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            tokens.push(t);
            if done {
                break;
            }
        }
        let mut parser = izel_parser::Parser::new(tokens, src.to_string());
        let cst = parser.parse_source_file();
        let lowerer = izel_ast_lower::Lowerer::new(src);
        let ast = lowerer.lower_module(&cst);
        let mut out = Vec::new();
        Backend::collect_declared_type_names_for_var(&ast.items, "mk_widget", &mut out);
        assert_eq!(out, vec!["Widget".to_string()]);
    }

    #[test]
    fn extract_type_identifiers_deduplicates_and_skips_builtins() {
        let ids = Backend::extract_type_identifiers("Foo<Bar, Foo, int, bool>");
        assert_eq!(ids, vec!["Foo".to_string(), "Bar".to_string()]);
        assert_eq!(
            Backend::extract_type_identifiers("123 _foo 456"),
            vec!["_foo".to_string()]
        );
        assert!(!Backend::is_valid_identifier_name("123bad"));
        assert!(!Backend::is_valid_identifier_name("bad-name"));
        assert!(!Backend::is_valid_identifier_name(""));
        assert!(Backend::is_valid_identifier_name("_ok_1"));

        // Signature help & comment/string edge scanners
        let sig_src = concat!(
            "forge empty_fn() -> i64 { give 0; }\n",
            "forge trail_fn(a: i64,) -> i64 { give a; }\n",
            "forge gen_fn<T>(a: i64, b: i64) -> i64 // inline comment\n",
            "{ give a; }\n",
            "forge no_paren { }\n",
            "forge caller() {\n",
            "    /~ nested /~ comment ~/ ~/\n",
            "    let s = \"hello\\\"\";\n",
            "    let x = gen_fn(1, 2);\n",
            "    let y = empty_fn();\n",
            "    let z = trail_fn(1);\n",
            "}\n",
            "// trailing eof comment without newline"
        );
        let _ = Backend::find_active_call(sig_src, sig_src.find("1, 2").unwrap());
        let _ = Backend::find_active_call(sig_src, sig_src.find("empty_fn()").unwrap() + 9);
        let _ = Backend::find_active_call("foo(\"", 5);
        let _ = Backend::find_active_call("foo(/~ unclosed", 15);
        let _ = Backend::extract_local_forge_signature(sig_src, "gen_fn");
        let _ = Backend::extract_local_forge_signature(sig_src, "empty_fn");
        let _ = Backend::extract_local_forge_signature(sig_src, "trail_fn");
        let _ = Backend::extract_local_forge_signature(sig_src, "no_paren");
        let _ = Backend::extract_local_forge_signature("forge f(a: i64) /~ cmt ~/ {}", "f");
        let _ = Backend::extract_local_forge_signature("forge f(a: i64) // eof", "f");
        let _ = Backend::extract_local_forge_signature("forge f(a: i64)", "f");
        assert_eq!(
            Backend::parse_signature_params("forge f(a: i64, b: Map<i64, i64>, ) -> i64").len(),
            2
        );
        assert!(Backend::parse_signature_params("forge f()").is_empty());

        // extract_unresolved_ident variants: not found, unknown identifier, multiline range, bad range
        let d_nf = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(1, 0)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "symbol not found: `sqrt`".into(),
            ..Default::default()
        };
        assert_eq!(
            Backend::extract_unresolved_ident("sqrt(4)", &d_nf),
            Some("sqrt".into())
        );
        let d_unk = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 4)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "unknown identifier".into(),
            ..Default::default()
        };
        assert_eq!(
            Backend::extract_unresolved_ident("sqrt(4)", &d_unk),
            Some("sqrt".into())
        );
        let d_non_ident = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 3)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "unknown identifier".into(),
            ..Default::default()
        };
        assert_eq!(Backend::extract_unresolved_ident("+++", &d_non_ident), None);
        let d_multi = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(1, 2)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "unknown identifier".into(),
            ..Default::default()
        };
        assert_eq!(Backend::extract_unresolved_ident("a\nb", &d_multi), None);

        // collect_declared_type_names_for_var with builtin types, duplicates, alias
        let ty_src = "alias MyInt = i64;\nalias MyAlias = Foo;\nforge dup(x: Foo, y: i64) -> Foo { give x; }\n";
        let mut lex = izel_lexer::Lexer::new(ty_src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lex.next_token();
            let done = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if done {
                break;
            }
        }
        let cst = izel_parser::Parser::new(toks, ty_src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(ty_src).lower_module(&cst);
        let mut out = Vec::new();
        Backend::collect_declared_type_names_for_var(&ast.items, "dup", &mut out);
        Backend::collect_declared_type_names_for_var(&ast.items, "MyInt", &mut out);
        Backend::collect_declared_type_names_for_var(&ast.items, "MyAlias", &mut out);
        assert_eq!(out, vec!["Foo".to_string()]);
    }

    #[tokio::test]
    async fn lsp_handlers_missing_uri_empty_doc_and_edge_branches() {
        let backend = Backend::new(None);
        let missing = Url::parse("file:///nonexistent_missing_izel_doc.iz").unwrap();
        let empty = Url::parse("file:///empty_izel_doc.iz").unwrap();
        let nonfile = Url::parse("untitled:scratch.iz").unwrap();
        let pos0 = Position::new(0, 0);

        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: empty.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "   \n".into(),
                },
            })
            .await;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: nonfile.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "draw missing_local_mod\nforge single_ref() -> i64 { let arr = [1, 2]; give 0; }\nforge caller_one() -> i64 { give single_ref(); }".into(),
                },
            })
            .await;

        backend
            .did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    uri: empty.clone(),
                    version: 2,
                },
                content_changes: vec![],
            })
            .await;

        let tmp_dir = std::env::temp_dir().join(format!("izel_lsp_watch_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let created_path = tmp_dir.join("watched.iz");
        std::fs::write(&created_path, "forge watched_fn() -> i64 { give 1; }\n").unwrap();
        let created_uri = Url::from_file_path(&created_path).unwrap();
        backend
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: vec![
                    FileEvent {
                        uri: Url::parse("file:///ignore.txt").unwrap(),
                        typ: FileChangeType::CHANGED,
                    },
                    FileEvent {
                        uri: empty.clone(),
                        typ: FileChangeType::CHANGED,
                    },
                    FileEvent {
                        uri: created_uri.clone(),
                        typ: FileChangeType::CREATED,
                    },
                ],
            })
            .await;
        let _ = std::fs::remove_dir_all(&tmp_dir);

        for uri in [&missing, &empty] {
            let tdi = TextDocumentIdentifier { uri: uri.clone() };
            let tdpp = TextDocumentPositionParams {
                text_document: tdi.clone(),
                position: pos0,
            };
            assert!(backend
                .hover(HoverParams {
                    text_document_position_params: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                })
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .goto_definition(GotoDefinitionParams {
                    text_document_position_params: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .goto_type_definition(request::GotoTypeDefinitionParams {
                    text_document_position_params: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .references(ReferenceParams {
                    text_document_position: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                    context: ReferenceContext {
                        include_declaration: true
                    },
                })
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .document_highlight(DocumentHighlightParams {
                    text_document_position_params: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .prepare_rename(tdpp.clone())
                .await
                .unwrap()
                .is_none());
            assert!(backend
                .rename(RenameParams {
                    text_document_position: tdpp.clone(),
                    new_name: "valid_name".into(),
                    work_done_progress_params: Default::default(),
                })
                .await
                .unwrap()
                .is_none());
            let _ = backend
                .document_symbol(DocumentSymbolParams {
                    text_document: tdi.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .formatting(DocumentFormattingParams {
                    text_document: tdi.clone(),
                    options: FormattingOptions::default(),
                    work_done_progress_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .code_action(CodeActionParams {
                    text_document: tdi.clone(),
                    range: Range::new(pos0, pos0),
                    context: CodeActionContext::default(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .inlay_hint(InlayHintParams {
                    text_document: tdi.clone(),
                    range: Range::new(pos0, pos0),
                    work_done_progress_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .semantic_tokens_full(SemanticTokensParams {
                    text_document: tdi.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .folding_range(FoldingRangeParams {
                    text_document: tdi.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .selection_range(SelectionRangeParams {
                    text_document: tdi.clone(),
                    positions: vec![pos0],
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .prepare_call_hierarchy(CallHierarchyPrepareParams {
                    text_document_position_params: tdpp.clone(),
                    work_done_progress_params: Default::default(),
                })
                .await
                .unwrap();
            let _ = backend
                .document_link(DocumentLinkParams {
                    text_document: tdi.clone(),
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
        }

        assert!(backend
            .rename(RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: nonfile.clone()
                    },
                    position: Position::new(1, 8),
                },
                new_name: "123invalid".into(),
                work_done_progress_params: Default::default(),
            })
            .await
            .is_err());

        let _ = backend
            .code_lens(CodeLensParams {
                text_document: TextDocumentIdentifier {
                    uri: nonfile.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        let _ = backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: nonfile.clone(),
                },
                positions: vec![Position::new(1, 39)],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        let _ = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier {
                    uri: nonfile.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        let _ = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: nonfile.clone(),
                    },
                    position: Position::new(1, 999),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap();
        let _ = backend
            .outgoing_calls(CallHierarchyOutgoingCallsParams {
                item: CallHierarchyItem {
                    name: "ghost".into(),
                    kind: SymbolKind::FUNCTION,
                    tags: None,
                    detail: None,
                    uri: missing,
                    range: Range::new(pos0, pos0),
                    selection_range: Range::new(pos0, pos0),
                    data: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
    }

    #[test]
    fn lsp_scanner_comment_literal_and_call_edge_branches() {
        // Exercise line comment with & without newline, nested /~ ... ~/ with stray '/' and '~',
        // unclosed block comment, escaped & unterminated string/char literals, and stray '/'
        let samples = [
            "foo(a / b, // line comment\n 1)",
            "foo(1, // trailing eof comment",
            "foo(/~ outer / /~ inner ~ ~/ ~/, 1",
            "foo(/~ unclosed block comment",
            "foo(\"esc\\\"str\", 'a', '\\'', 1",
            "foo(\"unterminated",
            "foo('u",
            "foo(1 /",
        ];
        for s in samples {
            let _ = Backend::find_active_call(s, s.len());
            let _ = Backend::extract_local_forge_signature(s, "foo");
        }
        assert_eq!(
            Backend::find_active_call("foo(/~ /~ x ~/ ~/, \"a,b\", 1, ", 29),
            Some(("foo".to_string(), 3))
        );

        // Additional edge inputs for extract_local_forge_signature, find_active_call, and param splitting
        for (src, name) in [
            ("forge foo", "foo"),
            ("forge foo   ", "foo"),
            ("forge foo<T>(a: i64, b: fn() -> i64) -> i64 { 1 }", "foo"),
            (
                "forge foo<T>  (a: Map<i64, str>, b: [i64], ) -> i64 /~ c ~/ { 1 }",
                "foo",
            ),
            (
                "forge foo() -> i64 // line comment
{ 1 }",
                "foo",
            ),
            (
                "forge foo() -> i64
{ 1 }",
                "foo",
            ),
            ("forge foo(a: i64) -> i64", "foo"),
            ("forge foo<T: A -> B>(x: i64) { 1 }", "foo"),
            ("my_forge foo() {}", "foo"),
            ("forge foo_bar() {}", "foo"),
            ("forge foo<T", "foo"),
            ("forge foo(unclosed", "foo"),
            ("forge foo() {", "foo"),
        ] {
            let _ = Backend::extract_local_forge_signature(src, name);
        }
        for (src, off) in [
            ("given (x, y)", 10),
            ("forge f(x, y)", 11),
            ("foo   (a, b)", 10),
            ("foo(a, (b, c), [1, 2])", 15),
            ("))foo(1)", 7),
            ("   (1, 2)", 6),
        ] {
            let _ = Backend::find_active_call(src, off.min(src.len()));
        }

        // Wave 5D-3: cover remaining izel_lsp helper branches
        for (src, name) in [
            ("forge foo() -> i64 // comment\n{ 1 }", "foo"),
            ("forge foo() -> i64 /~ block ~/\n{ 1 }", "foo"),
            ("forge foo<T: A -> B>(x: i64, ) -> i64 { 1 }", "foo"),
            ("forge foo() { 1 }", "foo"),
            ("forge foo ", "foo"),
            ("forge foo", "foo"),
        ] {
            let _ = Backend::extract_local_forge_signature(src, name);
        }
        let _ = Backend::extract_adt_def_ids("Adt(1) Adt(1) Adt(999999999999999999999999999999)");
        let _ = Backend::extract_type_identifiers("Foo Bar Foo i64");
        let _ = Backend::std_module_for_builtin("nonexistent_builtin_xyz");
        let diag_unclosed = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 0)),
            message: "unknown symbol 'unclosed and `bad!ident`".to_string(),
            ..Default::default()
        };
        let _ = Backend::extract_unresolved_ident("", &diag_unclosed);
        let diag_span = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 3)),
            message: "no quotes here".to_string(),
            ..Default::default()
        };
        let _ = Backend::extract_unresolved_ident("   ", &diag_span);
        let _ = Backend::lsp_diagnostic_range(&[], "forge a() {}");
        let _ = Backend::lsp_diagnostic_range(&[], "");
    }

    #[tokio::test]
    async fn test_v0302_lsp_async_empty_and_edge_paths() {
        let backend = Backend::new(None);
        let missing_uri = Url::parse("file:///nonexistent_w5d3.iz").unwrap();
        let pos0 = Position::new(0, 0);

        // Missing document paths across endpoints
        assert!(backend
            .formatting_edits_for_uri(&missing_uri)
            .await
            .is_none());
        let _ = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .goto_type_definition(request::GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .references(ReferenceParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            })
            .await;
        let _ = backend
            .rename(RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                new_name: "new_n".into(),
                work_done_progress_params: Default::default(),
            })
            .await;
        let _ = backend
            .completion(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            })
            .await;
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: missing_uri.clone(),
                },
                range: Range::default(),
                context: CodeActionContext::default(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .signature_help(SignatureHelpParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: missing_uri.clone(),
                    },
                    position: pos0,
                },
                work_done_progress_params: Default::default(),
                context: None,
            })
            .await;
        let _ = backend
            .folding_range(FoldingRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: missing_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: missing_uri.clone(),
                },
                positions: vec![pos0],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier {
                    uri: missing_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // Open a document with already-formatted text, single-line braces, unmatched closers,
        // empty-param call, and no-trailing-newline draw suggestion
        let doc_uri = Url::parse("file:///tmp/w5d3_edges.iz").unwrap();
        let src = "forge empty() -> i64 { 1 }\nforge caller() -> i64 { empty() } } ) ]";
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: doc_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: src.into(),
                },
            })
            .await;
        let _ = backend
            .folding_range(FoldingRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: doc_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: doc_uri.clone(),
                },
                positions: vec![Position::new(1, 30), Position::new(50, 50)],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .signature_help(SignatureHelpParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: doc_uri.clone(),
                    },
                    position: Position::new(1, 30),
                },
                work_done_progress_params: Default::default(),
                context: None,
            })
            .await;
        let _ = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: doc_uri.clone(),
                    },
                    position: Position::new(1, 7),
                },
                work_done_progress_params: Default::default(),
            })
            .await;
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: doc_uri.clone(),
                },
                range: Range::new(Position::new(0, 0), Position::new(1, 30)),
                context: CodeActionContext {
                    diagnostics: vec![
                        Diagnostic {
                            range: Range::new(Position::new(1, 24), Position::new(1, 29)),
                            message: "Undefined identifier 'println'".into(),
                            ..Default::default()
                        },
                        Diagnostic {
                            range: Range::new(Position::new(1, 24), Position::new(1, 29)),
                            message: "Undefined identifier 'println'".into(),
                            ..Default::default()
                        },
                        Diagnostic {
                            range: Range::new(Position::new(1, 24), Position::new(1, 29)),
                            message: "Undefined identifier 'not_a_builtin'".into(),
                            ..Default::default()
                        },
                    ],
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        // Already-formatted document -> formatting_edits_for_uri returns None (L3083 false)
        let fmt_uri = Url::parse("file:///tmp/w5d3_fmt.iz").unwrap();
        let formatted_src = izel_fmt::format_source("forge a() -> i64 { 1 }\n");
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: fmt_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: formatted_src,
                },
            })
            .await;
        assert!(backend.formatting_edits_for_uri(&fmt_uri).await.is_none());
    }

    #[tokio::test]
    async fn wave6_lsp_remaining_branches_and_client_paths() {
        use std::fs;
        use tower_lsp::LspService;

        let tmp = std::env::temp_dir().join(format!("izel_lsp_w6_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let std_dir = tmp.join("std");
        fs::create_dir_all(&std_dir).unwrap();
        fs::write(tmp.join("notes.txt"), "not izel").unwrap();
        fs::write(std_dir.join("math.iz"), "forge sin(x: f64) -> f64 { x }\n").unwrap();
        let main_path = tmp.join("main.iz");
        let main_src = "draw std/math;\ndraw std/math;\ndraw missing_local;\nforge alpha() -> i64 { beta() }\n";
        fs::write(&main_path, main_src).unwrap();
        let other_path = tmp.join("other.iz");
        let other_src = "forge beta() -> i64 { unknown_callee() }\n";
        fs::write(&other_path, other_src).unwrap();

        // 1. collect_workspace_iz_files skips non-.iz files (L1223 F)
        let mut iz_files = Vec::new();
        Backend::collect_workspace_iz_files(&tmp, &mut iz_files, 0);
        assert!(iz_files
            .iter()
            .all(|p| p.extension().and_then(|s| s.to_str()) == Some("iz")));

        // 2. extract_drawn_std_modules deduplicates (L1292 F)
        let mods = Backend::extract_drawn_std_modules("draw std/math;\ndraw std/math;\n");
        assert_eq!(mods, vec!["math".to_string()]);

        // 3. extract_forge_spans edge cases: EOF after `forge`, unclosed `{`
        assert!(Backend::extract_forge_spans("forge").is_empty());
        assert!(Backend::extract_forge_spans("forge f() { let x = 1;").is_empty());

        // 4. collect_calls_in_span invalid span (L1404 T)
        assert!(Backend::collect_calls_in_span("forge a() {}", 10, 5).is_empty());
        assert!(Backend::collect_calls_in_span("forge a() {}", 0, 999).is_empty());

        // 5. draw_std_at_position past end_col (L1503 F)
        assert!(Backend::draw_std_at_position("draw std/math;   ", Position::new(0, 16)).is_none());

        // 6. resolve_std_module_path misses: missing in root, non-file URI, root file
        let non_file = Url::parse("untitled:foo.iz").unwrap();
        assert!(Backend::resolve_std_module_path(
            std::slice::from_ref(&tmp),
            Some(&non_file),
            "nope"
        )
        .is_none());
        let root_file = Url::parse("file:///a.iz").unwrap();
        assert!(Backend::resolve_std_module_path(&[], Some(&root_file), "nope").is_none());

        // 7. call context edge cases (L2645 F, L2651 F)
        assert!(Backend::find_active_call("a, b", 4).is_none());
        let _ = Backend::find_active_call("f(]", 3);

        // 8. extract_local_forge_signature edge cases (L2684-2785)
        assert!(Backend::extract_local_forge_signature("forge", "f").is_none());
        assert!(Backend::extract_local_forge_signature("forge(x)", "f").is_none());
        assert!(Backend::extract_local_forge_signature("forge   ", "f").is_none());
        assert!(
            Backend::extract_local_forge_signature("forge f<T -> U>(x: T) -> i64 { x }", "f")
                .is_some()
        );
        assert!(Backend::extract_local_forge_signature("forge f   ", "f").is_none());
        assert!(Backend::extract_local_forge_signature("forge f(x: i64", "f").is_none());
        assert!(Backend::extract_local_forge_signature("forge f() -> i64 /", "f").is_some());
        assert!(Backend::extract_local_forge_signature("forge f() -> i64 / a", "f").is_some());
        assert!(Backend::extract_local_forge_signature("forge f() -> i64 /~ c ~/", "f").is_some());

        // 9. parse_signature_params edge cases (L2833-2848)
        let params = Backend::parse_signature_params(
            "forge f(cb: Box<fn(i64) -> i64>, , arr: [i64, 2], x: i64)",
        );
        assert_eq!(params.len(), 3);

        // 10. extract_unresolved_ident edge cases (L3269-3295)
        let mk_diag = |msg: &str, range: Range| Diagnostic {
            range,
            message: msg.to_string(),
            ..Default::default()
        };
        assert!(Backend::extract_unresolved_ident(
            "x",
            &mk_diag(
                "Undefined 'unclosed",
                Range::new(Position::new(0, 0), Position::new(0, 0))
            )
        )
        .is_none());
        assert!(Backend::extract_unresolved_ident(
            "   ",
            &mk_diag(
                "Undefined '' and 'a-b'",
                Range::new(Position::new(0, 0), Position::new(0, 3))
            )
        )
        .is_none());
        assert_eq!(
            Backend::extract_unresolved_ident(
                "foo",
                &mk_diag(
                    "Undefined symbol",
                    Range::new(Position::new(0, 0), Position::new(0, 3))
                )
            )
            .as_deref(),
            Some("foo")
        );

        // 11. extract_adt_def_ids non-digit and duplicate (L3418-3422)
        assert_eq!(Backend::extract_adt_def_ids("adt# adt#7 adt#7"), vec![7]);

        // 12. collect_declared_type_names_for_var edge cases (L3541-3569)
        let decl_src = "shape Foo { a: i64 }\nalias MyA = Foo;\nalias MyB = i64;\nalias MyTup = (i64, i64);\nforge f1(p: Foo, p: Foo, q: i64, r: (i64, i64)) -> Foo { 0 }\nforge f2() -> i64 { 0 }\nforge f3() -> (i64, i64) { (0, 0) }\n";
        let toks = Backend::lex_tokens_with_source_id(decl_src, izel_span::SourceId(0));
        let cst = izel_parser::Parser::new(toks, decl_src.to_string()).parse_source_file();
        let ast = izel_ast_lower::Lowerer::new(decl_src).lower_module(&cst);
        let mut out_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&ast.items, "p", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "q", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "r", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "f1", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "f2", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "f3", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "MyA", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "MyB", &mut out_types);
        Backend::collect_declared_type_names_for_var(&ast.items, "MyTup", &mut out_types);
        assert_eq!(out_types, vec!["Foo".to_string()]);

        // 13. Backend WITH real client via LspService::new(|c| Backend::new(Some(c)))
        let (service, socket) = LspService::new(|c| Backend::new(Some(c)));
        let (_stdin_tx, stdin_rx) = tokio::io::duplex(64);
        let _drain = tokio::spawn(async move {
            let (dummy_svc, _) = LspService::new(|_| Backend::new(None));
            tower_lsp::Server::new(stdin_rx, tokio::io::sink(), socket)
                .serve(dummy_svc)
                .await;
        });
        let backend_with_client = service.inner();
        backend_with_client.initialized(InitializedParams {}).await;
        let main_uri = Url::from_file_path(&main_path).unwrap();
        let other_uri = Url::from_file_path(&other_path).unwrap();
        backend_with_client
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: main_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: main_src.to_string(),
                },
            })
            .await;
        // collect_all_documents loads std/math.iz into Vacant entry (L1271 T, L1273 T)
        let all_docs = backend_with_client
            .collect_all_documents(Some(&main_uri))
            .await;
        assert!(all_docs
            .iter()
            .any(|(u, _)| u.path().ends_with("std/math.iz")));

        // did_change_workspace_folders with non-file URI (L3732 F)
        backend_with_client
            .did_change_workspace_folders(DidChangeWorkspaceFoldersParams {
                event: WorkspaceFoldersChangeEvent {
                    added: vec![
                        WorkspaceFolder {
                            uri: non_file.clone(),
                            name: "nf".into(),
                        },
                        WorkspaceFolder {
                            uri: Url::from_file_path(&tmp).unwrap(),
                            name: "tmp".into(),
                        },
                    ],
                    removed: vec![],
                },
            })
            .await;

        // did_change_watched_files: CHANGED on open doc (L3755 T), CREATED on non-file & missing file, DELETED with client
        backend_with_client
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: vec![
                    FileEvent {
                        uri: main_uri.clone(),
                        typ: FileChangeType::CHANGED,
                    },
                    FileEvent {
                        uri: Url::parse("untitled:bad.iz").unwrap(),
                        typ: FileChangeType::CREATED,
                    },
                    FileEvent {
                        uri: Url::from_file_path(tmp.join("does_not_exist.iz")).unwrap(),
                        typ: FileChangeType::CREATED,
                    },
                    FileEvent {
                        uri: main_uri.clone(),
                        typ: FileChangeType::DELETED,
                    },
                ],
            })
            .await;
        backend_with_client
            .did_close(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier {
                    uri: main_uri.clone(),
                },
            })
            .await;

        // 14. Async endpoints edge cases on headless backend
        let backend = Backend::new(None);
        backend.initialized(InitializedParams {}).await;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: main_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: main_src.to_string(),
                },
            })
            .await;
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: other_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: other_src.to_string(),
                },
            })
            .await;

        // document_link with missing_local (L4918 F -> L4921 None)
        let links = backend
            .document_link(DocumentLinkParams {
                text_document: TextDocumentIdentifier {
                    uri: main_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(links.is_some());

        // prepare_call_hierarchy on workspace-only symbol `beta` from `main.iz` (L4767 F, L4775 F) & non-forge ident (L4780 T)
        let ch_ws = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone(),
                    },
                    position: Position::new(3, 24),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(ch_ws.is_some());
        let ch_none = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: other_uri.clone(),
                    },
                    position: Position::new(0, 24),
                },
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(ch_none.is_none());

        // outgoing_calls on unknown caller (L4872 F) and caller calling unknown_callee (L4874 F)
        let out_missing = backend
            .outgoing_calls(CallHierarchyOutgoingCallsParams {
                item: CallHierarchyItem {
                    name: "no_such_fn".into(),
                    kind: SymbolKind::FUNCTION,
                    tags: None,
                    detail: None,
                    uri: main_uri.clone(),
                    range: Range::default(),
                    selection_range: Range::default(),
                    data: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(out_missing.unwrap().is_empty());
        let out_unknown_callee = backend
            .outgoing_calls(CallHierarchyOutgoingCallsParams {
                item: CallHierarchyItem {
                    name: "beta".into(),
                    kind: SymbolKind::FUNCTION,
                    tags: None,
                    detail: None,
                    uri: other_uri.clone(),
                    range: Range::default(),
                    selection_range: Range::default(),
                    data: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(out_unknown_callee.unwrap().is_empty());

        // goto_implementation: unopened URI (L3992 F), whitespace (L3995 F), symbol without impl (L4014 T)
        let unopened = Url::parse("file:///tmp/unopened_w6.iz").unwrap();
        assert!(backend
            .goto_implementation(request::GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: unopened.clone()
                    },
                    position: Position::new(0, 0),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap()
            .is_none());
        assert!(backend
            .goto_implementation(request::GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone()
                    },
                    position: Position::new(3, 5),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap()
            .is_none());
        assert!(backend
            .goto_implementation(request::GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone()
                    },
                    position: Position::new(3, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap()
            .is_none());

        // goto_type_definition returning None (L3977 T)
        assert!(backend
            .goto_type_definition(request::GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: main_uri.clone()
                    },
                    position: Position::new(3, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap()
            .is_none());

        // code_action: no draw lines (L3180 None), last draw line without trailing newline (L3167 T), duplicate module (L3161 T)
        let ca_uri = Url::parse("file:///tmp/w6_ca.iz").unwrap();
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: ca_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "forge f() -> f64 { sin(1.0) + cos(1.0) }".into(),
                },
            })
            .await;
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: ca_uri.clone(),
                },
                range: Range::new(Position::new(0, 0), Position::new(0, 10)),
                context: CodeActionContext {
                    diagnostics: vec![
                        mk_diag(
                            "Undefined 'sin'",
                            Range::new(Position::new(0, 19), Position::new(0, 22)),
                        ),
                        mk_diag(
                            "Undefined 'cos'",
                            Range::new(Position::new(0, 30), Position::new(0, 33)),
                        ),
                    ],
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let ca_uri2 = Url::parse("file:///tmp/w6_ca2.iz").unwrap();
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: ca_uri2.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "draw std/io;".into(),
                },
            })
            .await;
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: ca_uri2.clone(),
                },
                range: Range::new(Position::new(0, 0), Position::new(0, 12)),
                context: CodeActionContext {
                    diagnostics: vec![mk_diag(
                        "Undefined 'sin'",
                        Range::new(Position::new(0, 0), Position::new(0, 3)),
                    )],
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        // code_action returning None (L4147 T)
        let ca_none = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: ca_uri2.clone(),
                },
                range: Range::default(),
                context: CodeActionContext {
                    diagnostics: vec![],
                    only: Some(vec![CodeActionKind::REFACTOR]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(ca_none.is_none());

        // selection_range on whitespace (L4514 F) + code_lens with nested forge inside block (L4604 F, L4652 F)
        let nested_uri = Url::parse("file:///tmp/w6_nested.iz").unwrap();
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: nested_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "   \nforge outer() { forge inner() {} }\n".into(),
                },
            })
            .await;
        let _ = backend
            .selection_range(SelectionRangeParams {
                text_document: TextDocumentIdentifier {
                    uri: nested_uri.clone(),
                },
                positions: vec![Position::new(0, 1), Position::new(1, 23)],
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .code_lens(CodeLensParams {
                text_document: TextDocumentIdentifier {
                    uri: nested_uri.clone(),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // hover/goto_definition on missing std module (L3792 F, L3852 F, L3874 T)
        let bad_std_uri = Url::parse("file:///tmp/w6_bad_std.iz").unwrap();
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: bad_std_uri.clone(),
                    language_id: "izel".into(),
                    version: 1,
                    text: "draw std/missing_mod;\n".into(),
                },
            })
            .await;
        let _ = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: bad_std_uri.clone(),
                    },
                    position: Position::new(0, 10),
                },
                work_done_progress_params: Default::default(),
            })
            .await;
        let _ = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: bad_std_uri.clone(),
                    },
                    position: Position::new(0, 10),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn wave7_lsp_branch_and_region_closure() {
        let backend = Backend::new(None);
        let tmp = std::env::temp_dir().join(format!(
            "izel_lsp_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp);

        // L1223: broken symlink (neither dir nor file) in workspace root
        #[cfg(unix)]
        {
            let _ =
                std::os::unix::fs::symlink(tmp.join("does_not_exist.iz"), tmp.join("dangling.iz"));
        }
        let mut files = Vec::new();
        Backend::collect_workspace_iz_files(&tmp, &mut files, 0);

        // L1337: unclosed brace hits EOF in extract_forge_spans
        let _ = Backend::extract_forge_spans("forge broken() { let x = 1");

        // L1501: draw_std_at_position with line past EOF
        assert!(Backend::draw_std_at_position("draw std/math;", Position::new(5, 0)).is_none());

        // L2017: draw at EOF with no following tokens
        let mut mod_names = std::collections::HashSet::new();
        mod_names.insert("foo".to_string());
        let _ = Backend::draw_dependencies("draw", &mod_names);

        // L2123: self-drawing module (dep == &name)
        let self_uri = Url::from_file_path(tmp.join("selfmod.iz")).unwrap();
        backend
            .upsert_document(
                self_uri.clone(),
                "draw selfmod;\nforge main() -> i64 { 0 }\n".to_string(),
            )
            .await;
        let _ = backend.collect_analyzed_documents(Some(&self_uri)).await;

        // L2712, L2724, L2738: extract_local_forge_signature edge cases
        let _ = Backend::extract_local_forge_signature("forge f<T -> U>   (x: i64) -> i64 {}", "f");
        let _ = Backend::extract_local_forge_signature("forge g(x: str = \"unterminated", "g");

        // L2833, L2841: parse_signature_params with '->' and comma inside parens
        let params = Backend::parse_signature_params("forge h(cb: (i64, i64) -> i64, y: i64)");
        assert_eq!(params.len(), 2);

        // L2866, L2868: build_signature_help None paths
        assert!(Backend::build_signature_help("let x = 1;", Position::new(0, 5)).is_none());
        assert!(Backend::build_signature_help("unknown_fn_xyz(1", Position::new(0, 16)).is_none());

        // L3083 (formatted == source), L3161 (duplicate std module), L3167 (no trailing newline), L3180 (no draw lines)
        let ca_uri = Url::from_file_path(tmp.join("ca.iz")).unwrap();
        let src_no_draw =
            "forge main() -> i64 {\n    let a = abs(-1)\n    let b = sqrt(4.0)\n    return 0\n}\n";
        let formatted_no_draw = izel_fmt::format_source(src_no_draw);
        backend
            .upsert_document(ca_uri.clone(), formatted_no_draw)
            .await;
        let d1 = Diagnostic {
            range: Range::new(Position::new(1, 12), Position::new(1, 15)),
            message: "undefined identifier `abs`".to_string(),
            ..Default::default()
        };
        let d2 = Diagnostic {
            range: Range::new(Position::new(2, 12), Position::new(2, 16)),
            message: "undefined identifier `sqrt`".to_string(),
            ..Default::default()
        };
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: ca_uri.clone(),
                },
                range: Range::default(),
                context: CodeActionContext {
                    diagnostics: vec![d1.clone(), d2],
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        // L3167: single draw line at EOF with no trailing newline
        backend
            .upsert_document(ca_uri.clone(), "draw std/io;".to_string())
            .await;
        let _ = backend
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: ca_uri.clone(),
                },
                range: Range::default(),
                context: CodeActionContext {
                    diagnostics: vec![d1],
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // L3564-3569: alias target type extraction + goto_type_definition on alias & untyped symbol
        let td_uri = Url::from_file_path(tmp.join("td.iz")).unwrap();
        let td_src = "shape Point { x: i64 }\nalias Pt = Point\nforge main(p: Pt) -> i64 {\n    let q = ghost_ident\n    return 0\n}\n";
        backend
            .upsert_document(td_uri.clone(), td_src.to_string())
            .await;
        let _ = backend
            .goto_type_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: td_uri.clone(),
                    },
                    position: Position::new(1, 7),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        let _ = backend
            .goto_type_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: td_uri.clone(),
                    },
                    position: Position::new(3, 14),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        // L3874: goto_definition on undefined identifier `ghost_ident`
        let _ = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: td_uri.clone(),
                    },
                    position: Position::new(3, 14),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // L3755: did_change_watched_files CHANGED for a file NOT yet opened in backend
        let watched_path = tmp.join("watched_new.iz");
        std::fs::write(&watched_path, "forge watched_fn() -> i64 { 1 }\n").unwrap();
        let watched_uri = Url::from_file_path(&watched_path).unwrap();
        backend
            .did_change_watched_files(DidChangeWatchedFilesParams {
                changes: vec![FileEvent {
                    uri: watched_uri.clone(),
                    typ: FileChangeType::CHANGED,
                }],
            })
            .await;

        // L4188: semantic_tokens_range on an unopened URI
        let missing_uri = Url::from_file_path(tmp.join("never_opened.iz")).unwrap();
        let _ = backend
            .semantic_tokens_range(SemanticTokensRangeParams {
                text_document: TextDocumentIdentifier { uri: missing_uri },
                range: Range::new(Position::new(0, 0), Position::new(1, 0)),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;

        // L4745: prepare_call_hierarchy with cursor before any identifier (leading spaces)
        let ch_uri = Url::from_file_path(tmp.join("ch.iz")).unwrap();
        backend
            .upsert_document(ch_uri.clone(), "    forge foo() -> i64 { 0 }\n".to_string())
            .await;
        let _ = backend
            .prepare_call_hierarchy(CallHierarchyPrepareParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: ch_uri },
                    position: Position::new(0, 1),
                },
                work_done_progress_params: Default::default(),
            })
            .await;

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn wave9_lsp_remaining_branches_closure() {
        let tmp = std::env::temp_dir().join(format!("izel_lsp_w9_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("std")).unwrap();
        std::fs::write(tmp.join("std/badutf8.iz"), [0xffu8, 0xfe, 0xfd]).unwrap();
        std::fs::write(tmp.join("std/goodmod.iz"), "forge ok() -> i64 { give 1 }\n").unwrap();

        let (service, _) = LspService::new(|c| Backend::new(Some(c)));
        let uri = Url::from_file_path(tmp.join("main.iz")).unwrap();
        let src = "draw std/badutf8;\ndraw std/goodmod;\nforge f() { let x = 1\n";
        {
            let mut roots = service.inner().workspace_roots.write().await;
            roots.push(tmp.clone());
            roots.push(std::path::PathBuf::from("rel_root_nonabs"));
        }
        {
            let mut docs = service.inner().documents.write().await;
            docs.insert(uri.clone(), src.to_string());
        }
        let _ = service.inner().collect_all_documents(Some(&uri)).await;

        let _ = Backend::extract_forge_spans(src);
        let _ = Backend::extract_drawn_std_modules("draw");
        let sig_src = "forge f<T: fn() -> i64>(cb: fn() -> i64) -> i64 { give 0 }\nforge eof_g<T>";
        let _ = Backend::extract_local_forge_signature(sig_src, "f");
        let _ = Backend::extract_local_forge_signature(sig_src, "eof_g");
        let _ = Backend::parse_signature_params("forge f(cb: fn() -> i64, x: i64) -> i64");

        let dup_diag = |msg: &str| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 5)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: msg.to_string(),
            ..Default::default()
        };
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: Range::new(Position::new(0, 0), Position::new(0, 5)),
            context: CodeActionContext {
                diagnostics: vec![
                    dup_diag("Undefined function 'json_parse'"),
                    dup_diag("Undefined function 'json_stringify'"),
                ],
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let _ = Backend::build_code_actions_for_document(
            &uri,
            "forge main() { json_parse(\"a\"); json_stringify(1); }",
            &params,
        );
        let _ = Backend::build_code_actions_for_document(
            &uri,
            "draw std/math;\nforge main() { json_parse(\"a\"); }\n",
            &params,
        );
        let bad_utf8_diag = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 100)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "unresolved symbol".to_string(),
            ..Default::default()
        };
        let _ = Backend::extract_unresolved_ident("é", &bad_utf8_diag);

        let ast_src = r#"
shape Custom {}
impl Custom {
    const C: i64 = 1
    forge m(self) -> i64 { give 0 }
}
type Other = Custom
type MyVar = Custom
type MyVar = Custom
type MyVar = i64
type MyVar = [i64]
"#;
        let mut lexer = izel_lexer::Lexer::new(ast_src, izel_span::SourceId(0));
        let mut toks = Vec::new();
        loop {
            let t = lexer.next_token();
            let eof = t.kind == izel_lexer::TokenKind::Eof;
            toks.push(t);
            if eof {
                break;
            }
        }
        let root = izel_parser::Parser::new(toks, ast_src.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(ast_src).lower_module(&root);
        let mut locs = Vec::new();
        Backend::collect_impl_locations_in_items(&uri, ast_src, &module.items, "m", &mut locs);
        let mut type_names = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "MyVar", &mut type_names);
        assert!(type_names.contains(&"Custom".to_string()));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn wave10_lsp_remaining_branches() {
        // L2016 F: draw at very end of file
        let mut mods = std::collections::HashSet::new();
        mods.insert("foo".to_string());
        let deps = Backend::draw_dependencies("draw", &mods);
        assert!(deps.is_empty());

        // L2830 F: '>' at index 0 inside signature params
        let params = Backend::parse_signature_params("forge f(>)");
        assert_eq!(params.len(), 1);

        // L3158 T (duplicate std module suggestion) & L3164 F (last draw line ends with newline)
        let uri = Url::parse("file:///tmp/wave10_lsp_actions.iz").unwrap();
        let src = "draw std/math;
";
        let d1 = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            message: "undefined identifier `vec_len`".to_string(),
            ..Default::default()
        };
        let d2 = Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            message: "undefined identifier `vec_cap`".to_string(),
            ..Default::default()
        };
        let params_ca = CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            context: CodeActionContext {
                diagnostics: vec![d1, d2],
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let actions = Backend::build_code_actions_for_document(&uri, src, &params_ca);
        assert!(!actions.is_empty());

        // L3500 F: impl block containing non-Forge item (Alias)
        // L3562 F: Alias with function/tuple type where ast_type_base_name returns None
        let src_ast = "shape S {}
impl S { alias Inner = i32; forge m() {} }
alias Tup = (i32, i32);
";
        let mut lexer = izel_lexer::Lexer::new(src_ast, izel_span::SourceId(0));
        let mut tokens = Vec::new();
        loop {
            let tok = lexer.next_token();
            let eof = tok.kind == izel_lexer::TokenKind::Eof;
            tokens.push(tok);
            if eof {
                break;
            }
        }
        let cst = izel_parser::Parser::new(tokens, src_ast.to_string()).parse_source_file();
        let ast_mod = izel_ast_lower::Lowerer::new(src_ast).lower_module(&cst);
        let mut impl_locs = Vec::new();
        Backend::collect_impl_locations_in_items(
            &uri,
            src_ast,
            &ast_mod.items,
            "S",
            &mut impl_locs,
        );
        assert!(!impl_locs.is_empty());
        // Direct AST items to cover L3499 F (non-Forge item in Impl) and L3561 F (Alias with Type::Error)
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(1),
            izel_span::SourceId(0),
        );
        let synthetic_items = vec![
            izel_parser::ast::Item::Impl(izel_parser::ast::Impl {
                attributes: vec![],
                weave: None,
                target: izel_parser::ast::Type::Prim("S".to_string()),
                items: vec![izel_parser::ast::Item::Alias(izel_parser::ast::Alias {
                    attributes: vec![],
                    visibility: izel_parser::ast::Visibility::Open,
                    name: "Inner".to_string(),
                    ty: izel_parser::ast::Type::Error,
                    span: sp,
                })],
                span: sp,
            }),
            izel_parser::ast::Item::Alias(izel_parser::ast::Alias {
                attributes: vec![],
                visibility: izel_parser::ast::Visibility::Open,
                name: "ErrAlias".to_string(),
                ty: izel_parser::ast::Type::Error,
                span: sp,
            }),
        ];
        Backend::collect_impl_locations_in_items(
            &uri,
            src_ast,
            &synthetic_items,
            "S",
            &mut impl_locs,
        );
        let mut declared = Vec::new();
        Backend::collect_declared_type_names_for_var(&synthetic_items, "ErrAlias", &mut declared);
        assert!(declared.is_empty());

        // L1270 F: relative workspace root containing std/io.iz causes Url::from_file_path to return Err
        let backend = Backend::new(None);
        backend
            .workspace_roots
            .write()
            .await
            .push(std::path::PathBuf::from("."));
        backend
            .documents
            .write()
            .await
            .insert(uri.clone(), "draw std/io;\nforge main() {}\n".to_string());
        let _ = backend.collect_all_documents(Some(&uri)).await;

        // Wave 11: L1270 F with relative root containing actual std/io.iz (../../std/io.iz)
        let backend_rel = Backend::new(None);
        backend_rel
            .workspace_roots
            .write()
            .await
            .push(std::path::PathBuf::from("../.."));
        backend_rel
            .documents
            .write()
            .await
            .insert(uri.clone(), "draw std/io;\nforge main() {}\n".to_string());
        let _ = backend_rel.collect_all_documents(None).await;

        // Wave 11: L3243 & L3244 None paths in parse_std_module_from_sig
        assert_eq!(Backend::parse_std_module_from_sig("fn foo()"), None);
        assert_eq!(Backend::parse_std_module_from_sig("fn foo(std/io"), None);

        // Wave 11: L3177 None (auto-import quick-fix when file has NO existing draw/import)
        let backend_qa = Backend::new(None);
        let qa_uri = Url::parse("file:///tmp/wave11_no_draw.iz").unwrap();
        let qa_src = "forge main() {\n    vec_new(4);\n}\n".to_string();
        backend_qa
            .documents
            .write()
            .await
            .insert(qa_uri.clone(), qa_src);
        let qa_diag = Diagnostic {
            range: Range::new(Position::new(1, 4), Position::new(1, 11)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "undefined identifier `vec_new`".to_string(),
            ..Default::default()
        };
        let actions = backend_qa
            .code_action(CodeActionParams {
                text_document: TextDocumentIdentifier { uri: qa_uri },
                range: qa_diag.range,
                context: CodeActionContext {
                    diagnostics: vec![qa_diag],
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        assert!(actions.is_some());
    }

    #[test]
    fn test_find_references_for_rename_respects_resolved_def_boundaries() {
        let uri_a = Url::parse("file:///a.iz").unwrap();
        let uri_b = Url::parse("file:///b.iz").unwrap();
        let r = Range::new(Position::new(0, 0), Position::new(0, 1));
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(1),
            izel_span::SourceId(0),
        );
        let mk = |is_def: bool, def: Option<usize>| SymbolOccurrence {
            name: "x".into(),
            span: sp,
            resolved_def: def.map(izel_resolve::DefId),
            range: r,
            is_definition: is_def,
            decl_kind: None,
            type_info: None,
        };
        let occ_def1 = mk(true, Some(1));
        let occ_use1 = mk(false, Some(1));
        let occ_def2 = mk(true, Some(2));
        let occ_unres = mk(false, None);
        let docs = vec![
            DocumentAnalysis {
                uri: uri_a.clone(),
                symbols: vec![occ_def1.clone(), occ_use1.clone(), occ_def2.clone()],
            },
            DocumentAnalysis {
                uri: uri_b.clone(),
                symbols: vec![occ_unres.clone()],
            },
        ];
        // Renaming resolved DefId(1) includes strictly DefId(1) (never DefId(2) or unresolved idents)
        let refs_resolved = Backend::find_references_for_rename(&docs, &occ_def1);
        assert_eq!(refs_resolved.len(), 2);
        assert!(refs_resolved
            .iter()
            .all(|(_, o)| o.resolved_def == Some(izel_resolve::DefId(1))));

        // Renaming unresolved ref includes unresolved + definitions, never resolved non-def use
        let refs_unres = Backend::find_references_for_rename(&docs, &occ_unres);
        assert_eq!(refs_unres.len(), 3);
        assert!(refs_unres
            .iter()
            .all(|(_, o)| o.resolved_def.is_none() || o.is_definition));
    }

    #[tokio::test]
    async fn test_v034_analysis_cache_hit_invalidation_and_stdlib_hover() {
        let backend = Backend::new(None);
        let uri = Url::parse("file:///v034_cache_demo.iz").unwrap();
        backend
            .upsert_document(
                uri.clone(),
                "forge alpha() -> int { give 1 }\nforge main() -> int { give alpha() }\n"
                    .to_string(),
            )
            .await;

        // First call populates cache (cache miss)
        let first = backend.collect_analyzed_documents(Some(&uri)).await;
        assert_eq!(first.len(), 1);
        assert!(backend.analysis_cache.read().await.is_some());

        // Second call with identical content hits cache
        let second = backend.collect_analyzed_documents(Some(&uri)).await;
        assert_eq!(second.len(), 1);
        assert_eq!(first[0].symbols.len(), second[0].symbols.len());

        // Different snapshot hash (when cache has stale hash) misses and refreshes
        if let Some((ref mut h, _)) = *backend.analysis_cache.write().await {
            *h = h.wrapping_add(1);
        }
        let refreshed = backend.collect_analyzed_documents(Some(&uri)).await;
        assert_eq!(refreshed.len(), 1);

        // Upsert invalidates cache
        backend
            .upsert_document(uri.clone(), "forge beta() -> int { give 2 }\n".to_string())
            .await;
        assert!(backend.analysis_cache.read().await.is_none());
        let updated = backend.collect_analyzed_documents(Some(&uri)).await;
        assert!(updated[0].symbols.iter().any(|s| s.name == "beta"));

        // Sibling document stays cached in per-document CST cache when only one file changes
        let uri2 = Url::parse("file:///v034_sibling.iz").unwrap();
        backend
            .upsert_document(
                uri2.clone(),
                "forge gamma() -> int { give 3 }\n".to_string(),
            )
            .await;
        let _both = backend.collect_analyzed_documents(Some(&uri)).await;
        assert!(backend.cst_cache.read().await.contains_key(&uri2));
        backend
            .upsert_document(uri.clone(), "forge beta2() -> int { give 4 }\n".to_string())
            .await;
        assert!(backend.cst_cache.read().await.contains_key(&uri2));
        let _both2 = backend.collect_analyzed_documents(Some(&uri)).await;
        if let Some((h, _)) = backend.cst_cache.write().await.get_mut(&uri2) {
            *h = h.wrapping_add(1);
        }
        *backend.analysis_cache.write().await = None;
        let _both3 = backend.collect_analyzed_documents(Some(&uri)).await;
        backend.remove_document(&uri2).await;

        // Remove invalidates cache
        backend.remove_document(&uri).await;
        assert!(backend.analysis_cache.read().await.is_none());

        // New v0.33.0 std/collections signatures present
        assert!(BUILTIN_STD_SIGNATURES
            .iter()
            .any(|(n, _)| *n == "vec_push_grow"));
        assert!(BUILTIN_STD_SIGNATURES
            .iter()
            .any(|(n, _)| *n == "strmap_put"));
    }

    #[tokio::test]
    async fn upsert_document_skips_invalidation_when_unchanged() {
        let backend = Backend::new(None);
        let uri = Url::parse("file:///tmp/noop_upsert.iz").unwrap();
        backend
            .upsert_document(uri.clone(), "forge f() -> int { give 1 }".into())
            .await;
        let _ = backend.collect_analyzed_documents(Some(&uri)).await;
        backend
            .upsert_document(uri.clone(), "forge f() -> int { give 1 }".into())
            .await;
        assert!(backend.analysis_cache.read().await.is_some());
    }

    #[test]
    fn utf8_and_bounds_safe_slicing_helpers() {
        let src = r#"foo("é", 1)"#;
        // Byte 6 is inside the 2-byte UTF-8 sequence for 'é'
        assert_eq!(
            Backend::find_active_call(src, 6),
            Some(("foo".to_string(), 0))
        );
        assert!(Backend::collect_calls_in_span(src, 6, src.len()).is_empty());
        assert!(Backend::collect_calls_in_span(src, 0, src.len() + 10).is_empty());
    }

    #[test]
    fn test_v0870_lsp_traverses_dual_and_bridge_items() {
        let source = r#"
shape Packet { len: i32 }
dual Codec {
    impl Packet {
        forge encode(pkt: Packet) -> Packet { give pkt }
    }
}
bridge "C" {
    forge ext_send(p: Packet) -> Packet;
}
"#;
        let uri = Url::parse("file:///v0870_dual_bridge.iz").unwrap();
        let mut impls = Vec::new();
        Backend::collect_impl_locations_for_symbol(&uri, source, "Packet", &mut impls);
        assert!(
            !impls.is_empty(),
            "expected impl inside dual to be discovered"
        );

        let tokens = Backend::lex_tokens_with_source_id(source, izel_span::SourceId(0));
        let cst = izel_parser::Parser::new(tokens, source.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(source).lower_module(&cst);

        let mut dual_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "pkt", &mut dual_types);
        assert!(dual_types.contains(&"Packet".to_string()));

        let mut bridge_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "p", &mut bridge_types);
        assert!(bridge_types.contains(&"Packet".to_string()));
    }

    #[test]
    fn test_v0890_weave_method_declared_type_names() {
        let source = r#"
shape Config {
    port: i32,
}
shape Output {
    code: i32,
}
weave Builder {
    forge create(cfg: Config) -> Output;
}
"#;
        let tokens = Backend::lex_tokens_with_source_id(source, izel_span::SourceId(0));
        let cst = izel_parser::Parser::new(tokens, source.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(source).lower_module(&cst);

        let mut param_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "cfg", &mut param_types);
        assert_eq!(param_types, vec!["Config".to_string()]);

        let mut ret_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "create", &mut ret_types);
        assert_eq!(ret_types, vec!["Output".to_string()]);
    }

    #[test]
    fn test_v0880_static_item_declared_type_names() {
        let source = r#"
struct Config {
    port: i32,
}
static GLOBAL_CFG: Config = Config { port: 8080 };
static GLOBAL_COUNT: i32 = 42;
"#;
        let tokens = Backend::lex_tokens_with_source_id(source, izel_span::SourceId(0));
        let cst = izel_parser::Parser::new(tokens, source.to_string()).parse_source_file();
        let module = izel_ast_lower::Lowerer::new(source).lower_module(&cst);

        let mut cfg_types = Vec::new();
        Backend::collect_declared_type_names_for_var(&module.items, "GLOBAL_CFG", &mut cfg_types);
        assert_eq!(cfg_types, vec!["Config".to_string()]);
        // Duplicate call hits !out.contains(&ty_name) == false
        Backend::collect_declared_type_names_for_var(&module.items, "GLOBAL_CFG", &mut cfg_types);
        assert_eq!(cfg_types, vec!["Config".to_string()]);

        // Static with non-named type (ast_type_base_name == None)
        let synthetic_static = izel_parser::ast::Item::Static(izel_parser::ast::Static {
            name: "ANON_STATIC".to_string(),
            ty: izel_parser::ast::Type::Path(vec![], vec![]),
            value: None,
            is_mut: false,
            visibility: izel_parser::ast::Visibility::Open,
            attributes: vec![],
            span: izel_span::Span::dummy(),
        });
        let mut anon_types = Vec::new();
        Backend::collect_declared_type_names_for_var(
            &[synthetic_static],
            "ANON_STATIC",
            &mut anon_types,
        );
        assert!(anon_types.is_empty());

        let mut count_types = Vec::new();
        Backend::collect_declared_type_names_for_var(
            &module.items,
            "GLOBAL_COUNT",
            &mut count_types,
        );
        assert!(count_types.is_empty());
    }

    #[test]
    fn test_v0900_collect_impl_locations_traverses_bridge() {
        let src = "impl Widget {}";
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(src.len() as u32),
            izel_span::SourceId(0),
        );
        let bridge_item = izel_parser::ast::Item::Bridge(izel_parser::ast::Bridge {
            abi: Some("C".to_string()),
            items: vec![izel_parser::ast::Item::Impl(izel_parser::ast::Impl {
                target: izel_parser::ast::Type::Path(vec!["Widget".to_string()], vec![]),
                weave: None,
                items: vec![],
                attributes: vec![],
                span: sp,
            })],
            attributes: vec![],
            span: sp,
        });
        let uri = Url::parse("file:///bridge_impl.iz").unwrap();
        let mut out = Vec::new();
        Backend::collect_impl_locations_in_items(&uri, src, &[bridge_item], "Widget", &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn test_v01000_filter_completion_items_by_cursor_and_context() {
        let items = vec![
            CompletionItem {
                label: "forge".to_string(),
                kind: Some(CompletionItemKind::KEYWORD),
                ..Default::default()
            },
            CompletionItem {
                label: "foo_bar".to_string(),
                kind: Some(CompletionItemKind::FUNCTION),
                ..Default::default()
            },
            CompletionItem {
                label: "FooBar".to_string(),
                kind: Some(CompletionItemKind::STRUCT),
                ..Default::default()
            },
        ];
        // Empty prefix keeps all items
        let all = Backend::filter_completion_items_for_position(
            "   ",
            Position::new(0, 2),
            None,
            items.clone(),
        );
        assert_eq!(all.len(), 3);

        // Prefix filters case-insensitively and prefers exact case first
        let pref = Backend::filter_completion_items_for_position(
            "let x = foo",
            Position::new(0, 11),
            None,
            items.clone(),
        );
        let labels: Vec<&str> = pref.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, vec!["foo_bar", "FooBar"]);

        // Colon trigger (`:`) and dot without context exclude keywords
        let colon_ctx = CompletionContext {
            trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
            trigger_character: Some(":".to_string()),
        };
        let colon_res = Backend::filter_completion_items_for_position(
            "foo::",
            Position::new(0, 5),
            Some(&colon_ctx),
            items.clone(),
        );
        assert!(colon_res
            .iter()
            .all(|i| i.kind != Some(CompletionItemKind::KEYWORD)));
        let dot_no_ctx = Backend::filter_completion_items_for_position(
            "obj.",
            Position::new(0, 4),
            None,
            items.clone(),
        );
        assert!(dot_no_ctx
            .iter()
            .all(|i| i.kind != Some(CompletionItemKind::KEYWORD)));

        // Member/path trigger excludes keywords
        let ctx = CompletionContext {
            trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
            trigger_character: Some(".".to_string()),
        };
        let member = Backend::filter_completion_items_for_position(
            "obj.",
            Position::new(0, 4),
            Some(&ctx),
            items.clone(),
        );
        assert!(member
            .iter()
            .all(|i| i.kind != Some(CompletionItemKind::KEYWORD)));

        // Path :: trigger without explicit context also excludes keywords
        let path_items = Backend::filter_completion_items_for_position(
            "std::",
            Position::new(0, 5),
            None,
            items,
        );
        assert!(path_items
            .iter()
            .all(|i| i.kind != Some(CompletionItemKind::KEYWORD)));
    }

    #[test]
    fn test_v01010_completion_utf8_prefix_and_single_colon_keeps_keywords() {
        let items = vec![
            CompletionItem {
                label: "forge".to_string(),
                kind: Some(CompletionItemKind::KEYWORD),
                ..Default::default()
            },
            CompletionItem {
                label: "int".to_string(),
                kind: Some(CompletionItemKind::KEYWORD),
                ..Default::default()
            },
        ];
        // Multibyte UTF-8 character immediately before identifier prefix must not panic
        let src = "// café
let x: fo";
        let filtered = Backend::filter_completion_items_for_position(
            src,
            Position::new(1, 9),
            None,
            items.clone(),
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].label, "forge");

        // Multibyte char directly preceding cursor with empty prefix (e.g., "let x = €")
        let src_mb = "let x = €";
        let filtered_mb = Backend::filter_completion_items_for_position(
            src_mb,
            Position::new(0, 9),
            None,
            items.clone(),
        );
        assert_eq!(filtered_mb.len(), 2);

        // Single ':' trigger (type annotation) must NOT suppress keywords
        let colon_ctx = CompletionContext {
            trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
            trigger_character: Some(":".to_string()),
        };
        let colon_items = Backend::filter_completion_items_for_position(
            "let x:",
            Position::new(0, 6),
            Some(&colon_ctx),
            items,
        );
        assert_eq!(colon_items.len(), 2);
    }

    #[test]
    fn test_v01080_build_diagnostics_surfaces_parser_syntax_errors() {
        let diags = Backend::build_diagnostics("forge main() { ) }");
        assert!(
            diags
                .iter()
                .any(|d| d.source.as_deref() == Some("izel_parser")
                    && d.code == Some(NumberOrString::String("E0101".to_string()))),
            "expected izel_parser E0101 diagnostic, got: {diags:?}"
        );
    }

    #[test]
    fn test_v01090_lsp_bind_keyword_sig_literals_and_utf16_draw() {
        assert!(!Backend::is_valid_identifier_name("bind"));

        // Signature extraction & parameter parsing with ')' and ',' inside string/char/comment
        let src =
            "forge greet(a: str = \"a,b)c\", b: char = ')', /~ ) , ~/ c: int) -> int { give c }\n";
        let sig = Backend::extract_local_forge_signature(src, "greet").expect("sig");
        assert!(sig.contains("c: int"), "sig truncated early: {sig}");
        let params = Backend::parse_signature_params(&sig);
        assert_eq!(params.len(), 3, "params mis-split: {params:?}");

        // UTF-16 column offsets with multibyte leading whitespace (\u{3000} is 3 UTF-8 bytes, 1 UTF-16 unit)
        let line_any = "\u{3000}draw std/math";
        let (m1, (s1, e1)) = Backend::parse_draw_any_line(line_any).expect("draw any");
        assert_eq!(m1, "std/math");
        assert_eq!((s1, e1), (6, 14));
        let (m2, (s2, e2)) = Backend::parse_draw_std_line(line_any).expect("draw std");
        assert_eq!(m2, "math");
        assert_eq!((s2, e2), (6, 14));
    }

    #[test]
    fn test_v01130_parse_draw_any_line_empty_path() {
        assert!(Backend::parse_draw_any_line("draw \"\"").is_none());
    }

    #[test]
    fn test_v100_lsp_builtin_std_signatures_match_stdlib_sources() {
        fn parse_forge_types(sig: &str) -> (Vec<String>, String) {
            let open = sig.find('(').expect("missing '(' in signature");
            let close = sig[open..].find(')').expect("missing ')' in signature") + open;
            let params_str = sig[open + 1..close].trim();
            let param_types: Vec<String> = if params_str.is_empty() {
                Vec::new()
            } else {
                params_str
                    .split(',')
                    .map(|p| {
                        p.split_once(':')
                            .expect("param missing ':'")
                            .1
                            .trim()
                            .to_string()
                    })
                    .collect()
            };
            let ret_type = match sig[close + 1..].split_once("->") {
                Some((_, after_arrow)) => after_arrow
                    .trim()
                    .split(|c: char| c.is_whitespace() || c == '{')
                    .next()
                    .unwrap_or("void")
                    .to_string(),
                None => "void".to_string(),
            };
            (param_types, ret_type)
        }

        let std_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../std");
        let expected: &[(&str, &str)] = &[
            ("ui.iz", "ui_window_open"),
            ("ui.iz", "ui_window_clear"),
            ("ui.iz", "ui_window_fill_rect"),
            ("ui.iz", "ui_window_draw_text"),
            ("ui.iz", "ui_window_present"),
            ("ui.iz", "ui_window_push_event"),
            ("ui.iz", "ui_window_poll_event"),
            ("ui.iz", "ui_window_get_pixel"),
            ("ui.iz", "ui_window_close"),
            ("ui.iz", "ui_win_event_kind"),
            ("ui.iz", "ui_win_event_x"),
            ("ui.iz", "ui_win_event_y"),
            ("http.iz", "https_request"),
            ("http.iz", "https_get"),
            ("http.iz", "https_post_json"),
            ("http.iz", "http_get_url"),
            ("fs.iz", "fs_read_text"),
            ("fs.iz", "fs_write_text"),
            ("fs.iz", "fs_append_text"),
            ("json.iz", "json_get_str"),
            ("json.iz", "json_get_int"),
            ("json.iz", "json_obj_join"),
            ("str.iz", "str_join2"),
            ("str.iz", "str_repeat"),
        ];

        assert_eq!(expected.len(), 24);
        // Verify all BUILTIN_STD_SIGNATURES entries against their std/*.iz declarations
        let mut checked_all = 0usize;
        for &(func, lsp_sig) in BUILTIN_STD_SIGNATURES {
            if let Some(mod_part) = lsp_sig
                .rsplit("(std/")
                .next()
                .and_then(|s| s.strip_suffix(')'))
            {
                let p = std_dir.join(format!("{mod_part}.iz"));
                if p.is_file() {
                    let src = std::fs::read_to_string(&p)
                        .unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()));
                    let needle = format!("forge {func}(");
                    let std_line = src
                        .lines()
                        .map(str::trim)
                        .find(|l| l.starts_with(&needle))
                        .unwrap_or_else(|| panic!("missing `{needle}` in std/{mod_part}.iz"));
                    assert_eq!(
                        parse_forge_types(lsp_sig),
                        parse_forge_types(std_line),
                        "LSP signature mismatch for `{func}` in std/{mod_part}.iz: lsp=`{lsp_sig}` vs std=`{std_line}`"
                    );
                    checked_all += 1;
                }
            }
        }
        assert!(
            checked_all >= 294,
            "expected >= 294 std signatures verified, got {checked_all}"
        );
        for (file, func) in expected {
            let src = std::fs::read_to_string(std_dir.join(file))
                .unwrap_or_else(|e| panic!("failed to read std/{file}: {e}"));
            let needle = format!("forge {func}(");
            let std_line = src
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with(&needle))
                .unwrap_or_else(|| panic!("missing `{needle}` in std/{file}"));
            let (std_params, std_ret) = parse_forge_types(std_line);

            let lsp_sig = BUILTIN_STD_SIGNATURES
                .iter()
                .find(|(name, _)| name == func)
                .unwrap_or_else(|| panic!("missing `{func}` in BUILTIN_STD_SIGNATURES"))
                .1;
            let (lsp_params, lsp_ret) = parse_forge_types(lsp_sig);

            assert_eq!(
                lsp_params, std_params,
                "parameter types mismatch for `{func}`: LSP={lsp_sig} vs std/{file}=`{std_line}`"
            );
            assert_eq!(
                lsp_ret, std_ret,
                "return type mismatch for `{func}`: LSP={lsp_sig} vs std/{file}=`{std_line}`"
            );
        }
    }
}
