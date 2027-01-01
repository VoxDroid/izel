# 12. Everyday Izel Cookbook (Rust & Python Rosetta Stone)

Izel combines systems-level native performance (LLVM 17 AOT & JIT) with ergonomics designed for everyday scripting, CLI tools, data pipelines, and services. This chapter maps common Rust and Python idioms directly to idiomatic Izel `v0.114.0`.

## Quick Rosetta Stone

| Everyday Task | Python | Rust | Izel (`v0.114.0`) |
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
