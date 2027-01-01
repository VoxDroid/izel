const PRESETS = {
  hello: `draw std/io

forge main() -> int {
    println("Hello from Izel playground")
    give 0
}`,
  collections: `draw std/io
draw std::collections::*

forge main() -> int {
    let ~v = Vec::new()
    v.push(17)
    v.push(25)
    println_int(v.len())
    give 0
}`,
  witness: `draw std/io

shape DemoWitness {}

@proof forge prove_shape() -> Witness<DemoWitness> {
    Witness::<DemoWitness>::new()
}

forge verified_metric(n: i32, _w: Witness<DemoWitness>) -> i32 {
    give n - 3
}

forge main() -> int {
    let w = prove_shape()
    println_int(verified_metric(103, w))
    give 0
}`,
  fibonacci: `draw std/io

forge fib(n: i32) -> i32 {
    given n <= 1 {
        give n
    }
    give fib(n - 1) + fib(n - 2)
}

forge main() -> int {
    println_int(fib(10))
    give 0
}`,
  zone_arena: `draw std/io

shape FrameMetric {
    samples: i32,
    total_ms: i32,
}

forge average_ms(m: FrameMetric) -> i32 {
    given m.samples <= 0 {
        give 0
    }
    give m.total_ms / m.samples
}

forge main() -> int {
    let ~summary = 0
    zone telemetry_arena {
        let m1 = FrameMetric { samples: 4, total_ms: 64 }
        let m2 = FrameMetric { samples: 5, total_ms: 125 }
        summary = average_ms(m1) + average_ms(m2)
    }
    println_int(summary)
    give 0
}`,
  shapes_ward: `draw std/io

ward geometry {
    shape Rect {
        width: i32,
        height: i32,
    }

    forge area(r: Rect) -> i32 {
        give r.width * r.height
    }

    forge perimeter(r: Rect) -> i32 {
        give 2 * (r.width + r.height)
    }
}

forge main() -> int {
    let box_a = geometry::Rect { width: 12, height: 8 }
    println_int(geometry::area(box_a))
    let box_b = geometry::Rect { width: 12, height: 8 }
    println_int(geometry::perimeter(box_b))
    give 0
}`,
  std_path: `draw std/io
draw std/path

forge main() -> int {
    let p = "/workspace/src/main.iz"
    println_int(path_depth(p))
    println_int(path_basename_offset(p))
    println_int(path_ext_offset(p))
    println(path_has_ext(p))
    give 0
}`,
  std_hash: `draw std/io
draw std/hash

forge main() -> int {
    let h1 = fnv1a_32_str("izel")
    let h2 = djb2_str("izel")
    println_int(hash_combine(h1, h2))
    println_int(hash_str_nonneg("izel"))
    give 0
}`,
  std_json: `draw std/io
draw std/json

forge main() -> int {
    let doc = "{\\"name\\":\\"izel\\",\\"version\\":17,\\"active\\":true}"
    println(json_is_valid(doc))
    println_int(json_object_len(doc))
    println_int(json_get_int_or(doc, "version", 0))
    println(json_get_bool_or(doc, "active", false))
    give 0
}`,
  std_bytes: `draw std/io
draw std/bytes

forge main() -> int {
    println(bytes_hex_is_valid("deadBEEF"))
    println_int(bytes_hex_decode_byte("deadBEEF", 0))
    println(bytes_eq_const_time("izel-v0.18", "izel-v0.18"))
    println_int(bytes_pack_u16_be(18, 52))
    give 0
}`,
  std_csv: `draw std/io
draw std/csv

forge main() -> int {
    let table = "id,name,score\\n1,\\"Ada, \\"\\"Lovelace\\"\\"\\",98\\n2,Grace,95\\n"
    println(csv_is_valid(table))
    println_int(csv_row_count(table))
    println_int(csv_field_count(table, 1))
    println_int(csv_field_get_int_or(table, 1, 2, 0))
    give 0
}`,
  std_base64: `draw std/io
draw std/base64

forge main() -> int {
    println(b64_is_valid("SXplbA=="))
    println_int(b64_decoded_len("SXplbA=="))
    println_int(b64_decode_byte_at("SXplbA==", 0))
    println_int(b64_encoded_len(4))
    give 0
}`,
  std_url: `draw std/io
draw std/url

forge main() -> int {
    let u = "https://user:pw@example.com:8443/v1/items?q=1#top"
    println(url_pct_is_valid("hello%20world%21"))
    println_int(url_scheme_len(u))
    println_int(url_host_len(u))
    println_int(url_port(u))
    give 0
}`,
  std_semver: `draw std/io
draw std/semver

forge main() -> int {
    let v = "1.2.3-rc.1+build.42"
    println(semver_is_valid(v))
    println_int(semver_major(v))
    println_int(semver_compare("1.2.3-rc.1", "1.2.3"))
    println(semver_is_compatible("1.2.0", "1.9.4"))
    give 0
}`,
  std_uuid: `draw std/io
draw std/uuid

forge main() -> int {
    let u = "550e8400-e29b-41d4-a716-446655440000"
    println(uuid_is_valid(u))
    println_int(uuid_version(u))
    println_int(uuid_variant(u))
    println_int(uuid_byte_at(u, 0))
    give 0
}`,
  std_toml: `draw std/io
draw std/toml

forge main() -> int {
    let doc = "[package]\\nname = \\"izel\\"\\nver = 21\\nactive = true\\n"
    println(toml_is_valid(doc))
    println_int(toml_section_count(doc))
    println_int(toml_get_int_or(doc, "ver", -1))
    println(toml_get_bool_or(doc, "active", false))
    give 0
}`,
  std_glob: `draw std/io
draw std/glob

forge main() -> int {
    println(glob_match("src/*.iz", "src/main.iz"))
    println(glob_match_path("src/**/*.iz", "src/a/b/main.iz"))
    println(glob_has_meta("*.iz"))
    println_int(glob_literal_prefix_len("src/app/*.iz"))
    give 0
}`,
  std_datetime: `draw std/io
draw std/datetime

forge main() -> int {
    let ts = "2024-02-29T12:30:45Z"
    println(datetime_is_valid(ts))
    println_int(datetime_year(ts))
    println_int(datetime_day_of_year(2024, 2, 29))
    println_int(datetime_weekday(2024, 2, 29))
    give 0
}`,
  std_ip: `draw std/io
draw std/ip

forge main() -> int {
    println(ip_is_valid_v4("10.0.0.42"))
    println(ip_v4_is_private("10.0.0.42"))
    println(ip_v4_in_cidr("10.0.0.42", "10.0.0.0/8"))
    println(ip_is_valid_v6("2001:db8::1"))
    give 0
}`,
  std_regex: `draw std/io
draw std/regex

forge main() -> int {
    println(regex_is_valid("^[a-z]+-[0-9]+$"))
    println(regex_is_match("^[a-z]+-[0-9]+$", "izel-230"))
    println_int(regex_find_start("\\d+", "release 230 ready"))
    println_int(regex_count("[a-z]+", "one 2 two 3 three"))
    give 0
}`,
  std_crypto: `draw std/io
draw std/crypto

forge main() -> int {
    println_int(crc32_str("123456789"))
    println(crypto_ct_eq("izel", "izel"))
    println(crypto_luhn_is_valid("79927398713"))
    println(sha256_matches_hex("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"))
    give 0
}`,
  std_args: `draw std/io
draw std/args

forge main() -> int {
    println_int(args_count())
    println(args_program())
    println(args_has_flag("--mode"))
    println_int(args_find_flag("--mode"))
    println_int(args_positional_count())
    give 0
}
`,
  std_process: `draw std/io
draw std/process

forge main() -> int {
    println_int(proc_pid())
    println(proc_is_ok(0))
    println(proc_is_error(1))
    println(proc_is_signaled(137))
    println_int(proc_signal_num(137))
    println(proc_run_ok("true"))
    println_int(proc_run("false"))
    give 0
}
`,
  std_net: `draw std/io
draw std/net

forge main() -> int {
    let u1 = net_udp_bind("127.0.0.1:0");
    let u2 = net_udp_bind("127.0.0.1:0");
    let p2 = net_udp_local_port(u2);
    let sent = net_udp_send_to_port(u1, "127.0.0.1", p2, "hello-izel-net");
    let msg = net_udp_recv(u2, 64, 100);
    println(msg);
    println_int(sent);
    net_free_str(msg);
    let _c1 = net_udp_close(u1);
    let _c2 = net_udp_close(u2);
    give 0;
}`,
  std_sync: `draw std/io
draw std/sync

forge main() -> int {
    let a = sync_atomic_new(10);
    let swapped = sync_atomic_cas(a, 10, 25);
    let prev = sync_atomic_fetch_add(a, 17);
    let cur = sync_atomic_load(a);
    let _fa = sync_atomic_free(a);
    let ch = sync_chan_new();
    let _s = sync_chan_send(ch, cur);
    let got = sync_chan_recv(ch, 50);
    let _fc = sync_chan_free(ch);
    given swapped && prev == 25 {
        println_int(got);
    }
    give 0;
}`,
  std_thread: `draw std/io
draw std/sync
draw std/thread

forge main() -> int {
    let a = sync_atomic_new(0);
    let w1 = thread_spawn_add(a, 3, 25);
    let w2 = thread_spawn_add(a, 5, 25);
    let _r1 = thread_join(w1);
    let _r2 = thread_join(w2);
    println_int(sync_atomic_load(a));
    println_int(thread_available_parallelism());
    let _fa = sync_atomic_free(a);
    give 0;
}`,
  v027_bench_lock: `draw std/io
draw std/crypto

@bench
forge bench_checksum_loop() -> i32 {
    let ~acc = 0;
    let ~i = 0;
    while i < 50 {
        acc = acc + i * 3;
        i = i + 1;
    }
    give acc;
}

forge main() -> i32 !io {
    let ok = sha256_matches_hex("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let score = bench_checksum_loop();
    given ok {
        println("v0.27.0 SHA-256 lockfile verified");
    }
    println_int(score);
    give 0;
}
`,
  v028_spec_freeze: `draw std/io
draw std/semver

@requires(n >= 0)
@ensures(result >= 0)
forge tri_sum(n: i32) -> i32 {
    let ~acc = 0;
    let ~i = 1;
    while i <= n {
        acc = acc + i;
        i = i + 1;
    }
    give acc;
}

forge main() -> i32 !io {
    let ~total = 0;
    zone freeze_arena {
        total = tri_sum(10);
    }
    given semver_is_valid("1.0.0-rc1") {
        println("v0.28.0 izel-2026-v1.0-freeze verified");
    }
    println_int(total);
    give 0;
}
`,
  v026_debug_lint: `draw std/io

forge compute_sum(a: i32, b: i32) -> i32 {
    let total: i32 = a + b
    give total
}

forge main() -> i32 !io {
    let ans: i32 = compute_sum(20, 22)
    println("v0.26.0 debug & diagnostics ready")
    println(ans)
    give 0
}
`,
  v029_ultra_polish: `draw std/io

// Izel v0.29.0: Scoped Zones + Contracts + Deterministic Loops
@requires(limit > 0)
@ensures(result >= 0)
forge fib_iter(limit: i32) -> i32 {
    let ~a = 0;
    let ~b = 1;
    let ~i = 0;
    while i < limit {
        let nxt = a + b;
        a = b;
        b = nxt;
        i = i + 1;
    }
    give a;
}

forge main() -> i32 !io {
    let ~f10 = 0;
    zone scratch {
        f10 = fib_iter(10);
    }
    println("v0.29.0 ultra polish verified");
    println_int(f10);
    give 0;
}
`
};

