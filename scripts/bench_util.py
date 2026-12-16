"""Helpers of scripts/bench.sh (run with snake): fingerprints, the summary and the comparison.

    snake bench_util.py fp-json FILE [--report]   sha256 (16 hex) of a JSON output with timing fields removed
    snake bench_util.py fp-last-json FILE         the same for the last line of FILE (a program's JSON line)
    snake bench_util.py now                       wall clock in seconds (macOS date has no %N)
    snake bench_util.py summarize OUT_DIR         OUT_DIR/runs.tsv -> summary.tsv + summary.md
    snake bench_util.py compare BASE_DIR NEW_DIR  regressions: time > 3 %, memory > 2 %, fingerprint changes

runs.tsv columns: case rep proc wall_s cpu_s rss_bytes footprint_bytes rss_max_bytes fingerprint
proc 0 is the case's measurement (a single process, or the round of a concurrent case: round wall, summed
CPU, summed RSS, largest RSS, the common fingerprint or MISMATCH); procs 1..N are a round's processes.
"""
import hashlib
import json
import statistics
import sys
import time

# Keys whose values change from run to run (timings, session ids, thread counts): left out of fingerprints.
SKIP = ("elapsed", "_ms", "seconds", "time", "session", "rate", "speed", "threads", "est_")
SKIP_EXACT = ("build_s", "solve_s", "total_s", "save_s", "load_s", "id", "ms", "created", "updated")
# Cases whose answers are not repeatable (multi-threaded Monte Carlo): fingerprints recorded, not compared.
NONDET = ("mc6",)
TIME_TOL = 0.03
MEM_TOL = 0.02


def strip(v):
    if isinstance(v, dict):
        return {k: strip(x) for k, x in v.items() if k not in SKIP_EXACT and not any(s in k for s in SKIP)}
    if isinstance(v, list):
        return [strip(x) for x in v]
    return v


def digest(v):
    return hashlib.sha256(json.dumps(strip(v), sort_keys=True).encode()).hexdigest()[:16]


def load_rows(path):
    rows = []
    with open(path) as f:
        for line in f:
            p = line.rstrip("\n").split("\t")
            if len(p) < 9 or p[0] == "case":
                continue
            rows.append(p)
    return rows


def summarize(out):
    rows = [r for r in load_rows(f"{out}/runs.tsv") if r[2] == "0"]
    cases = []
    for r in rows:
        if r[0] not in cases:
            cases.append(r[0])
    lines = ["case\tn\twall_s\tcpu_s\trss_mb\tfootprint_mb\trss_max_mb\tfingerprint\tstable"]
    md = ["| case | n | wall s | CPU s | peak RSS MB | footprint MB | fingerprint | stable |", "|---|---|---|---|---|---|---|---|"]
    for c in cases:
        rs = [r for r in rows if r[0] == c]
        med = lambda i: statistics.median(float(r[i]) for r in rs)
        fps = sorted({r[8] for r in rs})
        stable = "yes" if len(fps) == 1 and fps[0] not in ("MISMATCH", "-") else ("n/a" if fps == ["-"] else "NO")
        fp = fps[0] if len(fps) == 1 else ",".join(fps)
        w, u, m, p, mx = med(3), med(4), med(5) / 1e6, med(6) / 1e6, med(7) / 1e6
        lines.append(f"{c}\t{len(rs)}\t{w:.3f}\t{u:.2f}\t{m:.1f}\t{p:.1f}\t{mx:.1f}\t{fp}\t{stable}")
        md.append(f"| {c} | {len(rs)} | {w:.3f} | {u:.2f} | {m:.1f} | {p:.1f} | {fp} | {stable} |")
    open(f"{out}/summary.tsv", "w").write("\n".join(lines) + "\n")
    open(f"{out}/summary.md", "w").write("\n".join(md) + "\n")
    print("\n".join(md))


def read_summary(d):
    s = {}
    with open(f"{d}/summary.tsv") as f:
        next(f)
        for line in f:
            p = line.rstrip("\n").split("\t")
            s[p[0]] = {"wall": float(p[2]), "cpu": float(p[3]), "rss": float(p[4]), "fp": p[7], "stable": p[8]}
    return s


def compare(base, new):
    a, b = read_summary(base), read_summary(new)
    flags = 0
    print(f"{'case':14} {'base wall':>10} {'new wall':>10} {'time':>8} {'base RSS':>9} {'new RSS':>9} {'mem':>8}  verdict")
    for c in list(a) + [c for c in b if c not in a]:
        if c not in a or c not in b:
            print(f"{c:14} only in {'baseline' if c in a else 'new'}  MISSING")
            flags += 1
            continue
        x, y = a[c], b[c]
        dt = y["wall"] / x["wall"] - 1 if x["wall"] > 0 else 0.0
        dm = y["rss"] / x["rss"] - 1 if x["rss"] > 0 else 0.0
        bad = []
        if dt > TIME_TOL:
            bad.append("TIME")
        if dm > MEM_TOL:
            bad.append("MEMORY")
        if c not in NONDET and x["fp"] != y["fp"]:
            bad.append("FINGERPRINT")
        if c not in NONDET and y["stable"] == "NO":
            bad.append("UNSTABLE")
        flags += bool(bad)
        print(f"{c:14} {x['wall']:10.3f} {y['wall']:10.3f} {dt*100:+7.1f}% {x['rss']:9.1f} {y['rss']:9.1f} {dm*100:+7.1f}%  {' '.join(bad) or 'ok'}")
    print(f"\n{flags} case(s) flagged (time > {TIME_TOL*100:.0f} %, memory > {MEM_TOL*100:.0f} %, any fingerprint change; mc6 fingerprints not compared)")
    return 1 if flags else 0


def main():
    cmd = sys.argv[1]
    if cmd == "fp-json":
        v = json.load(open(sys.argv[2]))
        if "--report" in sys.argv:
            v = v.get("result", v)
            v = {"flops": len(v.get("flops", v.get("rows", []))), "overall": v.get("overall")}
        print(digest(v))
    elif cmd == "fp-last-json":
        lines = [l for l in open(sys.argv[2]).read().splitlines() if l.strip()]
        print(digest(json.loads(lines[-1])))
    elif cmd == "now":
        print(f"{time.time():.3f}")
    elif cmd == "summarize":
        summarize(sys.argv[2])
    elif cmd == "compare":
        sys.exit(compare(sys.argv[2], sys.argv[3]))
    else:
        sys.exit(f"unknown command {cmd}")


main()
