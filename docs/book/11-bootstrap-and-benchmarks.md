# 11. Self-Hosting Bootstrap & Live Benchmarks (`v1.0.0`)

## Stage-3 Self-Hosted Compiler Fixed Point

Izel compiles itself through a verified Stage-3 → Stage-4 → Stage-5 bootstrap pipeline (`compiler/izelc.iz`; `compiler/lexer.iz` and `compiler/parser.iz` are standalone demos), verified by SHA-256 checksum in `tools/bootstrap/bootstrap_sources.sha256` (`Stage-3 == Stage-4 == Stage-5` bit-for-bit LLVM IR fixed point; `stage3_suite.sh` 60/60 PASS). Note: `compiler/izelc.iz` targets the verified Stage-3 bootstrap subset rather than full parity with Rust Stage-1 `izelc`. This bootstrap fixed point is gated on every pull request in GitHub Actions CI alongside a literal **100.00% nightly function/branch/line/region coverage gate** (`41,114 R / 2,456 F / 39,951 L / 8,996 B`, 0 missed across all 58 files).

```bash
sha256sum -c tools/bootstrap/bootstrap_sources.sha256
bash tools/bootstrap/self_host_bootstrap.sh --execute
bash tools/bootstrap/stage3_suite.sh
```

## Live 14-Domain Benchmarks & Blood Challenger

Reproduce the full 14-workload benchmark suite, binary footprint comparison, and diverging log-scale chart regeneration (`docs/assets/benchmark_chart.png`):

```bash
python3 benchmarks/run_benchmarks.py
```

- **`fib32` Stripped AOT Footprint (`v0.116.0` baseline)**: **14,480 B (14.14 KiB)** compiled in **41.15 ms** (`11,032 KiB` peak RSS) — matching GCC 12 `-O3 -s` (`14,480 B` in `64.50 ms`), **23.3× lighter** than Rust `1.100.1 -C opt-level=3 -C strip=symbols` (`337,384 B` in `88.00 ms`), and **~8.13× lighter** than Blood `v0.0.17`'s published `115 KiB` reference binary (with `41.15 ms` full cold AOT compile+link vs Blood's published `77.84 ms` incremental leaf check).
- **14-Domain Live Showdown (`v0.116.0` baseline)**: **12/14 #1 fastest overall** (**14/14 clean sweep** over C++20, Go 1.19.8, and Python 3.11.2), retaining **#1 on `simd_dot_4m`** (`30.40 ms` vs Go `32.79 ms`, C `59.66 ms`, Rust `59.87 ms`) via Linux Transparent Huge Pages (`madvise(MADV_HUGEPAGE)`) on `>= 2 MiB` zone arena slabs.
- **Runtime Wins**: **12 / 14 #1 fastest overall** (14/14 vs C++20 `-O3`, Rust `1.100.1 -O3`, and Python 3.11; 13/14 vs GCC 12 `-O3` and Go 1.19.8); **100 / 100** sample applications pass in `1.787 s` (`55.96 apps/sec`).
- **Blood Competitor Harness (`benchmarks/blood_challenger.py`)**: Automatically detects both [`anomalyco/blood`](https://blood-lang.org) and [`jkindrix/blood`](https://github.com/jkindrix/blood) when installed on the benchmark host (`not installed` on the current Xeon CI host, so published reference metadata is used transparently without fabricating live timings).
