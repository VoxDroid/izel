"""Same-family compiled systems language challengers for Izel's 14-domain benchmark suite:
- C++20 (g++ 12 -O3, GCC backend)
- Zig (zig 0.13 -OReleaseFast, LLVM 18 backend)
- D (ldc2 1.30 -O3 -release, LLVM 14 backend)
- Go (go 1.19, Go SSA native backend)
- Nim (nim 1.6 -d:release, native C backend)
"""

import os
import shutil
HAS_NIM = shutil.which("nim") is not None
import subprocess
import tempfile
from typing import Callable, Dict, Any


def _compile_cpp(tmp: str, name: str, code: str, fast_math: bool = False) -> str:
    src = os.path.join(tmp, f"{name}.cpp")
    out = os.path.join(tmp, f"{name}_cpp")
    with open(src, "w", encoding="utf-8") as f:
        f.write(code)
    cmd = ["g++", "-std=c++20", "-O3", "-march=native"]
    if fast_math:
        cmd.append("-ffast-math")
    cmd.extend([src, "-o", out, "-lm"])
    subprocess.run(cmd, check=True)
    return out


def _compile_go(tmp: str, name: str, code: str) -> str:
    d = os.path.join(tmp, f"go_{name}")
    os.makedirs(d, exist_ok=True)
    src = os.path.join(d, "main.go")
    out = os.path.join(tmp, f"{name}_go")
    with open(src, "w", encoding="utf-8") as f:
        f.write(code)
    subprocess.run(["go", "build", "-o", out, src], check=True)
    return out


def _compile_nim(tmp: str, name: str, code: str):
    if not shutil.which('nim'):
        return None
    src = os.path.join(tmp, f"{name}.nim")
    out = os.path.join(tmp, f"{name}_nim")
    cache = os.path.join(tmp, f"nimcache_{name}")
    with open(src, "w", encoding="utf-8") as f:
        f.write(code)
    subprocess.run(
        ["nim", "c", "-d:release", "--hints:off", "--warnings:off", f"--nimcache:{cache}", f"-o:{out}", src],
        check=True,
        capture_output=True,
    )
    return out


