# Izel Stability Guarantees, C-ABI Versioning & Language Freeze (`izel-2026-v1.0-freeze`)

**Status:** Active starting `v0.28.0` (Pre-1.0 Language Freeze & Hardening)
**Runtime C-ABI Version:** `1.0.0-rc1` (`izel_session::IZEL_RUNTIME_ABI_VERSION`)
**Language Freeze Spec ID:** `izel-2026-v1.0-freeze` (`izel_session::IZEL_LANGUAGE_FREEZE_SPEC`)

---

## 1. Language Freeze Scope

Starting with **`v0.28.0`**, the core Izel language grammar, type system, effect annotations, memory/zone model, witness erasure rules, and contract attributes are **frozen** ahead of `v1.0.0`:

- **Frozen Surface Syntax**: `forge`, `let`, `let ~`, `give`, `given`, `else`, `while`, `zone`, `ward`, `draw`, `@requires`, `@ensures`, `@test`, `@bench`, and effect markers (`!io`, `!alloc`, `!net`, `!unsafe`).
- **Normative Specification Binding**: Every chapter in `docs/spec/01-lexical.md` through `docs/spec/09-duality.md` and Appendices A–C is mapped 1:1 to executable compiler tests in `crates/izel_driver/tests/test_spec_conformance.rs` (tracked in `docs/SPEC_CONFORMANCE_MATRIX.md`).
- **Breaking Change Policy**: No breaking syntax or semantic changes are permitted on the `v0.28.x`–`v1.0.0` stabilization track unless required to close a soundness hole or memory-safety defect.

---

## 2. C-ABI Runtime Versioning (`1.0.0-rc1`)

Compiled Izel binaries and JIT modules interact with the Izel C-ABI runtime (`izel_io_*`, `izel_fs_*`, `izel_net_*`, `izel_sync_*`, `izel_thread_*`, `izel_proc_*`, `izel_rt_*`, `izel_args_*`, `izel_env_*`, `izel_time_*`, `izel_rand_*`, and standard LLVM/C symbols).

- Query the compiler's runtime ABI and freeze metadata at any time:
  ```bash
  izelc --abi-version
  ```
- Output fields:
  - `izelc <version>` — Compiler release version
  - `runtime_abi: 1.0.0-rc1` — Runtime C-ABI contract version
  - `language_freeze: izel-2026-v1.0-freeze` — Frozen language specification identifier
  - `target_arch` / `target_os` — Host target platform
- **Compatibility Guarantee**: Minor releases within a major C-ABI version (`1.x`) are strictly additive; existing exported runtime symbol signatures, calling conventions, and error status codes remain backward-compatible.

---

## 3. Cross-Platform Support Matrix

| Tier | Target | CI Runner / Build Surface | Verification |
| :--- | :--- | :--- | :--- |
| **Tier 1** | `linux-x86_64` | `ubuntu-latest` (LLVM 17) | Full workspace tests, 3-way `-O0`/`-O2`/`-O3` differential gate, fuzz stress gate, release binary smoke test |
| **Tier 1** | `linux-aarch64` | `ubuntu-24.04-arm` (LLVM 17) | Release binary build + `--version` / `--abi-version` smoke test |
| **Tier 1** | `macos-aarch64` | `macos-latest` (Homebrew `llvm@17`) | Release binary build + `--version` / `--abi-version` smoke test |
| **Tier 1** | `windows-x86_64` | `windows-latest` (LLVM 17 MSVC) | Release binary build + `--version` / `--abi-version` smoke test |
| **Tier 1 (Web)** | `wasm32-unknown-unknown` | `izel_playground` (`tools/playground/wasm`) + `wasm-bindgen` | Browser/Node WASM playground verification across all 29 presets |

---

## 4. Verification Gates for Pre-1.0 Releases

Every release from `v0.28.0` onward must pass:
1. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
2. `cargo test --workspace` including:
   - Normative spec conformance suite (`test_spec_conformance`)
   - Deterministic zero-panic fuzz stress gate (`fuzz_stress_gate`)
   - 3-way `-O0` vs `-O2` vs `-O3` differential optimization suite (`test_differential_opt`)
   - C-ABI version contract test (`test_abi_version`)
3. Full WASM playground build and preset execution gate.
