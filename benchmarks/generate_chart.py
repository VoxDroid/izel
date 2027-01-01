#!/usr/bin/env python3
"""Generate docs/assets/benchmark_chart.png dynamically from benchmarks/results.json."""

import argparse
import json
import os
import re
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np


WORKLOADS = [
    ("fib32", "01 · fib32"),
    ("loop_5m", "02 · loop_5m"),
    ("xorshift_10m", "03 · xorshift_10m"),
    ("sieve_1m", "04 · sieve_1m"),
    ("fp_sqrt_10m", "05 · fp_sqrt_10m"),
    ("zone_arena_1m", "06 · zone_arena_1m"),
    ("simd_dot_4m", "07 · simd_dot_4m"),
    ("selfhost_lexer_1mb", "08 · lexer_1mb"),
    ("collatz_100k", "09 · collatz_100k"),
    ("stage3_selfhost_compile", "10 · stage3_ir"),
    ("tribonacci_26", "11 · trib26"),
    ("zone_tree_2m", "12 · zone_tree_2m"),
    ("matmul_256_simd", "13 · matmul_256"),
    ("conv1d_2m_simd", "14 · conv1d_2m"),
]


def _short_c_label(raw: str) -> str:
    low = (raw or "").lower()
    m = re.search(r"(\d+\.\d+|\d+)", raw or "")
    ver = m.group(1).split(".")[0] if m else ""
    if "clang" in low:
        return f"Clang {ver} -O3".strip()
    if "gcc" in low:
        return f"GCC {ver} -O3".strip()
    return "C -O3"


def _short_rust_label(raw: str) -> str:
    m = re.search(r"(\d+\.\d+)", raw or "")
    return f"Rust {m.group(1)} -O3" if m else "Rust -O3"


