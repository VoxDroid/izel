# Appendix C: Standard Library API (Normative)

This appendix maps Izel's standard library modules to the current `std/` implementation and regression guarantees.

Reference modules live under `std/` (32 `.iz` modules) and are regression-checked across `crates/izel_driver/tests/` and `crates/izel_codegen/`.

## Conformance Expectations

- Declared standard modules under `std/` MUST remain parseable, resolvable, and compilable by `izelc`.
- Regressions in runtime-backed standard library surfaces (`io`, `fs`, `net`, `http`, `collections`, `sync`, `thread`, `process`) MUST be guarded by automated integration tests.

## Standard Library Module Groups (`std/*.iz`)

- **Core & Text:** `str`, `bytes`, `bits`, `math`, `mem`, `collections`, `rand`, `uuid`.
- **System & Runtime:** `io`, `fs`, `path`, `env`, `args`, `process`, `time`, `datetime`, `tui`.
- **Concurrency:** `thread`, `sync`.
- **Networking & Web:** `net`, `http`, `ip`, `url`.
- **Data, Encoding & Parsing:** `json`, `toml`, `csv`, `base64`, `glob`, `regex`, `semver`.
- **Hashing & Crypto:** `hash`, `crypto`.

## Evolution Policy

New modules MAY be added in minor revisions. Removal or incompatible renaming of existing `std/*.iz` modules requires a documented migration path in `CHANGELOG.md`.
