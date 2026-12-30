# CI & Release Workflow Notes (`v0.100.0`)

All GitHub Actions workflows under `.github/workflows/` are live on `main` and use Node 24 (`FORCE_JAVASCRIPT_ACTIONS_TO_NODE24: true`).

## Continuous Integration (`.github/workflows/ci.yml`)

- **`lint-and-test`**: Runs `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test --manifest-path tools/playground/wasm/Cargo.toml`, `node tools/grammar/vscode-izel/test/extension.test.js`, `node tools/playground/server.test.js`, and `python3 -m unittest discover -s packaging -p 'test_*.py' -v`.
- **`coverage`**: Runs `cargo llvm-cov` on stable Rust with `permissions: contents: read` and `IZEL_MIN_COVERAGE: 99.9` (stable `rustc` ignores `#[cfg_attr(coverage_nightly, coverage(off))]`, leaving gated lines at ~99.91% LCOV), uploading the `coverage-badge` artifact.
- **`publish-coverage-badge`**: Runs after `coverage` on `main` pushes only (`permissions: contents: write`, serialized via `concurrency: { group: publish-coverage-badge, cancel-in-progress: false }`) to publish the downloaded badge artifact to `gh-pages`.
- **`branch-coverage`**: Runs `cargo +nightly llvm-cov --workspace --all-features --branch` and enforces literal **100.00%** function, branch, line, and region coverage (`0` missed).
- **`self-host-stage3`**: Builds `./target/release/izelc`, compiles Stage-2 -> Stage-3 -> Stage-4 -> Stage-5 with bit-for-bit fixed-point verification (`stage3.ll == stage4.ll == stage5.ll`), and runs `bash tools/bootstrap/stage3_suite.sh "${WORK}/izelc_stage3" "${WORK}/suite"`.

## Release Automation (`.github/workflows/release.yml`)

Triggered on `v*` tag pushes (all official release tags are GPG-signed; 6 jobs total):
- **`verify-version`**: Verifies the pushed tag matches `Cargo.toml` and all versioned manifests, installers, packaging formulas, `SECURITY.md`, `std/http.iz`, and release docs before building.
- **`build-release-artifacts` (4 targets)**: Builds release binaries (`izelc`, `izel`) across `linux-x86_64`, `linux-aarch64`, `macos-aarch64`, and `windows-x86_64`, runs post-build smoke tests, and packages `.tar.gz` / `.zip` archives with per-artifact `.sha256` files.
- **`publish-release`**: Generates a combined `SHA256SUMS.txt`, populates checksums in `izel.rb`, `VoxDroid.Izel.yaml`, and `izel.json`, and publishes all 8 release assets to GitHub Releases.

## Nightly Regression & Fuzzing (`.github/workflows/nightly.yml`)

- Runs scheduled nightly `cargo test --workspace` and a 120-second `cargo fuzz run lexer_fuzz` pass on nightly Rust (`main`).
