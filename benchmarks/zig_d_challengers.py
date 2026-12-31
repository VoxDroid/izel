"""Zig 0.13 (-OReleaseFast, LLVM 18) and D (ldc2 1.30 -O3 -release, LLVM 14)
systems-language challengers for Izel's 14-domain benchmark suite.
"""

import os
import shutil
import subprocess
import tempfile
from typing import Callable, Dict, Any


def _find_zig() -> str:
    found = shutil.which("zig")
    if found:
        return found
    for cand in [
        os.path.expanduser("~/.local/bin/zig"),
        "/tmp/zig_tool/zig-linux-x86_64-0.13.0/zig",
    ]:
        if os.path.isfile(cand):
            return cand
    raise FileNotFoundError("zig binary not found")


def _compile_zig(tmp: str, name: str, code: str, link_c: bool = False) -> str | None:
    try:
        zig = _find_zig()
    except FileNotFoundError:
        return None
    src = os.path.join(tmp, f"{name}.zig")
    out = os.path.join(tmp, f"{name}_zig")
    cache = os.path.join(tmp, f"zig_cache_{name}")
    with open(src, "w", encoding="utf-8") as f:
        f.write(code)
    cmd = [zig, "build-exe", "-OReleaseFast", f"-femit-bin={out}", "--cache-dir", cache, "--global-cache-dir", cache]
    if link_c:
        cmd.append("-lc")
    cmd.append(src)
    subprocess.run(cmd, check=True, capture_output=True)
    return out


def _compile_d(tmp: str, name: str, code: str) -> str | None:
    if not shutil.which("ldc2"):
        return None
    src = os.path.join(tmp, f"{name}.d")
    out = os.path.join(tmp, f"{name}_d")
    with open(src, "w", encoding="utf-8") as f:
        f.write(code)
    subprocess.run(["ldc2", "-O3", "-release", f"-of={out}", src], check=True, capture_output=True)
    return out


