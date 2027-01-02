# 12. Everyday Izel Cookbook (Rust & Python Rosetta Stone)

Izel combines systems-level native performance (LLVM 17 AOT & JIT) with ergonomics designed for everyday scripting, CLI tools, data pipelines, and services. This chapter maps common Rust and Python idioms directly to idiomatic Izel `v1.0.0`.

## Quick Rosetta Stone

| Everyday Task | Python | Rust | Izel (`v1.0.0`) |
| --- | --- | --- | --- |
| Initialize a project in `.` | `uv init` / `poetry init` | `cargo init` | `izel init` (`--bin`, `--lib`, `--workspace`) |
| Create a new project | `uv init app` | `cargo new app` | `izel new app` |
| Trim whitespace | `s.strip()` | `s.trim()` | `trim(s)` (`std/str`) |
| Slice substring | `s[a:b]` | `&s[a..b]` | `slice(s, a, b)` (`std/str`) |
| Concatenate strings | `a + b` | `format!("{a}{b}")` | `concat(a, b)` (`std/str`) |
| Replace substring | `s.replace(f, t)` | `s.replace(f, t)` | `replace(s, f, t)` (`std/str`) |
| Lower / Upper case | `s.lower()` / `s.upper()` | `s.to_lowercase()` | `to_lower(s)` / `to_upper(s)` (`std/str`) |
| Join paths | `os.path.join(a, b)` | `Path::new(a).join(b)` | `path_join(a, b)` (`std/path`) |
| Basename / Dirname | `os.path.basename(p)` | `p.file_name()` | `path_basename(p)` / `path_dirname(p)` (`std/path`) |
| Extension / Stem | `Path(p).suffix` / `.stem` | `p.extension()` / `.file_stem()` | `path_ext(p)` / `path_stem(p)` (`std/path`) |
| Env var with fallback | `os.getenv("K", "def")` | `env::var("K").unwrap_or(...)` | `env_get_or("K", "def")` (`std/env`) |
| Count lines in a file | `len(open(p).readlines())` | `read_to_string(p)?.lines().count()` | `fs_line_count(p)` (`std/fs`) |
| Struct literal shorthand | dataclass kwargs | `Point { x, y }` | `Point { x, y }` |
| Zero-arg closure | `lambda: expr` | `\|\| expr` | `bind \|\| expr` |
| Uninstall toolchain | `pip uninstall` | `rustup self uninstall` | `install.sh --uninstall` / `install.ps1 -Uninstall` |

## Complete Everyday Pipeline Example

See [`examples/everyday_text_pipeline.iz`](../../examples/everyday_text_pipeline.iz) for a runnable end-to-end program combining `std/str`, `std/path`, `std/env`, and `std/collections`:

```izel
draw std/io
draw std/str
draw std/path
draw std/env
draw std/collections

forge main() -> int {
    let input = "  Hello, Izel Everyday World!  "
    let cleaned = trim(input)
    let lower = to_lower(cleaned)
    let replaced = replace(cleaned, "World", "CLI")

    let joined = path_join("/workspace/projects", "izel/main.iz")
    let base = path_basename(joined)
    let mode = env_get_or("APP_MODE", "production")

    println(replaced)
    println(base)
    println(mode)

    str_free(cleaned)
    str_free(lower)
    str_free(replaced)
    path_free_str(joined)
    path_free_str(base)
    env_free_str(mode)
    give 0
}
```

## Ownership Note for String-Returning Helpers

Runtime-backed string builders (`slice`, `concat`, `trim`, `replace`, `to_lower`, `to_upper`, `path_join`, `path_basename`, `path_dirname`, `path_ext`, `path_stem`, and `env_get_or`) return heap-allocated null-terminated strings. Release them with `str_free`, `path_free_str`, or `env_free_str` when finished, or allocate bulk temporary records inside a deterministic `zone` arena (`std/mem`).

## Everyday JSON & HTTP Workflows (`v1.0.0`)

`std/json` and `std/http` include ergonomic string-returning builders and extractors so building and inspecting JSON API responses reads just as cleanly as Python or Rust:

```izel
draw std/io
draw std/json
draw std/http

forge main() -> int {
    let f1 = json_kv_str("service", "izel-api")
    let f2 = json_kv_int("version", 100)
    let f3 = json_kv_bool("ready", true)
    let payload = json_obj_wrap(str_concat(f1, str_concat(",", str_concat(f2, str_concat(",", f3)))))

    let svc = json_get_str_or(payload, "service", "unknown")
    let raw_resp = str_concat("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n", payload)
    let body = http_body(raw_resp)
    // On an accepted TCP stream `peer` from `net_tcp_accept`, send directly with:
    // let _ = http_json_response(peer, 200, payload)

    println(svc)
    println(http_status_text(200))
    println(body)
    give 0
}
```

Run the full runnable demo via `izelc examples/everyday_json_http_workflow.iz --run`.

## Everyday CSV, CLI Flags, Typed Env & Time Workflows (`v1.0.0`)

`std/csv`, `std/args`, `std/env`, and `std/time` include everyday helpers for building data-processing CLIs with zero boilerplate:

```izel
draw std/io
draw std/csv
draw std/args
draw std/env
draw std/time

forge main() -> int {
    let csv_doc = "name,role,port\nAda,Systems,8080\n"
    let has_hdr = csv_has_header(csv_doc, "name")
    let name = csv_field_get_str_or(csv_doc, 1, 0, "unknown")
    let out_row = csv_join_row3(name, "Core, LLVM", "8080")

    let port = env_get_int_or("IZEL_PORT", 8080)
    let debug = env_get_bool_or("IZEL_DEBUG", false)
    let timeout_s = time_mins_to_secs(5)
    let start_ms = time_mono_ms()
    let expired = time_deadline_expired(start_ms, 1000)

    println(out_row)
    give 0
}
```

Run the full runnable demo via `izelc examples/everyday_data_cli_workflow.iz --run`.
