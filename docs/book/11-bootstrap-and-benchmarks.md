# 11. Self-Hosting Bootstrap & Live Benchmarks (`v0.111.0`)

## Stage-3 Self-Hosted Compiler Fixed Point

Izel compiles itself through a verified Stage-3 → Stage-4 → Stage-5 bootstrap pipeline (`compiler/izelc.iz`, `compiler/lexer.iz`, `compiler/parser.iz`), verified by SHA-256 checksums in `tools/bootstrap/bootstrap_sources.sha256` and gated on every pull request in GitHub Actions CI alongside a literal **100.00% nightly function/branch/line/region coverage gate**.

```bash
sha256sum -c tools/bootstrap/bootstrap_sources.sha256
bash tools/bootstrap/self_host_bootstrap.sh --execute
```

## Live 14-Domain Benchmarks & Blood Challenger

Reproduce the full 14-workload benchmark suite, binary footprint comparison, and chart regeneration (`docs/assets/benchmark_chart.png`):

```bash
python3 benchmarks/run_benchmarks.py
```

- **`fib32` Stripped AOT Footprint (`v0.111.0`)**: **14,480 B (14.1 KiB)** compiled in **73.90 ms** — matching GCC 12 `-O3 -s` (`14,480 B`), **23.3× lighter** than Rust `1.100 -O -C strip=symbols` (`337,384 B`), and **~8.13× lighter** than Blood `v0.0.17`'s published `115 KiB` reference binary.
- **Runtime Wins**: **10 / 14** #1 fastest overall (11/14 vs GCC 12 `-O3`, 12/14 vs C++20 `-O3`, 11/14 vs Rust `1.100 -O3`); **100 / 100** sample applications pass in `2.949s`.
- **Blood Competitor Harness (`benchmarks/blood_challenger.py`)**: Automatically detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed on the benchmark host (`not installed` on the current Xeon CI host, so published reference metadata is used transparently without fabricating live timings).
