# CI & Release Workflow Notes (`v0.63.0`)

All GitHub Actions workflows under `.github/workflows/` are live on `main` and use Node 24 (`FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true`).

## Continuous Integration (`.github/workflows/ci.yml`)

- **`quality-gates`**: Runs `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test --manifest-path tools/playground/wasm/Cargo.toml`, and `node tools/grammar/vscode-izel/test/extension.test.js`.
- **`coverage`**: Runs `cargo llvm-cov` on stable Rust with `IZEL_MIN_COVERAGE: 99.9` (stable `rustc` ignores `#[cfg_attr(coverage_nightly, coverage(off))]`, leaving gated lines at ~99.91% LCOV) and publishes the coverage badge.
- **`branch-coverage`**: Runs `cargo +nightly llvm-cov --workspace --all-features --branch` and enforces literal **100.00%** function, branch, line, and region coverage (`0` missed).
- **`self-host-bootstrap`**: Verifies `tools/bootstrap/bootstrap_sources.sha256` and runs `tools/bootstrap/self_host_bootstrap.sh --execute` through Stage-5 fixed-point verification (`stage3.ll == stage4.ll == stage5.ll`).

## Release Automation (`.github/workflows/release.yml`)

Triggered on GPG-signed `v*` tags:
- Builds release binaries (`izelc`, `izel`) across `linux-x86_64`, `linux-aarch64`, `macos-aarch64`, and `windows-x86_64`.
- Runs post-build smoke tests on each target, packages `.tar.gz` / `.zip` archives with per-artifact `.sha256` files, generates a combined `SHA256SUMS.txt`, and publishes all 5 release assets to GitHub Releases.