def generate_chart(input_json: str, output_png: str, dpi: int = 160) -> None:
    with open(input_json, "r", encoding="utf-8") as f:
        data = json.load(f)

    sys_info = data.get("system", {})
    izel_raw = sys_info.get("izelc", "izelc")
    izel_ver = izel_raw.split()[-1] if izel_raw else "latest"
    c_label = _short_c_label(sys_info.get("c_compiler", ""))
    rs_label = _short_rust_label(sys_info.get("rustc", ""))

    labels = []
    rs_ratios = []
    c_ratios = []
    blood_ratios = []
    wins_overall = 0
    wins_rs = 0
    wins_cpp = 0

    for key, label in WORKLOADS:
        entry = data.get(key)
        if not isinstance(entry, dict):
            continue
        iz = entry.get("izel_aot_O3", {}).get("median_ms")
        c_ms = (entry.get("c_O3") or entry.get("c_clang17_O3") or {}).get("median_ms")
        rs_ms = entry.get("rust_O3", {}).get("median_ms")
        cpp_ms = (entry.get("cpp_gpp12_O3") or entry.get("cpp20_O3") or {}).get("median_ms")
        go_ms = (entry.get("go_1_19") or entry.get("go") or {}).get("median_ms")
        blood_ms = (
            entry.get("blood_o3", {}).get("median_ms")
            if isinstance(entry.get("blood_o3"), dict)
            else None
        )
        if not iz or iz <= 0:
            continue
        labels.append(label)
        rs_ratios.append((rs_ms / iz) if rs_ms else 1.0)
        c_ratios.append((c_ms / iz) if c_ms else 1.0)
        blood_ratios.append((blood_ms / iz) if blood_ms else None)

        native_others = [v for v in (c_ms, rs_ms, cpp_ms, go_ms, blood_ms) if v]
        if native_others and iz <= min(native_others):
            wins_overall += 1
        if rs_ms and iz <= rs_ms:
            wins_rs += 1
        if cpp_ms and iz <= cpp_ms:
            wins_cpp += 1

    has_live_blood = any(v is not None for v in blood_ratios)
    y = np.arange(len(labels))
    bar_h = 0.25 if has_live_blood else 0.36

    fig, ax = plt.subplots(figsize=(12, 7.2), dpi=dpi)
    fig.patch.set_facecolor("#0d1117")
    ax.set_facecolor("#0d1117")

    if has_live_blood:
        b_vals = [v if v is not None else 1.0 for v in blood_ratios]
        ax.barh(y - bar_h, [v - 1.0 for v in rs_ratios], left=1.0, height=bar_h, color="#38bdf8", label=f"Izel v{izel_ver} speedup vs {rs_label}")
        ax.barh(y, [v - 1.0 for v in c_ratios], left=1.0, height=bar_h, color="#34d399", label=f"Izel v{izel_ver} speedup vs {c_label}")
        ax.barh(y + bar_h, [v - 1.0 for v in b_vals], left=1.0, height=bar_h, color="#f43f5e", label=f"Izel v{izel_ver} speedup vs Blood -O3")
    else:
        ax.barh(y - bar_h / 2, [v - 1.0 for v in rs_ratios], left=1.0, height=bar_h, color="#38bdf8", label=f"Izel v{izel_ver} speedup vs {rs_label}")
        ax.barh(y + bar_h / 2, [v - 1.0 for v in c_ratios], left=1.0, height=bar_h, color="#34d399", label=f"Izel v{izel_ver} speedup vs {c_label}")

    ax.axvline(1.0, color="#718096", linestyle="--", linewidth=1.1, zorder=1)
    ax.set_xscale("log")
    all_vals = [v for v in rs_ratios + c_ratios + [b for b in blood_ratios if b] if v > 0]
    xmin = min(0.75, min(all_vals) * 0.85) if all_vals else 0.75
    xmax = max(all_vals) * 1.45 if all_vals else 30.0
    ax.set_xlim(xmin, xmax)
    ax.set_yticks(y)
    ax.set_yticklabels(labels, color="#e2e8f0", fontsize=10, fontweight="medium")
    ax.invert_yaxis()

    for idx, (rv, cv) in enumerate(zip(rs_ratios, c_ratios)):
        r_y = idx - (bar_h if has_live_blood else bar_h / 2)
        c_y = idx + (0.0 if has_live_blood else bar_h / 2)
        ax.text(rv * (1.04 if rv >= 1.0 else 0.96), r_y, f"{rv:.2f}×", va="center", ha="left" if rv >= 1.0 else "right", color="#7dd3fc" if rv >= 1.0 else "#fca5a5", fontsize=8.5, fontweight="bold")
        ax.text(cv * (1.04 if cv >= 1.0 else 0.96), c_y, f"{cv:.2f}×", va="center", ha="left" if cv >= 1.0 else "right", color="#6ee7b7" if cv >= 1.0 else "#fca5a5", fontsize=8.5, fontweight="bold")
        if has_live_blood and blood_ratios[idx]:
            bv = blood_ratios[idx]
            ax.text(bv * (1.04 if bv >= 1.0 else 0.96), idx + bar_h, f"{bv:.2f}×", va="center", ha="left" if bv >= 1.0 else "right", color="#fda4af" if bv >= 1.0 else "#fca5a5", fontsize=8.5, fontweight="bold")

    ax.set_xlabel("Speedup Ratio (× faster than baseline, log scale; >1.0× = Izel faster)", color="#cbd5e1", fontsize=10, labelpad=8)
    ax.set_title(
        f"Izel v{izel_ver} Live 14-Domain Benchmarks — {wins_overall}/14 #1 Overall · {wins_rs}/14 vs Rust · {wins_cpp}/14 vs C++20",
        color="#f8fafc",
        fontsize=12.5,
        fontweight="bold",
        pad=14,
    )

    fp = data.get("binary_footprint_fib32", {})
    blood_ref = data.get("blood_comparison_published_ref", {})
    cpu = sys_info.get("cpu_model", "Linux x86_64")
    iz_kib = round(fp.get("izel_aot_o3_strip_bytes", 0) / 1024.0, 1) if fp.get("izel_aot_o3_strip_bytes") else 0
    iz_ms = fp.get("izel_aot_o3_strip_compile_ms", 0)
    blood_ratio = blood_ref.get("izel_lighter_than_blood_ratio")
    footer = f"Host: {cpu} · fib32 stripped AOT: {iz_kib} KiB ({iz_ms} ms)"
    if blood_ratio:
        footer += f" · ~{blood_ratio}× lighter than Blood v0.0.17 pub ref (115 KiB)"
    fig.text(0.5, 0.012, footer, ha="center", color="#94a3b8", fontsize=8.5)

    ax.tick_params(axis="x", colors="#94a3b8")
    ax.grid(axis="x", color="#1e293b", linestyle="-", linewidth=0.7, alpha=0.8)
    for spine in ax.spines.values():
        spine.set_color("#2d3748")
    leg = ax.legend(loc="lower right", facecolor="#161b22", edgecolor="#30363d", fontsize=9.5)
    for t in leg.get_texts():
        t.set_color("#e2e8f0")

    os.makedirs(os.path.dirname(os.path.abspath(output_png)), exist_ok=True)
    plt.tight_layout(rect=[0, 0.035, 1, 1])
    plt.savefig(output_png, dpi=dpi, facecolor=fig.get_facecolor())
    plt.close(fig)


def main():
    repo_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    parser = argparse.ArgumentParser(description="Generate Izel benchmark chart PNG.")
    parser.add_argument("--input", default=os.path.join(repo_root, "benchmarks", "results.json"))
    parser.add_argument("--output", default=os.path.join(repo_root, "docs", "assets", "benchmark_chart.png"))
    parser.add_argument("--dpi", type=int, default=160)
    args = parser.parse_args()
    generate_chart(args.input, args.output, dpi=args.dpi)
    print(f"Generated {args.output}")


if __name__ == "__main__":
    main()
