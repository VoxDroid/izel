# Izel Roadmap to `v0.52.0` & `v1.0.0`

**Current Milestone:** `v0.52.0` (Borrow Cycle/Soundness Fix, Nonblocking Poll Accept, Shared TokenKind Naming, HTTP/PM/Doc/CI Hardening)
**Last Updated:** 2026-12-22
**Repository:** [VoxDroid/izel](https://github.com/VoxDroid/izel)

This document monitors and tracks Izel's progression from the `v0.23.0` baseline through `v0.52.0` and into `v1.0.0-rc1`, recording live verification metrics, shipped capabilities, and remaining acceptance criteria for each milestone.

---

## Milestone Status Overview

| Milestone | Theme | Status | Key Metrics / Targets |
| :--- | :--- | :--- | :--- |
| **`v0.21.0`** | `std/toml`, `std/glob`, MIR DSE, Stage-3 45/45 | **Shipped** | 22 std modules · 45/45 Stage-3 · 17 WASM presets |
| **`v0.22.0`** | `std/datetime`, `std/ip`, MIR SCCP, Call Hierarchy, Stage-3 48/48 | **Shipped** | 24 std modules · 48/48 Stage-3 · 19 WASM presets |
| **`v0.23.0`** | `std/regex`, `std/crypto`, MIR Jump Threading, TypeDef/Impl LSP, Stage-3 52/52 | **Shipped** | 26 std modules · 52/52 Stage-3 · 21 WASM presets |
| **`v0.24.0`** | OS/Systems Stdlib (`std/args`, `std/process`), Native `@test` Runner, `-O0` vs `-O2` Differential Suite, LSP Auto-Import Quick Fixes, Stage-3 56/56 | **Shipped** | 28 std modules · 56/56 Stage-3 · 10/10 diff-opt · 23/23 WASM presets · PR #92 |
| **`v0.25.0`** | Systems & Networking Runtime (`std/fs` expansion, `std/net` TCP/UDP, `std/sync` Atomics/Mutex/Channels, `std/thread`), Stage-3 60/60, WASM 26/26 | **Shipped** | 31 std modules · 44 C-ABI intrinsics · 60/60 Stage-3 · 26/26 WASM presets · PR #94 |
| **`v0.26.0`** | Debugger & Diagnostics (`DWARF` debuginfo in LLVM IR, `izel fmt --check` / `izel lint` polish, structured `E0xxx`/`W0xxx` codes + multi-edit LSP fixits) | **Shipped** | DWARF v4 `-g` · 35-code catalog · W0001–W0011 lints · 27/27 WASM presets · PR #97 |
| **`v0.27.0`** | Package Registry, Lockfile Security & Incremental Compilation (`Izel.lock` SHA-256 verification, incremental MIR/object cache, `izel bench`) | **Shipped** | PR #99 (`main` @ `9e5c5e8`) · `gh-pages` PR #100 · SHA-256 `Izel.lock` v2 · `--incremental` cache · `@bench` · 28/28 WASM presets |
| **`v0.28.0`** | Language Freeze, Spec Conformance Suite & Pre-`1.0` Hardening (full normative spec matrix, fuzzing corpus, cross-platform CI x86_64/arm64, Stage-3 parity audit) | **Shipped** | 14/14 spec conformance · zero-panic fuzz gate · 14/14 3-way `-O0`/`-O2`/`-O3` · arm64 CI · C-ABI `1.0.0-rc1` · 29/29 WASM presets |
| **`v0.29.0`** | Ultra Polish, AVX-512/FMA SIMD, Coverage Expansion & 10-Agent Root-to-Leaf Adversarial Audit | **Shipped** | 12/14 #1 fastest overall · `conv1d_2m_simd` 7.56 ms · 93.87%–99.55% expanded crate line coverage · 30/30 WASM presets |
| **`v0.30.6`** | Literal 100.00% Nightly Coverage Closure (Functions, Branches, Lines, Regions) | **Shipped** | 100.00% F/B/L/R (0 missed workspace-wide) · PR #118 |
| **`v0.31.0`** | Phase 1 Audit Remediation: Installers, Security P0s, VS Code LSP & Docs Truth | **Shipped** | Fail-closed installers · `std/` release bundling · `proc_spawn` · git ref validation · scoped LSP rename |
| **`v0.32.0`** | Phase 2: Core Language Semantics & Type/Borrow Soundness | **Shipped** | Typed `scroll` payloads · one-way `?T`/`T!` soundness · `impl`/`weave` arity check · dual roundtrip elaboration · PR #120 |
| **`v0.33.0`** | Phase 3: Runtime, Stdlib & Package Manager Productionization | **Shipped** | Growable `Vec` & 64-bit `StrMap` · 4 MiB I/O cap · native `IZEL_DEP_PATHS`, `--frozen`, `izel tree` & `izel audit` · PR #121 |
| **`v0.34.0`** | Phase 4: Reference Apps, Incremental LSP & Ecosystem Maturity | **Shipped** | Cached LSP workspace analysis (`AnalysisCache`) · `cli_kv_processor` & `http_json_service` multi-file apps · 100.00% F/B/L/R · PR #122 |
| **`v0.35.0`** | Phase A: Distribution, Security, 100% CI Gate, Per-Doc LSP & Live Apps | **Shipped** | Hyphenated `install.sh` · `<exe_dir>/../std` discovery · 100% F/B/L/R CI gate · per-doc `CstCache` · loopback `http_json_service` · PR #123 |
| **`v0.36.0`** | Phase B: Runtime, Stdlib & Package Manager Productionization | **Shipped** | Byte-pooled growing `StrMap` · `vec_reserve`/`vec_push_grow` · `izel_net_tcp_read_hex` · `http_content_length` · recursive deps/tree & advisories · PR #124 |
| **`v0.37.0`** | Phase C: Compiler Soundness, Types/Borrow/HIR & Per-Instruction DWARF | **Shipped** | `dual` type propagation · shape invariant `bool` checks · `impl`/`weave` param+return checks · `HirShape::field_types`/`HirScroll::variants` · same-block NLL · PR #125 |
| **`v0.39.0`** | In-Repo Hardening: Soundness, Span-Mapped DWARF, Unified Git Cache & Packaging | **Shipped** | Fixed `dual` roundtrip & bidirectional symmetry · proof-gated witness downcast · exhaustive NLL `instruction_uses_any` · real span DWARF · unified git cache · TOML advisories · looped TCP read · Homebrew/Scoop/winget/Nix manifests · 100% CI gate |
| **`v0.39.1–v0.39.4`** | Windows MCJIT `LLVMCodeModelLarge` & 4-Platform Release Closure | **Shipped** | `WindowsJitEngine` with `LLVMCodeModelLarge`, POSIX/CRT mappings, `measure_fn!` address lookup · all 4 release targets (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `windows-x86_64` + Windows JIT smoke test) green · PRs #137–#140 |
| **`v0.40.0`** | Cross-Platform Runtime Parity, HTTP/PM Security & Installer Hardening | **Shipped** | Complete Windows `KNOWN_C_SYMBOLS` mappings · `EINTR`-safe TCP read & multi-addr connect · strict HTTP status/header/path guards · semver TOML advisory parser & finding deduplication · `install.ps1`/`install.sh`/Scoop/Winget fixes · PR #141 |
| **`v0.41.0`** | Runtime Deadlines, Prerelease SemVer & VS Code Hardening | **Shipped** | Shared TCP connect deadline & partial-read timeout status · Windows MSVC `i32::MAX` read/write clamp · HTTP version & header-terminator validation · TOML escape decoding & single advisory load · RAII `LoadingModuleGuard` · PowerShell VS Code quoting · PR #142 |
| **`v0.42.0`** | SemVer 2.0 Prerelease Ordering, Strict HTTP Host/Version Guards & VS Code Shell Parity | **Shipped** | `izel_net_tcp_accept` status reset, write timeout & strict host check · RFC 9112 `DIGIT.DIGIT` HTTP version, authority-safe `http_has_invalid_host` & `:port` Host header · SemVer 2.0 numeric prerelease ordering & compound declared constraints · poison-safe `LoadingModuleGuard` · Git Bash/WSL VS Code shell detection + automated Node tests · `install.sh` arg guard & portable CI coverage paths |
| **`v0.43.0`** | Phi-Alias Borrow Soundness, SemVer Interval Intersection & Dependency Upgrades | **Shipped** | Phi-node borrow-alias propagation · complete `izel_resolve`/`izel_typeck` poisoned-lock recovery · true SemVer interval intersection + lockfile-aware `izel audit` · IPv6 `Host` bracketing + TE/CL conflict rejection + status-line validation in `std/http.iz` · serialized VS Code LSP restart + WSL path translation + CI wiring · upgraded GitHub Actions & Cargo dependencies (Dependabot PRs) · LF Windows checksums & aligned `appendix-c-stdlib.md` |
| **`v0.44.0`** | Multi-Origin Phi Borrow Sets, Net/HTTP Hardening & SemVer/Audit Strictness | **Shipped** | Multi-origin `FxHashSet` `Phi` borrow tracking & per-point NLL clash checks · poisoned-lock recovery completion in `izel_typeck`/`izel_hir` · `is_invalid_net_target` across TCP/UDP listen/bind/send · strict HTTP host/status-line validation · duplicate/unwalked lockfile auditing & strict SemVer parsing · WSL executable translation, serialized LSP shutdown & deterministic installer/checksum scripts |
| **`v0.45.0`** | Per-Block Borrow Dataflow, Safe MIR Edge Rewiring, Strict Net/HTTP/SemVer & Tooling Hardening | **Shipped** | Per-block CFG borrow dataflow & all-incoming Phi init in `check_all` · swap-safe `petgraph` edge rewiring in `izel_mir` · safe effect-stack pops in `izel_typeck` · pre-ported host rejection in runtime net helpers · strict origin-form/hex/status-line HTTP validation · strict SemVer charsets & propagated lockfile audit errors · `disposed` LSP guard, `cmd.exe` escaping, `install.sh` & doc alignment |
| **`v0.46.0`** | Fixpoint Borrow Analysis, Struct Patterns, Synchronized Listener & SemVer 2.0 Hardening | **Shipped** | Fixpoint zone/ref-source propagation & deterministic predecessor merges in `izel_borrow` · struct pattern parsing & multi-segment path resolution · `Arc<Mutex<TcpListener>>` synchronization & strict HTTP IPv6 guards · overflow-free SemVer prerelease comparison & compound ranges · `cmd.exe` quoting, installer/CI hardening · PR #147 |
| **`v0.47.0`** | Net Deadlock Elimination, Borrow Call/Zone Tracking, Typeck/Resolve Hardening & Tooling Polish | **Shipped** | Fixed AB-BA listener/registry deadlock & `Ipv6Addr::parse` host check · `Call`/`StorageDead`/`ZoneExit` rposition tracking in `izel_borrow` · `Vec`/`HashMap`/`BTreeMap` ADTs & strict multi-segment path checking in `izel_typeck` · struct-pattern binding & qualified path fixes in `izel_resolve`/`izel_ast_lower` · strict IPv6 hextet/IPv4-tail validation in `std/http.iz` · `izel_pm` TOCTOU/empty-ident fixes · `cmd.exe` quoting, bounds-safe lint/fmt, full `@doc` coverage, CI/installer validation |
| **`v0.48.0`** | Shadowed Zone Borrow Alignment, Qualified Pattern Lowering, Symlink/Lock/LSP Hardening & IPv6 URL Validation | **Shipped** | Shadowed zone depth keying, non-LIFO `ZoneExit` & empty `Phi` alignment in `izel_borrow` · qualified tuple/unit variant patterns (`Mod::Some(x)`, `Mod::None`) · symlink-parent & cwd-ancestor `remove_dir_all` guard + lock-free `udp_local_port` · `cmd.exe` newline/backslash `shellQuote` · `Izel.lock` broken-symlink detection · UTF-8/bounds-safe `izel_lsp` slicing & poison-safe `izel_driver` reads · `Expr::Path`/`Expr::Cascade` diagnostics & `brace_depth` · strict IPv6 & port validation in `std/url.iz` · `install.ps1` tag normalization & `check_system_deps.sh` pipefail guard · PR #149 |
| **`v0.49.0`** | Bounded Borrow Fixpoint, Lock-Free Accept, TOCTOU Lockfile Audit & Installer Tag Validation | **Shipped** | `TokenKind::DoubleColon`/`Tilde` nested pattern resolution · `is_naming_ident` struct-pattern lowering · bounded `compute_zone_and_ref_flow` + unified `update_ref_sources` + empty-`Phi` borrow checks · mutex-free blocking `TcpListener::accept`, `EINTR` retry, OS prefix symlink allowlist · `--error-format json` ASCII control escaping · single-read `verify_project_lockfile_with_content`, `.` rejection, `symlink_metadata` cache checks · `std/url.iz` host control-byte rejection · `cmd.exe` backslash-doubling before `%`/`!`, LLVM 17 pin in `check_system_deps.sh`, installer tag normalization/validation · PR #150 |
| **`v0.50.0`** | Resolver Pin Reset, Borrow Reborrow/LICM Soundness, Runtime/URL/PM Hardening & JSON Borrow Diagnostics | **Shipped** | Non-sticky `local_saw_tilde` in `izel_resolve` · `is_naming_ident` simple patterns & guarded `~` lowering in `izel_ast_lower` · reborrow/`Unary`/`Binary` region tracking & non-convergence reporting in `izel_borrow` · loop-exit dominance, zone-boundary & `Neg`/`Shl`/`Shr` trap guards in `Licm` · mutex-free timed TCP accept + `EINTR` retry in UDP recv · backslash rejection & IPv4-mapped IPv6 in `std/url.iz` · unified `is_bad_pkg_segment` & symlink/traversal-safe `izel audit` · JSON borrow diagnostics + deduplicated `json_escape` · LLVM 17 pin in `with_llvm_env.sh` & `IZEL_REPO` validation in installers · PR #151 |
| **`v0.51.0`** | Pattern/Resolver Parity, Width-Aware LICM, Poll-Based Accept, Symlink-Safe PM & Supply-Chain Hardening | **Shipped** | Reject `|>` (`Pipe`) in Or-patterns & preserve shorthand `~x` struct bindings · `is_naming_ident` + colon `~` reset in `izel_resolve` · width-aware `rvalue_may_trap` in `Licm` & single-def `copy_edges` in `izel_borrow` · Unix `poll(2)` timed TCP accept, blocking accept `EINTR` retry & monotonic UDP `EINTR` deadline · strict RFC 3986 host char/percent validation in `std/url.iz` & HTTP/1.0-1.1 version check + `0.51.0` `User-Agent` in `std/http.iz` · shared `is_bad_pkg_segment` + `symlink_metadata` across `izel_pm` cache/audit · pure JSON stderr on borrow errors · pre-set `LLVM_SYS_170_PREFIX` version pin + Windows LLVM 17.0.6 SHA-256 verification · `.`/`..` `IZEL_REPO` guard in installers · PR #152 |
| **`v0.52.0`** | Borrow Cycle/Soundness Fix, Nonblocking Poll Accept, Shared TokenKind Naming & HTTP/PM/Doc/CI Hardening | **Shipped** | Shared `TokenKind::is_naming_ident` + comma flush/reset in `izel_ast_lower` & `izel_resolve` · flow-sensitive origin-block must-kill & cycle-safe `aliases.insert` in `izel_borrow` · operand-type & unsigned `-1` fix in `rvalue_may_trap` · nonblocking Unix timed `accept()`, `POLLERR`/`POLLHUP`/`POLLNVAL` check & 1 ms floor in `sys_runtime` · RFC 3986 host/% validation & strict status terminator in `std/http.iz` · symlinked `<cache_dir>/git` guard & symlink path-dep audit findings in `izel_pm` · `--emit lint --error-format json` & generic/`Witness` type rendering in `izel_doc` · Windows release smoke exit check & LLVM 17 `lld`/`clang` pin |

---

## Detailed Milestone Tracking

### `v0.24.0` — Developer Ergonomics, Systems Stdlib & Differential Verification (`Shipped`)
- [x] **Systems & OS Standard Library (`26 → 28` live modules)**:
  - `std/args.iz` (8 public functions: `args_count`, `args_get`, `args_free_str`, `args_program`, `args_is_flag`, `args_find_flag`, `args_has_flag`, `args_positional_count`) backed by C-ABI runtime intrinsics `izel_args_count` and `izel_args_get`.
  - `std/process.iz` (8 public functions: `proc_pid`, `proc_run`, `proc_is_ok`, `proc_is_error`, `proc_is_signaled`, `proc_signal_num`, `proc_exit_code`, `proc_run_ok`) backed by `izel_proc_pid` and `izel_proc_run` (with safe empty/NUL-byte validation and JIT allowlist registration).
- [x] **Native `@test` Runner (`izelc --test`, `--test-filter`, `izel test`)**:
  - `@test` attribute discovery across `HirItem::Forge` items in `izel_driver`.
  - Extracted reusable `prepare_jit_engine` and added `JitTestOutcome` + `run_jit_test_suite` in `izel_codegen` with Rust-style `running N tests` / `test ... ok|FAILED` reporting and non-zero exit code on failures.
  - Upgraded `izel test` in `izel_pm` to execute `izelc <file> --test` with optional `--test-filter` forwarding.
- [x] **Differential `-O0` vs `-O2` Optimizer Verification (`10/10 PASS`)**:
  - Added `crates/izel_driver/tests/test_differential_opt.rs` verifying bit-for-bit identical JIT stdout and exit codes across `-O0` and `-O2` for arithmetic/GVN, nested loops/LICM, jump threading, recursion/TCO, dead-store elimination, inlining/SCCP, `std/crypto`, `std/regex` + `std/semver`, `std/json` + `std/csv`, and `std/args` + `std/process`.
- [x] **Stage-3 Self-Hosted Compiler (`52/52 → 56/56 PASS`)**:
  - Added LLVM 17 IR builtins `adler32_str`, `fnv1a_64_str`, `proc_pid`, and `proc_is_ok` to `compiler/izelc.iz`.
  - Verified bit-for-bit fixed-point convergence (`Stage-3 == Stage-4 == Stage-5`, SHA-256 `28b1deeb871b41fc2313681da822929d99b0e00ae09e5f9a5e80b07bafe28673`).
- [x] **LSP Quick-Fix Code Actions & Signatures (`izel_lsp`)**:
  - Upgraded `textDocument/codeAction` with preferred `QuickFix` actions to auto-insert `draw std/<mod>;` for unresolved stdlib symbols (with deduplication and placement after existing `draw` imports).
  - Registered all 16 `std/args` and `std/process` signatures in `BUILTIN_STD_SIGNATURES`.
- [x] **WASM Playground (`21 → 23 presets`)**:
  - Embedded `std/args` and `std/process` with deterministic, browser-sandboxed WASM shims (never executing host shell commands in the browser) and added `std_args` and `std_process` presets (20/20 Rust unit tests + 23/23 Node.js ESM presets PASS).
- [x] **10-Agent Deep Adversarial Audit + 10×10 Unanimous Peer-Review Matrix (`100/100 APPROVE`)** — merged in PR #92, GPG-tagged `v0.24.0`, synced to `gh-pages` (PR #93), and backed up to Google Drive.

---

### `v0.25.0` — Systems, Filesystem, Networking & Concurrency Runtime (`Shipped`)
- [x] **`std/fs` Expansion (`+11` helpers)**: `fs_mkdir_all`, `fs_remove_dir_all` (with empty/root/`.`/`..` guards), `fs_rename`, `fs_copy`, `fs_file_size`, `fs_is_dir`, `fs_is_file`, `fs_mtime_secs`, `fs_temp_dir`, `fs_free_str`, and `fs_is_ok` backed by safe C-ABI intrinsics.
- [x] **`std/net` TCP & UDP Networking (`17` public functions)**: Loopback-tested TCP listener/accept/connect/connect_port/read/write/close and UDP bind/send_to/send_to_port/recv/close with bounded timeouts and lock-drop-before-I/O handle registries.
- [x] **`std/sync` & `std/thread` (`15` + `6` public functions)**: SeqCst atomic `i64` (`new`/`load`/`store`/`fetch_add`/`cas`/`free`), deadlock-free mutex cells, MPSC channels with timeout, and OS thread inspection/yield/sleep/worker `thread_spawn_add` + `thread_join` (`28 → 31` live `std/` modules).
- [x] **Stage-3 60/60, LSP 49 Signatures & WASM 26/26 Parity**: Stage-3 fixed-point bootstrap (`stage3.ll == stage4.ll == stage5.ll`, SHA-256 `dfac586d190e5c69dca778c0fe851230bb0876c9952643e5829c7807cb781372`) + `60/60 PASS`; 49 new LSP signatures + auto-import quick-fixes; deterministic browser-sandboxed WASM shims (**23/23** Rust unit tests + **26/26** Node.js ESM presets PASS).
- [x] **10-Agent Deep Adversarial Audit + 10×10 Unanimous Peer-Review Matrix (`100/100 APPROVE`)** — merged in PR #94, GPG-tagged `v0.25.0`, synced to `gh-pages` (PR #96), and backed up to Google Drive.

---

### `v0.26.0` — Debugger Integration, Diagnostics & Formatter Polish (`Shipped`)
- [x] **DWARF Debug Information (`izelc -g`)**: Implemented LLVM 17 `DIBuilder` `DebugEmitter` (`DICompileUnit`, `DISubprogram`, `DILocation`, `DILocalVariable` via `llvm.dbg.declare`, DWARF v4 / Debug Info v3 flags) verified via LLVM IR and ELF `.debug_info`/`.debug_line` object emission tests.
- [x] **Structured Diagnostic Catalog & Machine-Applicable Fixits**: Implemented 35-code `DIAGNOSTIC_CATALOG` (`E0001`–`E0404`, `W0001`–`W0011`), `izelc --explain <CODE>`, JSON error code output, and token-accurate multi-edit `Fixit`s exposed in `izel_lsp` `textDocument/codeAction`.
- [x] **Formatter & Linter (`izel fmt --check`, `izelc fmt --check`, `izel lint`)**: Fixed `!effect` clause spacing for strict formatter idempotency; added `UnusedVariableLint` (`W0009`), `DeadImportLint` (`W0010`), and `OverSpecifiedEffectLint` (`W0011`); exported `format_izel`/`lint_izel`/`explain_code` in WASM playground (`27/27` presets PASS).
- [x] **10-Agent Deep Adversarial Audit + 10×10 Unanimous Peer-Review Matrix (`100/100 APPROVE`)** — merged in PR #97, GPG-tagged `v0.26.0`, synced to `gh-pages` (PR #98), and backed up to Google Drive.

---

### `v0.27.0` — Package Manager Security, Incremental Builds & Benchmarking (`Shipped` — PR #99, `gh-pages` PR #100)
- [x] **Deterministic `Izel.lock` Verification**: Pure-Rust FIPS 180-4 SHA-256 lockfile v2 (`izel lock [--check]`, `izel verify`, `--locked`/`--frozen`) for root, local path, and registry dependencies in `izel_pm`.
- [x] **Incremental Compilation Cache**: Content-addressed SHA-256 artifact cache (`izel_query::cache`, `izelc --incremental`, `izel build --incremental`) hashing compiler version, flags, and transitive loaded module sources with atomic writes and instant cache hits.
- [x] **Native `izel bench` Harness**: `@bench` JIT discovery (`izelc --bench`, `--bench-filter`, `--bench-iters`, `--bench-warmup`, `--bench-json`, `izel bench`) with warmup loops, `black_box`, min/median/mean/p95/max ns, `ops/sec`, and JSON export.
- [x] **10-Agent Deep Adversarial Audit + 10×10 Unanimous Peer-Review Matrix (`100/100 APPROVE`)** — merged in PR #99, GPG-tagged `v0.27.0`, synced to `gh-pages` (PR #100), and backed up to Google Drive.

---

### `v0.28.0` — Language Freeze & `v1.0.0-rc1` Readiness Gate (`Shipped` — PR #101, `gh-pages` PR #103)
- [x] **Normative Specification Conformance Suite**: 1:1 executable test mapping (`crates/izel_driver/tests/test_spec_conformance.rs`, `14` tests covering Chapters 01–09 and Appendices A–C, including negative diagnostic tests) tracked in `docs/SPEC_CONFORMANCE_MATRIX.md`.
- [x] **Continuous Fuzzing & Differential Stress Gate**: Deterministic zero-panic seeded fuzz/mutation harness (`tests/tests/fuzz_stress_gate.rs`, `4` suites) and 3-way `-O0` vs `-O2` vs `-O3` exact-output differential suite (`crates/izel_driver/tests/test_differential_opt.rs`, `14/14` tests).
- [x] **Cross-Platform Release Matrix**: Added `linux-aarch64` (`ubuntu-24.04-arm`) alongside `linux-x86_64`, `macos-aarch64`, and `windows-x86_64` in `.github/workflows/release.yml` with `--version` / `--abi-version` smoke tests and `29`-preset WASM playground parity.
- [x] **Stability Guarantee & `v1.0.0-rc1` Cut**: Frozen language spec (`izel-2026-v1.0-freeze`), C-ABI runtime version (`1.0.0-rc1`), `izelc --abi-version` CLI contract (`test_abi_version.rs`), and `docs/STABILITY_AND_FREEZE.md`.
- [x] **10-Agent Deep Adversarial Audit (`10/10 PASS`)** — merged in PR #101, GPG-tagged `v0.28.0`, synced to `gh-pages` (PR #103), and backed up to Google Drive.

---

### `v0.29.0` — Ultra Polish, AVX-512/FMA SIMD, Coverage & Root-to-Leaf Audit (`Shipped`)
- [x] **AVX-512 / Hardware FMA SIMD & Host Target-CPU Propagation (`izel_codegen`)**: Upgraded `simd_f64_dot` and `simd_f64_conv1d4` to `llvm.fmuladd.v8f64` with `noalias`/`readonly`/`nocapture` attributes and host `target-cpu`/`tune-cpu`/`target-features` propagation; live 14-domain benchmark rerun achieved **12/14 #1 Fastest Overall** (`conv1d_2m_simd` `9.99 ms` → `7.56 ms`).
- [x] **Workspace Line Coverage Expansion**: Expanded verified `cargo-llvm-cov` line coverage across `izel_diagnostics` (`99.55%`), `izel_lexer` (`96.87%`), `izel_doc` (`96.64%`), and `izel_opt` (`93.87%`), alongside `100.00%` crates (`izel_span`, `izel_session`, `izel_std`, `izel_proc_macro`).
- [x] **Root-to-Leaf Soundness, Runtime & Lockfile Hardening**: Remediated all Phase A 10-subagent findings across `izel_typeck`, `izel_borrow`, `izel_mir`, `izel_opt`, `izel_codegen`, `izel_pm`, `izel_lsp`, and `tests/fuzz_stress_gate.rs`.
- [x] **WASM Playground (`29 → 30 presets`)**: Added verified `v029_ultra_polish` preset (contracts, scoped zones, deterministic loops) and rebuilt `tools/playground/pkg/` on `v0.29.0`.
- [x] **10-Agent Root-to-Leaf Adversarial Audit (`10/10 PASS` Phase B Re-Audit)** — all findings remediated, GPG-signed `v0.29.0`, synced to `gh-pages`, and backed up to Google Drive.