function formatResult(res) {
  const lines = [
    "Frontend (WASM):",
    `  Tokens: ${res.tokens}`,
    `  Status: ${res.frontend_status}`,
  ];

  if (Array.isArray(res.diagnostics) && res.diagnostics.length > 0) {
    lines.push("  Diagnostics:");
    res.diagnostics.forEach((diag, idx) => {
      lines.push(`    ${idx + 1}. ${diag}`);
    });
    return lines.join("\n");
  }

  lines.push("");
  lines.push("Runtime (In-Browser WASM):");
  lines.push(`  Status: ${res.runtime_ok ? "passed" : "runtime error"}`);
  lines.push(`  Exit: ${res.exit_code}`);

  if (res.stdout) {
    lines.push("");
    lines.push("--- stdout ---");
    lines.push(res.stdout.replace(/\n$/, ""));
  }

  if (res.stderr) {
    lines.push("");
    lines.push("--- stderr ---");
    lines.push(res.stderr.replace(/\n$/, ""));
  }

  return lines.join("\n");
}

async function loadPlayground() {
  const output = document.getElementById("output");
  const preset = document.getElementById("preset");
  const resetButton = document.getElementById("reset");
  const copyButton = document.getElementById("copySrc");
  const source = document.getElementById("source");
  const runButton = document.getElementById("run");
  const formatButton = document.getElementById("format");
  const lintButton = document.getElementById("lint");
  const inspectButton = document.getElementById("inspect");

  const params = new URLSearchParams(window.location.search);
  const initialPreset = params.get("preset");
  if (initialPreset && Object.prototype.hasOwnProperty.call(PRESETS, initialPreset)) {
    preset.value = initialPreset;
    source.value = PRESETS[initialPreset];
  }

  if (copyButton) {
    let copyResetTimer = null;
    const setCopyStatus = (label) => {
      copyButton.textContent = label;
      if (copyResetTimer !== null) {
        clearTimeout(copyResetTimer);
      }
      copyResetTimer = setTimeout(() => {
        copyResetTimer = null;
        copyButton.textContent = "Copy Code";
      }, 1400);
    };
    const copyWithExecCommand = () => {
      try {
        const tmp = document.createElement("textarea");
        tmp.value = source.value;
        tmp.setAttribute("readonly", "");
        tmp.style.position = "fixed";
        tmp.style.opacity = "0";
        document.body.appendChild(tmp);
        tmp.select();
        const ok = typeof document.execCommand === "function" && document.execCommand("copy");
        document.body.removeChild(tmp);
        setCopyStatus(ok ? "Copied!" : "Copy failed");
      } catch {
        setCopyStatus("Copy failed");
      }
    };
    copyButton.addEventListener("click", () => {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        navigator.clipboard
          .writeText(source.value)
          .then(() => setCopyStatus("Copied!"))
          .catch(() => copyWithExecCommand());
        return;
      }
      copyWithExecCommand();
    });
  }

  try {
    const wasm = await import("./pkg/izel_playground.js");
    await wasm.default();

    const run = () => {
      try {
        if (typeof wasm.run_playground === "function") {
          const raw = wasm.run_playground(source.value);
          const parsed = JSON.parse(raw);
          output.textContent = formatResult(parsed);
        } else {
          output.textContent = `Frontend:\n${wasm.repl_eval(source.value)}`;
        }
      } catch (error) {
        output.textContent = `Execution failed:\n${String(error)}`;
      }
    };

    preset.addEventListener("change", () => {
      const template = PRESETS[preset.value];
      if (template) {
        source.value = template;
        try {
          const url = new URL(window.location.href);
          url.searchParams.set("preset", preset.value);
          window.history.replaceState(null, "", url.toString());
        } catch {}
        run();
      }
    });

    resetButton.addEventListener("click", () => {
      const template = PRESETS[preset.value] || PRESETS.hello;
      source.value = template;
      run();
    });

    runButton.addEventListener("click", run);
    if (formatButton) {
      formatButton.addEventListener("click", () => {
        try {
          if (typeof wasm.format_izel === "function") {
            const formatted = wasm.format_izel(source.value);
            if (formatted && !formatted.startsWith("Format error:")) {
              source.value = formatted;
              output.textContent = "Formatted source.";
            } else {
              output.textContent = formatted || "Format produced no output.";
            }
          }
        } catch (error) {
          output.textContent = `Format failed:\n${String(error)}`;
        }
      });
    }
    if (lintButton) {
      lintButton.addEventListener("click", () => {
        try {
          if (typeof wasm.lint_izel === "function") {
            output.textContent = wasm.lint_izel(source.value);
          }
        } catch (error) {
          output.textContent = `Lint failed:\n${String(error)}`;
        }
      });
    }
    if (inspectButton) {
      inspectButton.addEventListener("click", () => {
        try {
          if (typeof wasm.inspect_ast === "function") {
            output.textContent = wasm.inspect_ast(source.value);
          } else {
            output.textContent = wasm.repl_eval(source.value);
          }
        } catch (error) {
          output.textContent = `AST inspection failed:\n${String(error)}`;
        }
      });
    }
    source.addEventListener("keydown", (event) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
        event.preventDefault();
        run();
      }
    });

    output.textContent = "WASM playground loaded.";
    run();
  } catch (err) {
    output.textContent =
      "Failed to load WebAssembly module.\n\n" + String(err);
  }
}

loadPlayground();