def run_zig_d_challengers(
    results: Dict[str, Any],
    run_timed: Callable[..., Dict[str, Any]],
) -> None:
    """Runs Zig 0.13 (-OReleaseFast) and D (ldc2 1.30 -O3 -release) across all 14 domains."""

    with tempfile.TemporaryDirectory(prefix="izel_zig_d_") as tmp:
        # 01. fib32 == 2178309
        exp = "2178309"
        zig_b = _compile_zig(tmp, "fib32", """
const std = @import("std");
fn fib(n: i32) i32 {
    if (n <= 1) return n;
    return fib(n - 1) + fib(n - 2);
}
pub fn main() !void {
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{fib(32)});
}
""")
        d_b = _compile_d(tmp, "fib32", """
import core.stdc.stdio;
int fib(int n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }
void main() { printf("%d\\n", fib(32)); }
""")
        if zig_b is not None:
            results["fib32"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["fib32"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 02. loop_5m
        exp = results["loop_5m"]["expected"]
        zig_b = _compile_zig(tmp, "loop5m", """
const std = @import("std");
pub fn main() !void {
    var lim_var: i32 = 5_000_000;
    const limit: i32 = @as(*const volatile i32, &lim_var).*;
    var acc: i32 = 0;
    var i: i32 = 0;
    while (i < limit) : (i += 1) {
        acc += i * 3 + 7;
        if (acc >= 1_000_000_007) acc -= 1_000_000_007;
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{acc});
}
""")
        d_b = _compile_d(tmp, "loop5m", """
import core.stdc.stdio;
__gshared int g_limit = 5_000_000;
void main() {
    int limit = g_limit;
    int acc = 0;
    for (int i = 0; i < limit; i++) {
        acc += i * 3 + 7;
        if (acc >= 1_000_000_007) acc -= 1_000_000_007;
    }
    printf("%d\\n", acc);
}
""")
        if zig_b is not None:
            results["loop_5m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["loop_5m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 03. xorshift_10m == 64802528
        exp = results["xorshift_10m"]["expected"]
        zig_b = _compile_zig(tmp, "xor10m", """
const std = @import("std");
pub fn main() !void {
    var r_var: i32 = 10_000_000;
    const rounds: i32 = @as(*const volatile i32, &r_var).*;
    var x: i32 = 246353424;
    var acc: i32 = 0;
    var i: i32 = 0;
    while (i < rounds) : (i += 1) {
        x ^= @as(i32, @bitCast(@as(u32, @bitCast(x)) << 13));
        x ^= (x >> 17) & 32767;
        x ^= @as(i32, @bitCast(@as(u32, @bitCast(x)) << 5));
        acc = (acc ^ x) & 1073741823;
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{acc});
}
""")
        d_b = _compile_d(tmp, "xor10m", """
import core.stdc.stdio;
__gshared int g_rounds = 10_000_000;
void main() {
    int rounds = g_rounds;
    int x = 246353424, acc = 0;
    for (int i = 0; i < rounds; i++) {
        x ^= cast(int)(cast(uint)x << 13);
        x ^= (x >> 17) & 32767;
        x ^= cast(int)(cast(uint)x << 5);
        acc = (acc ^ x) & 1073741823;
    }
    printf("%d\\n", acc);
}
""")
        if zig_b is not None:
            results["xorshift_10m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["xorshift_10m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 04. sieve_1m == 78498
        exp = results["sieve_1m"]["expected"]
        zig_b = _compile_zig(tmp, "sieve1m", """
const std = @import("std");
pub fn main() !void {
    var lim_var: usize = 1_000_000;
    const n: usize = @as(*const volatile usize, &lim_var).*;
    const alloc = std.heap.c_allocator;
    const flags = try alloc.alloc(u8, n + 1);
    defer alloc.free(flags);
    @memset(flags, 0);
    var p: usize = 2;
    while (p * p <= n) : (p += 1) {
        if (flags[p] == 0) {
            var m: usize = p * p;
            while (m <= n) : (m += p) flags[m] = 1;
        }
    }
    var cnt: usize = 0;
    var k: usize = 2;
    while (k <= n) : (k += 1) {
        if (flags[k] == 0) cnt += 1;
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{cnt});
}
""", link_c=True)
        d_b = _compile_d(tmp, "sieve1m", """
import core.stdc.stdio;
__gshared int g_lim = 1_000_000;
void main() {
    int n = g_lim;
    auto flags = new ubyte[](n + 1);
    for (int p = 2; p * p <= n; p++) {
        if (flags[p] == 0) {
            for (int m = p * p; m <= n; m += p) flags[m] = 1;
        }
    }
    int cnt = 0;
    for (int k = 2; k <= n; k++) if (flags[k] == 0) cnt++;
    printf("%d\\n", cnt);
}
""")
        if zig_b is not None:
            results["sieve_1m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["sieve_1m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 05. fp_sqrt_10m
        exp = results["fp_sqrt_10m"]["expected"]
        zig_b = _compile_zig(tmp, "fpsqrt", """
const std = @import("std");
pub fn main() !void {
    var lim_var: i32 = 10_000_000;
    const lim: i32 = @as(*const volatile i32, &lim_var).*;
    var acc: f64 = 0.0;
    var i: i32 = 1;
    while (i <= lim) : (i += 1) {
        acc += @sqrt(@as(f64, @floatFromInt(i)));
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d:.6}\\n", .{acc});
}
""")
        d_b = _compile_d(tmp, "fpsqrt", """
import core.stdc.stdio;
import std.math : sqrt;
__gshared int g_lim = 10_000_000;
void main() {
    int lim = g_lim;
    double acc = 0.0;
    for (int i = 1; i <= lim; i++) acc += sqrt(cast(double)i);
    printf("%.6f\\n", acc);
}
""")
        if zig_b is not None:
            results["fp_sqrt_10m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["fp_sqrt_10m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 06. zone_arena_1m == 340768960
        exp = results["zone_arena_1m"]["expected"]
        zig_b = _compile_zig(tmp, "zone1m", """
const std = @import("std");
const Node = struct { a: i32, b: i32, c: i32, d: i32 };
pub fn main() !void {
    var r_var: i32 = 10;
    var p_var: usize = 100_000;
    const rounds: i32 = @as(*const volatile i32, &r_var).*;
    const per: usize = @as(*const volatile usize, &p_var).*;
    const alloc = std.heap.c_allocator;
    var total: i32 = 0;
    var r: i32 = 0;
    while (r < rounds) : (r += 1) {
        const nodes = try alloc.alloc(*Node, per);
        var i: usize = 0;
        while (i < per) : (i += 1) {
            const n = try alloc.create(Node);
            const ii: i32 = @intCast(i);
            n.* = .{ .a = ii, .b = ii * 3 + 1, .c = 0, .d = 0 };
            total += (n.a ^ n.b) & 1023;
            nodes[i] = n;
        }
        for (nodes) |n| alloc.destroy(n);
        alloc.free(nodes);
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{total});
}
""", link_c=True)
        d_b = _compile_d(tmp, "zone1m", """
import core.stdc.stdio;
import core.stdc.stdlib : malloc, free;
struct Node { int a, b, c, d; }
__gshared int g_rounds = 10, g_per = 100_000;
void main() {
    int rounds = g_rounds, per = g_per;
    int total = 0;
    for (int r = 0; r < rounds; r++) {
        auto nodes = cast(Node**)malloc(per * (Node*).sizeof);
        for (int i = 0; i < per; i++) {
            auto n = cast(Node*)malloc(Node.sizeof);
            n.a = i; n.b = i * 3 + 1; n.c = 0; n.d = 0;
            total += (n.a ^ n.b) & 1023;
            nodes[i] = n;
        }
        for (int i = 0; i < per; i++) free(nodes[i]);
        free(nodes);
    }
    printf("%d\\n", total);
}
""")
        if zig_b is not None:
            results["zone_arena_1m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["zone_arena_1m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 07. simd_dot_4m
        exp = results["simd_dot_4m"]["expected"]
        zig_b = _compile_zig(tmp, "simddot", """
const std = @import("std");
pub fn main() !void {
    var vn: usize = 4_000_000;
    const n: usize = @as(*const volatile usize, &vn).*;
    const alloc = std.heap.c_allocator;
    const a = try alloc.alloc(f64, n);
    defer alloc.free(a);
    const b = try alloc.alloc(f64, n);
    defer alloc.free(b);
    var i: usize = 0;
    while (i < n) : (i += 1) {
        a[i] = @floatFromInt((i & 15) + 1);
        b[i] = @floatFromInt(((i * 3) & 15) + 1);
    }
    var acc: f64 = 0.0;
    i = 0;
    while (i < n) : (i += 1) acc += a[i] * b[i];
    const out = std.io.getStdOut().writer();
    try out.print("{d:.6}\\n", .{acc});
}
""", link_c=True)
        d_b = _compile_d(tmp, "simddot", """
import core.stdc.stdio;
__gshared size_t g_n = 4_000_000;
void main() {
    size_t n = g_n;
    auto a = new double[](n);
    auto b = new double[](n);
    for (size_t i = 0; i < n; i++) {
        a[i] = cast(double)((i & 15) + 1);
        b[i] = cast(double)(((i * 3) & 15) + 1);
    }
    double acc = 0.0;
    for (size_t i = 0; i < n; i++) acc += a[i] * b[i];
    printf("%.6f\\n", acc);
}
""")
        if zig_b is not None:
            results["simd_dot_4m"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["simd_dot_4m"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 08. selfhost_lexer_1mb == 380000
        exp = results["selfhost_lexer_1mb"]["expected"]
        zig_b = _compile_zig(tmp, "lex1mb", """
const std = @import("std");
const Tok = struct { kind: i32, start: i32, end: i32 };
inline fn isAlnum(c: u8) bool {
    return (c >= 97 and c <= 122) or (c >= 48 and c <= 57) or c == 95;
}
pub fn main() !void {
    const sample = "forge main() -> int { let ~x = 21 + 21; give x }\\n";
    const reps: usize = 20_000;
    const total = sample.len * reps;
    const alloc = std.heap.c_allocator;
    const buf = try alloc.alloc(u8, total);
    defer alloc.free(buf);
    var r: usize = 0;
    while (r < reps) : (r += 1) {
        @memcpy(buf[r * sample.len .. (r + 1) * sample.len], sample);
    }
    var toks = try std.ArrayList(*Tok).initCapacity(alloc, 400_000);
    defer {
        for (toks.items) |t| alloc.destroy(t);
        toks.deinit();
    }
    var pos: usize = 0;
    while (pos < total) {
        const c = buf[pos];
        if (c == 32 or c == 10 or c == 9 or c == 13) { pos += 1; continue; }
        const st: i32 = @intCast(pos);
        if (c >= 48 and c <= 57) {
            while (pos < total and buf[pos] >= 48 and buf[pos] <= 57) pos += 1;
            const t = try alloc.create(Tok);
            t.* = .{ .kind = 2, .start = st, .end = @intCast(pos) };
            try toks.append(t);
        } else if (isAlnum(c)) {
            while (pos < total and isAlnum(buf[pos])) pos += 1;
            const t = try alloc.create(Tok);
            t.* = .{ .kind = 1, .start = st, .end = @intCast(pos) };
            try toks.append(t);
        } else {
            pos += 1;
            const t = try alloc.create(Tok);
            t.* = .{ .kind = 3, .start = st, .end = @intCast(pos) };
            try toks.append(t);
        }
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{toks.items.len});
}
""", link_c=True)
        d_b = _compile_d(tmp, "lex1mb", """
import core.stdc.stdio;
import core.stdc.stdlib : malloc, free;
import core.stdc.string : memcpy;
struct Tok { int kind, start, end; }
pragma(inline, true) bool isAlnum(ubyte c) {
    return (c >= 97 && c <= 122) || (c >= 48 && c <= 57) || c == 95;
}
void main() {
    immutable string sample = "forge main() -> int { let ~x = 21 + 21; give x }\\n";
    size_t slen = sample.length;
    size_t reps = 20_000;
    size_t total = slen * reps;
    auto buf = cast(ubyte*)malloc(total);
    for (size_t r = 0; r < reps; r++) memcpy(buf + r * slen, sample.ptr, slen);
    auto toks = cast(Tok**)malloc(400_000 * (Tok*).sizeof);
    size_t count = 0;
    size_t pos = 0;
    while (pos < total) {
        ubyte c = buf[pos];
        if (c == 32 || c == 10 || c == 9 || c == 13) { pos++; continue; }
        int st = cast(int)pos;
        if (c >= 48 && c <= 57) {
            while (pos < total && buf[pos] >= 48 && buf[pos] <= 57) pos++;
            auto t = cast(Tok*)malloc(Tok.sizeof);
            *t = Tok(2, st, cast(int)pos);
            toks[count++] = t;
        } else if (isAlnum(c)) {
            while (pos < total && isAlnum(buf[pos])) pos++;
            auto t = cast(Tok*)malloc(Tok.sizeof);
            *t = Tok(1, st, cast(int)pos);
            toks[count++] = t;
        } else {
            pos++;
            auto t = cast(Tok*)malloc(Tok.sizeof);
            *t = Tok(3, st, cast(int)pos);
            toks[count++] = t;
        }
    }
    for (size_t i = 0; i < count; i++) free(toks[i]);
    free(toks);
    free(buf);
    printf("%zu\\n", count);
}
""")
        if zig_b is not None:
            results["selfhost_lexer_1mb"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["selfhost_lexer_1mb"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 09. collatz_100k == 10753840
        exp = results["collatz_100k"]["expected"]
        zig_b = _compile_zig(tmp, "collatz", """
const std = @import("std");
fn collatzLen(n: i32) i32 {
    if (n <= 1) return 0;
    if ((n & 1) == 0) return 1 + collatzLen(n >> 1);
    return 1 + collatzLen(n * 3 + 1);
}
pub fn main() !void {
    var total: i32 = 0;
    var i: i32 = 1;
    while (i <= 100_000) : (i += 1) total += collatzLen(i);
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{total});
}
""")
        d_b = _compile_d(tmp, "collatz", """
import core.stdc.stdio;
int collatzLen(int n) {
    if (n <= 1) return 0;
    if ((n & 1) == 0) return 1 + collatzLen(n >> 1);
    return 1 + collatzLen(n * 3 + 1);
}
void main() {
    int total = 0;
    for (int i = 1; i <= 100_000; i++) total += collatzLen(i);
    printf("%d\\n", total);
}
""")
        if zig_b is not None:
            results["collatz_100k"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["collatz_100k"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 10. stage3_selfhost_compile — compiler frontend -> LLVM IR emission speed
        p_zig = os.path.join(tmp, "comp_prog.zig")
        p_zig_ll = os.path.join(tmp, "comp_prog_zig.ll")
        p_zig_cache = os.path.join(tmp, "zig_comp_cache")
        with open(p_zig, "w", encoding="utf-8") as f:
            f.write(
                'const std = @import("std");\n'
                "fn fib(n: i64) i64 { return if (n <= 1) n else fib(n - 1) + fib(n - 2); }\n"
                "fn gcd(a0: i64, b0: i64) i64 {\n"
                "    var a = a0; var b = b0;\n"
                "    while (b != 0) { const t = @rem(a, b); a = b; b = t; }\n"
                "    return a;\n"
                "}\n"
                "pub fn main() !void {\n"
                '    const out = std.io.getStdOut().writer();\n'
                '    try out.print("{d}\\n{d}\\n", .{fib(30), gcd(1071, 462)});\n'
                "}\n"
            )
        p_d = os.path.join(tmp, "comp_prog.d")
        p_d_ll = os.path.join(tmp, "comp_prog_d.ll")
        with open(p_d, "w", encoding="utf-8") as f:
            f.write(
                "import core.stdc.stdio;\n"
                "long fib(long n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }\n"
                "long gcd(long a, long b) { while (b != 0) { long t = a % b; a = b; b = t; } return a; }\n"
                'void main() { printf("%ld\\n%ld\\n", fib(30), gcd(1071, 462)); }\n'
            )
        results["stage3_selfhost_compile"]["zig_0_13_fast"] = run_timed(
            [zig, "build-exe", "-OReleaseFast", f"-femit-llvm-ir={p_zig_ll}", "-fno-emit-bin", "--cache-dir", p_zig_cache, "--global-cache-dir", p_zig_cache, p_zig],
            runs=3,
        )
        results["stage3_selfhost_compile"]["d_ldc2_O3"] = run_timed(
            ["ldc2", "-O3", "-release", "-output-ll", f"-of={p_d_ll}", p_d],
            runs=5,
        )

        # 11. tribonacci_26 == 2555757
        exp = results["tribonacci_26"]["expected"]
        zig_b = _compile_zig(tmp, "trib26", """
const std = @import("std");
fn trib(n: i32) i32 {
    if (n <= 0) return 0;
    if (n <= 2) return 1;
    return trib(n - 1) + trib(n - 2) + trib(n - 3);
}
pub fn main() !void {
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{trib(26)});
}
""")
        d_b = _compile_d(tmp, "trib26", """
import core.stdc.stdio;
int trib(int n) {
    if (n <= 0) return 0;
    if (n <= 2) return 1;
    return trib(n - 1) + trib(n - 2) + trib(n - 3);
}
void main() { printf("%d\\n", trib(26)); }
""")
        if zig_b is not None:
            results["tribonacci_26"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["tribonacci_26"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 12. zone_tree_2m == 1427723612
        exp = results["zone_tree_2m"]["expected"]
        zig_b = _compile_zig(tmp, "tree2m", """
const std = @import("std");
const Node = struct { val: i32, l: ?*Node, r: ?*Node };
fn buildTree(alloc: std.mem.Allocator, depth: i32, val: i32) !*Node {
    const n = try alloc.create(Node);
    n.* = .{ .val = val, .l = null, .r = null };
    if (depth == 0) return n;
    const l = try buildTree(alloc, depth - 1, (val *% 2) +% 1);
    const r = try buildTree(alloc, depth - 1, (val *% 2) +% 2);
    n.l = l;
    n.r = r;
    n.val = (val +% l.val) +% r.val;
    return n;
}
fn freeTree(alloc: std.mem.Allocator, n: ?*Node) void {
    if (n) |p| {
        freeTree(alloc, p.l);
        freeTree(alloc, p.r);
        alloc.destroy(p);
    }
}
pub fn main() !void {
    const alloc = std.heap.c_allocator;
    var acc: i32 = 0;
    var i: i32 = 0;
    while (i < 10) : (i += 1) {
        const root = try buildTree(alloc, 17, 1);
        acc = acc +% root.val;
        freeTree(alloc, root);
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d}\\n", .{acc});
}
""", link_c=True)
        d_b = _compile_d(tmp, "tree2m", """
import core.stdc.stdio;
import core.stdc.stdlib : malloc, free;
struct Node { int val; Node* l; Node* r; }
Node* buildTree(int depth, int val) {
    auto n = cast(Node*)malloc(Node.sizeof);
    n.val = val;
    if (depth == 0) { n.l = null; n.r = null; return n; }
    n.l = buildTree(depth - 1, val * 2 + 1);
    n.r = buildTree(depth - 1, val * 2 + 2);
    n.val = val + n.l.val + n.r.val;
    return n;
}
void freeTree(Node* n) {
    if (n is null) return;
    freeTree(n.l);
    freeTree(n.r);
    free(n);
}
void main() {
    int acc = 0;
    for (int i = 0; i < 10; i++) {
        auto root = buildTree(17, 1);
        acc += root.val;
        freeTree(root);
    }
    printf("%d\\n", acc);
}
""")
        if zig_b is not None:
            results["zone_tree_2m"]["zig_0_13_fast"] = run_timed([zig_b], runs=5, expected_stdout=exp)
        if d_b is not None:
            results["zone_tree_2m"]["d_ldc2_O3"] = run_timed([d_b], runs=5, expected_stdout=exp)

        # 13. matmul_256_simd == 377487360.000000
        exp = results["matmul_256_simd"]["expected"]
        zig_b = _compile_zig(tmp, "mm256", """
const std = @import("std");
pub fn main() !void {
    const n: usize = 256;
    const alloc = std.heap.c_allocator;
    const a = try alloc.alloc(f64, n * n);
    defer alloc.free(a);
    const bt = try alloc.alloc(f64, n * n);
    defer alloc.free(bt);
    var i: usize = 0;
    while (i < n * n) : (i += 1) {
        a[i] = @floatFromInt((i & 7) + 1);
        bt[i] = @floatFromInt(((i * 3) & 7) + 1);
    }
    var checksum: f64 = 0.0;
    var r: usize = 0;
    while (r < n) : (r += 1) {
        const ro = r * n;
        var c: usize = 0;
        while (c < n) : (c += 1) {
            const co = c * n;
            var acc: f64 = 0.0;
            var k: usize = 0;
            while (k < n) : (k += 1) acc += a[ro + k] * bt[co + k];
            checksum += acc;
        }
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d:.6}\\n", .{checksum});
}
""", link_c=True)
        d_b = _compile_d(tmp, "mm256", """
import core.stdc.stdio;
void main() {
    enum size_t n = 256;
    auto a = new double[](n * n);
    auto bt = new double[](n * n);
    for (size_t i = 0; i < n * n; i++) {
        a[i] = cast(double)((i & 7) + 1);
        bt[i] = cast(double)(((i * 3) & 7) + 1);
    }
    double checksum = 0.0;
    for (size_t r = 0; r < n; r++) {
        size_t ro = r * n;
        for (size_t c = 0; c < n; c++) {
            size_t co = c * n;
            double acc = 0.0;
            for (size_t k = 0; k < n; k++) acc += a[ro + k] * bt[co + k];
            checksum += acc;
        }
    }
    printf("%.6f\\n", checksum);
}
""")
        if zig_b is not None:
            results["matmul_256_simd"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["matmul_256_simd"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)

        # 14. conv1d_2m_simd == 170000000.000000
        exp = results["conv1d_2m_simd"]["expected"]
        zig_b = _compile_zig(tmp, "conv1d", """
const std = @import("std");
pub fn main() !void {
    var vn: usize = 2_000_000;
    const n: usize = @as(*const volatile usize, &vn).*;
    const alloc = std.heap.c_allocator;
    const sig = try alloc.alloc(f64, n + 4);
    defer alloc.free(sig);
    const ker = [4]f64{ 1.0, 2.0, 3.0, 4.0 };
    var i: usize = 0;
    while (i < n + 4) : (i += 1) sig[i] = @floatFromInt((i & 15) + 1);
    var acc: f64 = 0.0;
    var k: usize = 0;
    while (k < n) : (k += 1) {
        acc += sig[k] * ker[0] + sig[k + 1] * ker[1] + sig[k + 2] * ker[2] + sig[k + 3] * ker[3];
    }
    const out = std.io.getStdOut().writer();
    try out.print("{d:.6}\\n", .{acc});
}
""", link_c=True)
        d_b = _compile_d(tmp, "conv1d", """
import core.stdc.stdio;
__gshared size_t g_n = 2_000_000;
void main() {
    size_t n = g_n;
    auto sig = new double[](n + 4);
    double[4] ker = [1.0, 2.0, 3.0, 4.0];
    for (size_t i = 0; i < n + 4; i++) sig[i] = cast(double)((i & 15) + 1);
    double acc = 0.0;
    for (size_t k = 0; k < n; k++) {
        acc += sig[k] * ker[0] + sig[k + 1] * ker[1] + sig[k + 2] * ker[2] + sig[k + 3] * ker[3];
    }
    printf("%.6f\\n", acc);
}
""")
        if zig_b is not None:
            results["conv1d_2m_simd"]["zig_0_13_fast"] = run_timed([zig_b], runs=7, expected_stdout=exp)
        if d_b is not None:
            results["conv1d_2m_simd"]["d_ldc2_O3"] = run_timed([d_b], runs=7, expected_stdout=exp)
