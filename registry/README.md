# Izel Local Registry Seed Fixture

> **Status:** Offline local seed fixture only. `https://registry.izel.dev` is a placeholder default endpoint in `izel_pm` and is **not** a live hosted package registry server.

## Layout

- `index/packages.json`: Minimal offline seed index (`registry: "izel-public"`, `status: "offline-seed-fixture"`) listing only the bundled `std` library for local package-manager and integration tests.

## Notes

- Previously, this fixture listed speculative third-party package names (`izel-math`, `izel-json`, `izel-tui`, `izel-http`) that do not exist as published packages; those fictional entries were removed to keep the repository accurate.