def run_family_challengers(
    results: Dict[str, Any],
    run_timed: Callable[..., Dict[str, Any]],
) -> None:
    """Runs C++20 (g++ 12 -O3), Go 1.19, and Nim 1.6 (-d:release) across all 14 domains."""
    with tempfile.TemporaryDirectory(prefix="izel_family_") as tmp:
        # 01. fib32 == 2178309
        exp = "2178309"
        cpp_b = _compile_cpp(tmp, "fib32", """
#include <cstdio>
int fib(int n) { return n <= 1 ? n : fib(n - 1) + fib(n - 2); }
int main(int argc, char **argv) { (void)argv; std::printf("%d\\n", fib(32 + (argc / 1000))); }
""")
        go_b = _compile_go(tmp, "fib32", """package main
import ("fmt"; "os")
func fib(n int32) int32 { if n <= 1 { return n }; return fib(n-1) + fib(n-2) }
func main() { fmt.Println(fib(int32(32 + len(os.Args)/1000))) }
""")
        nim_b = _compile_nim(tmp, "fib32", """
proc fib(n: int32): int32 =
  if n <= 1: return n
  return fib(n - 1) + fib(n - 2)
echo fib(32)
""")
        results["fib32"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["fib32"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["fib32"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 02. loop_5m
        cpp_b = _compile_cpp(tmp, "loop5m", """
#include <cstdio>
int main() {
    volatile int limit = 5000000;
    int acc = 0;
    for (int i = 0; i < limit; i++) {
        int step = (i * 3) + 7;
        acc += step;
        if (acc >= 1000000007) acc -= 1000000007;
    }
    std::printf("%d\\n", acc);
}
""")
        exp = subprocess.check_output([cpp_b], text=True).strip()
        results["loop_5m"]["expected"] = exp
        go_b = _compile_go(tmp, "loop5m", """package main
import "fmt"
var limit int32 = 5000000
func main() {
    var acc int32 = 0
    for i := int32(0); i < limit; i++ {
        acc += i*3 + 7
        if acc >= 1000000007 { acc -= 1000000007 }
    }
    fmt.Println(acc)
}
""")
        nim_b = _compile_nim(tmp, "loop5m", """
var limit {.volatile.}: int32 = 5000000
var acc: int32 = 0
for i in 0'i32 ..< limit:
  acc += i * 3 + 7
  if acc >= 1000000007'i32: acc -= 1000000007'i32
echo acc
""")
        results["loop_5m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["loop_5m"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["loop_5m"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 03. xorshift_10m == 64802528
        exp = results["xorshift_10m"]["expected"]
        cpp_b = _compile_cpp(tmp, "xor10m", """
#include <cstdio>
#include <cstdint>
int main() {
    volatile int32_t rounds = 10000000;
    int32_t x = 246353424, acc = 0;
    for (int32_t i = 0; i < rounds; i++) {
        x ^= static_cast<int32_t>(static_cast<uint32_t>(x) << 13);
        x ^= ((x >> 17) & 32767);
        x ^= static_cast<int32_t>(static_cast<uint32_t>(x) << 5);
        acc = (acc ^ x) & 1073741823;
    }
    std::printf("%d\\n", acc);
}
""")
        go_b = _compile_go(tmp, "xor10m", """package main
import "fmt"
var rounds int32 = 10000000
func main() {
    var x int32 = 246353424
    var acc int32 = 0
    for i := int32(0); i < rounds; i++ {
        x ^= int32(uint32(x) << 13)
        x ^= (x >> 17) & 32767
        x ^= int32(uint32(x) << 5)
        acc = (acc ^ x) & 1073741823
    }
    fmt.Println(acc)
}
""")
        nim_b = _compile_nim(tmp, "xor10m", """
var rounds {.volatile.}: int32 = 10000000
var x: int32 = 246353424
var acc: int32 = 0
for i in 0'i32 ..< rounds:
  x = x xor cast[int32](cast[uint32](x) shl 13)
  x = x xor ((x shr 17) and 32767'i32)
  x = x xor cast[int32](cast[uint32](x) shl 5)
  acc = (acc xor x) and 1073741823'i32
echo acc
""")
        results["xorshift_10m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["xorshift_10m"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["xorshift_10m"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 04. sieve_1m == 78498
        exp = results["sieve_1m"]["expected"]
        cpp_b = _compile_cpp(tmp, "sieve1m", """
#include <cstdio>
#include <vector>
#include <cstdint>
int main() {
    volatile int lim = 1000000;
    int n = lim;
    std::vector<uint8_t> flags(n + 1, 0);
    for (int p = 2; p * p <= n; p++) {
        if (!flags[p]) {
            for (int m = p * p; m <= n; m += p) flags[m] = 1;
        }
    }
    int cnt = 0;
    for (int k = 2; k <= n; k++) if (!flags[k]) cnt++;
    std::printf("%d\\n", cnt);
}
""")
        go_b = _compile_go(tmp, "sieve1m", """package main
import "fmt"
var lim = 1000000
func main() {
    n := lim
    flags := make([]byte, n+1)
    for p := 2; p*p <= n; p++ {
        if flags[p] == 0 {
            for m := p * p; m <= n; m += p { flags[m] = 1 }
        }
    }
    cnt := 0
    for k := 2; k <= n; k++ { if flags[k] == 0 { cnt++ } }
    fmt.Println(cnt)
}
""")
        nim_b = _compile_nim(tmp, "sieve1m", """
var lim {.volatile.} = 1000000
let n = lim
var flags = newSeq[uint8](n + 1)
var p = 2
while p * p <= n:
  if flags[p] == 0:
    var m = p * p
    while m <= n:
      flags[m] = 1
      m += p
  inc p
var cnt = 0
for k in 2 .. n:
  if flags[k] == 0: inc cnt
echo cnt
""")
        results["sieve_1m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["sieve_1m"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["sieve_1m"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 05. fp_sqrt_10m
        exp = results["fp_sqrt_10m"]["expected"]
        cpp_b = _compile_cpp(tmp, "fpsqrt", """
#include <cstdio>
#include <cmath>
int main() {
    volatile int lim = 10000000;
    double acc = 0.0;
    for (int i = 1; i <= lim; i++) acc += std::sqrt(static_cast<double>(i));
    std::printf("%.6f\\n", acc);
}
""")
        go_b = _compile_go(tmp, "fpsqrt", """package main
import ("fmt"; "math")
var lim = 10000000
func main() {
    acc := 0.0
    for i := 1; i <= lim; i++ { acc += math.Sqrt(float64(i)) }
    fmt.Printf("%.6f\\n", acc)
}
""")
        nim_b = _compile_nim(tmp, "fpsqrt", """
import math, strformat
var lim {.volatile.} = 10000000
var acc = 0.0
for i in 1 .. lim:
  acc += sqrt(float64(i))
echo fmt"{acc:.6f}"
""")
        results["fp_sqrt_10m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["fp_sqrt_10m"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["fp_sqrt_10m"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 06. zone_arena_1m == 340768960
        exp = results["zone_arena_1m"]["expected"]
        cpp_b = _compile_cpp(tmp, "zone1m", """
#include <cstdio>
#include <vector>
struct Node { int a, b, c, d; };
int main() {
    volatile int rounds = 10, per = 100000;
    int total = 0;
    for (int r = 0; r < rounds; r++) {
        std::vector<Node> arena;
        arena.reserve(per);
        for (int i = 0; i < per; i++) {
            arena.push_back(Node{i, i * 3 + 1, 0, 0});
            const Node &n = arena.back();
            total += (n.a ^ n.b) & 1023;
        }
    }
    std::printf("%d\\n", total);
}
""")
        go_b = _compile_go(tmp, "zone1m", """package main
import "fmt"
type Node struct { a, b, c, d int32 }
var rounds, per int32 = 10, 100000
func main() {
    var total int32 = 0
    for r := int32(0); r < rounds; r++ {
        arena := make([]Node, per)
        for i := int32(0); i < per; i++ {
            arena[i] = Node{a: i, b: i*3 + 1}
            total += (arena[i].a ^ arena[i].b) & 1023
        }
    }
    fmt.Println(total)
}
""")
        nim_b = _compile_nim(tmp, "zone1m", """
type Node = ref object
  a, b, c, d: int32
var rounds {.volatile.}: int32 = 10
var per {.volatile.}: int32 = 100000
var total: int32 = 0
for r in 0'i32 ..< rounds:
  var nodes = newSeqOfCap[Node](per)
  for i in 0'i32 ..< per:
    let n = Node(a: i, b: i * 3 + 1)
    total += (n.a xor n.b) and 1023'i32
    nodes.add(n)
echo total
""")
        results["zone_arena_1m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["zone_arena_1m"]["go_1_19"] = run_timed([go_b], runs=5, expected_stdout=exp)
        if HAS_NIM:
            results["zone_arena_1m"]["nim_1_6_release"] = run_timed([nim_b], runs=5, expected_stdout=exp)

        # 07. simd_dot_4m
        exp = results["simd_dot_4m"]["expected"]
        cpp_b = _compile_cpp(tmp, "simddot", """
#include <cstdio>
#include <vector>
int main() {
    volatile int vn = 4000000;
    int n = vn;
    std::vector<double> a(n), b(n);
    for (int i = 0; i < n; i++) { a[i] = double((i & 15) + 1); b[i] = double(((i * 3) & 15) + 1); }
    double acc = 0.0;
    for (int i = 0; i < n; i++) acc += a[i] * b[i];
    std::printf("%.6f\\n", acc);
}
""", fast_math=True)
        go_b = _compile_go(tmp, "simddot", """package main
import "fmt"
var vn = 4000000
func main() {
    n := vn
    a := make([]float64, n)
    b := make([]float64, n)
    for i := 0; i < n; i++ { a[i] = float64((i&15)+1); b[i] = float64(((i*3)&15)+1) }
    acc := 0.0
    for i := 0; i < n; i++ { acc += a[i] * b[i] }
    fmt.Printf("%.6f\\n", acc)
}
""")
        nim_b = _compile_nim(tmp, "simddot", """
import strformat
var vn {.volatile.} = 4000000
let n = vn
var a = newSeq[float64](n)
var b = newSeq[float64](n)
for i in 0 ..< n:
  a[i] = float64((i and 15) + 1)
  b[i] = float64(((i * 3) and 15) + 1)
var acc = 0.0
for i in 0 ..< n:
  acc += a[i] * b[i]
echo fmt"{acc:.6f}"
""")
        results["simd_dot_4m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["simd_dot_4m"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["simd_dot_4m"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 08. selfhost_lexer_1mb == 380000
        exp = results["selfhost_lexer_1mb"]["expected"]
        cpp_b = _compile_cpp(tmp, "lex1mb", """
#include <cstdio>
#include <cstring>
#include <vector>
struct Tok { int kind, start, end; };
static inline bool is_alnum(int c) { return (c >= 97 && c <= 122) || (c >= 48 && c <= 57) || c == 95; }
int main() {
    const char *sample = "forge main() -> int { let ~x = 21 + 21; give x }\\n";
    int slen = (int)std::strlen(sample), reps = 20000, total_len = slen * reps;
    std::vector<unsigned char> buf(total_len);
    for (int r = 0, w = 0; r < reps; r++) for (int j = 0; j < slen; j++) buf[w++] = (unsigned char)sample[j];
    std::vector<Tok*> toks;
    toks.reserve(400000);
    int pos = 0;
    while (pos < total_len) {
        int c = buf[pos];
        if (c == 32 || c == 10 || c == 9 || c == 13) { pos++; continue; }
        int start = pos;
        if (c >= 48 && c <= 57) { while (pos < total_len && buf[pos] >= 48 && buf[pos] <= 57) pos++; toks.push_back(new Tok{2, start, pos}); }
        else if (is_alnum(c)) { while (pos < total_len && is_alnum(buf[pos])) pos++; toks.push_back(new Tok{1, start, pos}); }
        else { pos++; toks.push_back(new Tok{3, start, pos}); }
    }
    int count = (int)toks.size();
    for (auto *t : toks) delete t;
    std::printf("%d\\n", count);
}
""")
        go_b = _compile_go(tmp, "lex1mb", """package main
import "fmt"
type Tok struct { kind, start, end int32 }
func isAlnum(c byte) bool { return (c >= 97 && c <= 122) || (c >= 48 && c <= 57) || c == 95 }
func main() {
    sample := "forge main() -> int { let ~x = 21 + 21; give x }\\n"
    slen := len(sample)
    reps := 20000
    total := slen * reps
    buf := make([]byte, total)
    for r := 0; r < reps; r++ { copy(buf[r*slen:], sample) }
    toks := make([]*Tok, 0, 400000)
    pos := 0
    for pos < total {
        c := buf[pos]
        if c == 32 || c == 10 || c == 9 || c == 13 { pos++; continue }
        start := pos
        if c >= 48 && c <= 57 {
            for pos < total && buf[pos] >= 48 && buf[pos] <= 57 { pos++ }
            toks = append(toks, &Tok{2, int32(start), int32(pos)})
        } else if isAlnum(c) {
            for pos < total && isAlnum(buf[pos]) { pos++ }
            toks = append(toks, &Tok{1, int32(start), int32(pos)})
        } else {
            pos++
            toks = append(toks, &Tok{3, int32(start), int32(pos)})
        }
    }
    fmt.Println(len(toks))
}
""")
        nim_b = _compile_nim(tmp, "lex1mb", """
type Tok = ref object
  kind, start, stop: int32
proc isAlnum(c: uint8): bool {.inline.} =
  (c >= 97 and c <= 122) or (c >= 48 and c <= 57) or c == 95
let sample = "forge main() -> int { let ~x = 21 + 21; give x }\\n"
let slen = sample.len
let reps = 20000
let total = slen * reps
var buf = newSeq[uint8](total)
var w = 0
for r in 0 ..< reps:
  for j in 0 ..< slen:
    buf[w] = uint8(sample[j])
    inc w
var toks = newSeqOfCap[Tok](400000)
var pos = 0
while pos < total:
  let c = buf[pos]
  if c == 32 or c == 10 or c == 9 or c == 13:
    inc pos
    continue
  let st = int32(pos)
  if c >= 48 and c <= 57:
    while pos < total and buf[pos] >= 48 and buf[pos] <= 57: inc pos
    toks.add(Tok(kind: 2, start: st, stop: int32(pos)))
  elif isAlnum(c):
    while pos < total and isAlnum(buf[pos]): inc pos
    toks.add(Tok(kind: 1, start: st, stop: int32(pos)))
  else:
    inc pos
    toks.add(Tok(kind: 3, start: st, stop: int32(pos)))
echo toks.len
""")
        results["selfhost_lexer_1mb"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["selfhost_lexer_1mb"]["go_1_19"] = run_timed([go_b], runs=5, expected_stdout=exp)
        if HAS_NIM:
            results["selfhost_lexer_1mb"]["nim_1_6_release"] = run_timed([nim_b], runs=5, expected_stdout=exp)

        # 09. collatz_100k == 10753840
        exp = results["collatz_100k"]["expected"]
        cpp_b = _compile_cpp(tmp, "collatz", """
#include <cstdio>
int collatz_len(int n) {
    if (n <= 1) return 0;
    if ((n & 1) == 0) return 1 + collatz_len(n >> 1);
    return 1 + collatz_len(n * 3 + 1);
}
int main() {
    int total = 0;
    for (int i = 1; i <= 100000; i++) total += collatz_len(i);
    std::printf("%d\\n", total);
}
""")
        go_b = _compile_go(tmp, "collatz", """package main
import "fmt"
func collatzLen(n int32) int32 {
    if n <= 1 { return 0 }
    if (n & 1) == 0 { return 1 + collatzLen(n >> 1) }
    return 1 + collatzLen(n*3 + 1)
}
func main() {
    var total int32 = 0
    for i := int32(1); i <= 100000; i++ { total += collatzLen(i) }
    fmt.Println(total)
}
""")
        nim_b = _compile_nim(tmp, "collatz", """
proc collatzLen(n: int32): int32 =
  if n <= 1: return 0
  if (n and 1) == 0: return 1 + collatzLen(n shr 1)
  return 1 + collatzLen(n * 3 + 1)
var total: int32 = 0
for i in 1'i32 .. 100000'i32:
  total += collatzLen(i)
echo total
""")
        results["collatz_100k"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["collatz_100k"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["collatz_100k"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 10. stage3_selfhost_compile — compiler frontend -> IR/ASM/build speed
        p_cpp = os.path.join(tmp, "comp_prog.cpp")
        p_cpp_s = os.path.join(tmp, "comp_prog.s")
        with open(p_cpp, "w") as f:
            f.write(
                "#include <cstdio>\n"
                "long fib(long n){return n<=1?n:fib(n-1)+fib(n-2);}\n"
                "long gcd(long a,long b){while(b!=0){long t=a%b;a=b;b=t;}return a;}\n"
                "int main(){std::printf(\"%ld\\n%ld\\n\",fib(30),gcd(1071,462));}\n"
            )
        go_d = os.path.join(tmp, "go_comp_prog")
        os.makedirs(go_d, exist_ok=True)
        p_go = os.path.join(go_d, "main.go")
        p_go_o = os.path.join(tmp, "go_comp_out")
        with open(p_go, "w") as f:
            f.write(
                "package main\nimport \"fmt\"\n"
                "func fib(n int64) int64 { if n<=1 { return n }; return fib(n-1)+fib(n-2) }\n"
                "func gcd(a, b int64) int64 { for b!=0 { a, b = b, a%b }; return a }\n"
                "func main() { fmt.Println(fib(30)); fmt.Println(gcd(1071, 462)) }\n"
            )
        p_nim = os.path.join(tmp, "comp_prog.nim")
        p_nim_c = os.path.join(tmp, "nimcache_comp")
        with open(p_nim, "w") as f:
            f.write(
                "proc fib(n: int64): int64 = (if n <= 1: n else: fib(n-1)+fib(n-2))\n"
                "proc gcd(a0, b0: int64): int64 =\n"
                "  var a = a0; var b = b0\n"
                "  while b != 0: (let t = a mod b; a = b; b = t)\n"
                "  a\n"
                "echo fib(30); echo gcd(1071, 462)\n"
            )
        results["stage3_selfhost_compile"]["cpp_gpp12_O3"] = run_timed(["g++", "-O3", "-S", p_cpp, "-o", p_cpp_s], runs=7)
        results["stage3_selfhost_compile"]["go_1_19"] = run_timed(["go", "build", "-a", "-o", p_go_o, p_go], runs=3)
        if HAS_NIM:
            results["stage3_selfhost_compile"]["nim_1_6_release"] = run_timed(
            ["nim", "c", "--compileOnly", "--hints:off", "--warnings:off", f"--nimcache:{p_nim_c}", p_nim], runs=5
        )

        # 11. tribonacci_26 == 2555757
        exp = results["tribonacci_26"]["expected"]
        cpp_b = _compile_cpp(tmp, "trib26", """
#include <cstdio>
int trib(int n) { if (n <= 0) return 0; if (n <= 2) return 1; return trib(n-1) + trib(n-2) + trib(n-3); }
int main() { std::printf("%d\\n", trib(26)); }
""")
        go_b = _compile_go(tmp, "trib26", """package main
import "fmt"
func trib(n int32) int32 {
    if n <= 0 { return 0 }
    if n <= 2 { return 1 }
    return trib(n-1) + trib(n-2) + trib(n-3)
}
func main() { fmt.Println(trib(26)) }
""")
        nim_b = _compile_nim(tmp, "trib26", """
proc trib(n: int32): int32 =
  if n <= 0: return 0
  if n <= 2: return 1
  return trib(n - 1) + trib(n - 2) + trib(n - 3)
echo trib(26)
""")
        results["tribonacci_26"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["tribonacci_26"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["tribonacci_26"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 12. zone_tree_2m == 1427723612
        exp = results["zone_tree_2m"]["expected"]
        cpp_b = _compile_cpp(tmp, "tree2m", """
#include <cstdio>
#include <cstdint>
#include <vector>
struct Node { int32_t val; int32_t l, r; };
int32_t build_tree(std::vector<Node> &arena, int depth, int32_t val) {
    int32_t idx = int32_t(arena.size());
    arena.push_back(Node{val, -1, -1});
    if (depth == 0) return idx;
    int32_t l = build_tree(arena, depth - 1, int32_t(uint32_t(val) * 2u + 1u));
    int32_t r = build_tree(arena, depth - 1, int32_t(uint32_t(val) * 2u + 2u));
    arena[idx].l = l;
    arena[idx].r = r;
    arena[idx].val = int32_t(uint32_t(val) + uint32_t(arena[l].val) + uint32_t(arena[r].val));
    return idx;
}
int main() {
    uint32_t acc = 0;
    for (int i = 0; i < 10; i++) {
        std::vector<Node> arena;
        arena.reserve(262144);
        int32_t root = build_tree(arena, 17, 1);
        acc += uint32_t(arena[root].val);
    }
    std::printf("%d\\n", int32_t(acc));
}
""")
        go_b = _compile_go(tmp, "tree2m", """package main
import "fmt"
type Node struct { val, l, r int32 }
type Arena struct { buf []Node; pos int32 }
func buildTree(a *Arena, depth int, val int32) int32 {
    idx := a.pos
    a.pos++
    a.buf[idx] = Node{val: val, l: -1, r: -1}
    if depth == 0 { return idx }
    l := buildTree(a, depth-1, val*2+1)
    r := buildTree(a, depth-1, val*2+2)
    a.buf[idx].l = l
    a.buf[idx].r = r
    a.buf[idx].val = val + a.buf[l].val + a.buf[r].val
    return idx
}
func main() {
    var acc int32 = 0
    for i := 0; i < 10; i++ {
        a := Arena{buf: make([]Node, 262144)}
        root := buildTree(&a, 17, 1)
        acc += a.buf[root].val
    }
    fmt.Println(acc)
}
""")
        nim_b = _compile_nim(tmp, "tree2m", """
type Node = ref object
  val: uint32
  l, r: Node
proc buildTree(depth: int, val: uint32): Node =
  if depth == 0: return Node(val: val)
  let l = buildTree(depth - 1, val * 2'u32 + 1'u32)
  let r = buildTree(depth - 1, val * 2'u32 + 2'u32)
  Node(val: val + l.val + r.val, l: l, r: r)
var acc: uint32 = 0
for i in 0 ..< 10:
  acc += buildTree(17, 1'u32).val
echo cast[int32](acc)
""")
        results["zone_tree_2m"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=5, expected_stdout=exp)
        results["zone_tree_2m"]["go_1_19"] = run_timed([go_b], runs=5, expected_stdout=exp)
        if HAS_NIM:
            results["zone_tree_2m"]["nim_1_6_release"] = run_timed([nim_b], runs=3, expected_stdout=exp)

        # 13. matmul_256_simd == 377487360.000000
        exp = results["matmul_256_simd"]["expected"]
        cpp_b = _compile_cpp(tmp, "mm256", """
#include <cstdio>
#include <vector>
int main() {
    const int n = 256;
    std::vector<double> a(n * n), bt(n * n);
    for (int i = 0; i < n * n; i++) { a[i] = double((i & 7) + 1); bt[i] = double(((i * 3) & 7) + 1); }
    double checksum = 0.0;
    for (int r = 0; r < n; r++) {
        int ro = r * n;
        for (int c = 0; c < n; c++) {
            int co = c * n;
            double acc = 0.0;
            for (int k = 0; k < n; k++) acc += a[ro + k] * bt[co + k];
            checksum += acc;
        }
    }
    std::printf("%.6f\\n", checksum);
}
""", fast_math=True)
        go_b = _compile_go(tmp, "mm256", """package main
import "fmt"
func main() {
    const n = 256
    a := make([]float64, n*n)
    bt := make([]float64, n*n)
    for i := 0; i < n*n; i++ { a[i] = float64((i&7)+1); bt[i] = float64(((i*3)&7)+1) }
    checksum := 0.0
    for r := 0; r < n; r++ {
        ro := r * n
        for c := 0; c < n; c++ {
            co := c * n
            acc := 0.0
            for k := 0; k < n; k++ { acc += a[ro+k] * bt[co+k] }
            checksum += acc
        }
    }
    fmt.Printf("%.6f\\n", checksum)
}
""")
        nim_b = _compile_nim(tmp, "mm256", """
import strformat
const n = 256
var a = newSeq[float64](n * n)
var bt = newSeq[float64](n * n)
for i in 0 ..< n * n:
  a[i] = float64((i and 7) + 1)
  bt[i] = float64(((i * 3) and 7) + 1)
var checksum = 0.0
for r in 0 ..< n:
  let ro = r * n
  for c in 0 ..< n:
    let co = c * n
    var acc = 0.0
    for k in 0 ..< n:
      acc += a[ro + k] * bt[co + k]
    checksum += acc
echo fmt"{checksum:.6f}"
""")
        results["matmul_256_simd"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["matmul_256_simd"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["matmul_256_simd"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

        # 14. conv1d_2m_simd == 170000000.000000
        exp = results["conv1d_2m_simd"]["expected"]
        cpp_b = _compile_cpp(tmp, "conv1d", """
#include <cstdio>
#include <vector>
int main() {
    volatile int vn = 2000000;
    int n = vn;
    std::vector<double> sig(n + 4);
    double k0 = 1.0, k1 = 2.0, k2 = 3.0, k3 = 4.0;
    for (int i = 0; i < n + 4; i++) sig[i] = double((i & 15) + 1);
    double acc = 0.0;
    for (int k = 0; k < n; k++) {
        acc += sig[k] * k0 + sig[k + 1] * k1 + sig[k + 2] * k2 + sig[k + 3] * k3;
    }
    std::printf("%.6f\\n", acc);
}
""", fast_math=True)
        go_b = _compile_go(tmp, "conv1d", """package main
import "fmt"
var vn = 2000000
func main() {
    n := vn
    sig := make([]float64, n+4)
    ker := [4]float64{1.0, 2.0, 3.0, 4.0}
    for i := 0; i < n+4; i++ { sig[i] = float64((i&15)+1) }
    acc := 0.0
    for k := 0; k < n; k++ {
        acc += sig[k]*ker[0] + sig[k+1]*ker[1] + sig[k+2]*ker[2] + sig[k+3]*ker[3]
    }
    fmt.Printf("%.6f\\n", acc)
}
""")
        nim_b = _compile_nim(tmp, "conv1d", """
import strformat
var vn {.volatile.} = 2000000
let n = vn
var sig = newSeq[float64](n + 4)
let ker = [1.0, 2.0, 3.0, 4.0]
for i in 0 ..< n + 4:
  sig[i] = float64((i and 15) + 1)
var acc = 0.0
for k in 0 ..< n:
  acc += sig[k]*ker[0] + sig[k+1]*ker[1] + sig[k+2]*ker[2] + sig[k+3]*ker[3]
echo fmt"{acc:.6f}"
""")
        results["conv1d_2m_simd"]["cpp_gpp12_O3"] = run_timed([cpp_b], runs=7, expected_stdout=exp)
        results["conv1d_2m_simd"]["go_1_19"] = run_timed([go_b], runs=7, expected_stdout=exp)
        if HAS_NIM:
            results["conv1d_2m_simd"]["nim_1_6_release"] = run_timed([nim_b], runs=7, expected_stdout=exp)

    # Record challenger toolchain versions
    from zig_d_challengers import _find_zig, run_zig_d_challengers
    sys_info = results.setdefault("system", {})
    sys_info["gpp"] = subprocess.check_output(["g++", "--version"], text=True).splitlines()[0].strip()
    sys_info["go"] = subprocess.check_output(["go", "version"], text=True).strip()
    sys_info["nim"] = subprocess.check_output(["nim", "--version"], text=True).splitlines()[0].strip() if HAS_NIM else "not installed"
    try:
        zig_bin = _find_zig()
        has_zig = True
    except FileNotFoundError:
        zig_bin = None
        has_zig = False
    has_ldc2 = bool(shutil.which("ldc2"))
    sys_info["zig"] = f"zig {subprocess.check_output([zig_bin, 'version'], text=True).strip()}" if has_zig else "not installed"
    sys_info["ldc2"] = subprocess.check_output(["ldc2", "--version"], text=True).splitlines()[0].strip() if has_ldc2 else "not installed"

    # Run Zig 0.13 (-OReleaseFast) and D (ldc2 1.30 -O3 -release) across all 14 domains
    if has_zig or has_ldc2:
        run_zig_d_challengers(results, run_timed)
