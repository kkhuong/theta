"""Helpers of scripts/bench.sh (run with snake): fingerprints, the summary and the comparison.

    snake bench_util.py fp-json FILE [--report]   sha256 (16 hex) of a JSON output with timing fields removed
    snake bench_util.py fp-last-json FILE         the same for the last line of FILE (a program's JSON line)
    snake bench_util.py now                       wall clock in seconds (macOS date has no %N)
    snake bench_util.py summarize OUT_DIR         OUT_DIR/runs.tsv -> summary.tsv + summary.md
    snake bench_util.py compare [--tol] BASE_DIR NEW_DIR
                                                  regressions: time > 3 %, memory > 2 %, and answers: any
                                                  fingerprint change (exact mode, the default: refactor moves),
                                                  or (--tol) the answers of raw/ compared number by number
                                                  within ARCHITECTURE.md principle 8's bars (speed changes)

runs.tsv columns: case rep proc wall_s cpu_s rss_bytes footprint_bytes rss_max_bytes fingerprint
proc 0 is the case's measurement (a single process, or the round of a concurrent case: round wall, summed
CPU, summed RSS, largest RSS, the common fingerprint or MISMATCH); procs 1..N are a round's processes.
"""
import hashlib
import json
import math
import os
import re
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
# Absolute floors: a relative change below these is measurement noise on tiny cases
# (e.g. a 4 MB river at +2.4 % RSS = +0.1 MB flagged the 2026-12-20 nightly).
TIME_FLOOR_S = 0.02
MEM_FLOOR_MB = 1.0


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
    with open(path, encoding="utf-8") as f:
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
    open(f"{out}/summary.tsv", "w", encoding="utf-8").write("\n".join(lines) + "\n")
    open(f"{out}/summary.md", "w", encoding="utf-8").write("\n".join(md) + "\n")
    print("\n".join(md))


def read_summary(d):
    s = {}
    with open(f"{d}/summary.tsv", encoding="utf-8") as f:
        next(f)
        for line in f:
            p = line.rstrip("\n").split("\t")
            s[p[0]] = {"wall": float(p[2]), "cpu": float(p[3]), "rss": float(p[4]), "fp": p[7], "stable": p[8]}
    return s


def compare(base, new, tol=False, warn_perf=False):
    """Flags (exit 1): changed answers, missing cases, unstable repeats; with warn_perf, time and memory are only
    warnings (printed as WARN-TIME / WARN-MEMORY, counted separately, never the exit status)."""
    a, b = read_summary(base), read_summary(new)
    flags = 0
    warns = 0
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
        warn = []
        if dt > TIME_TOL and y["wall"] - x["wall"] >= TIME_FLOOR_S:
            (warn if warn_perf else bad).append("WARN-TIME" if warn_perf else "TIME")
        if dm > MEM_TOL and y["rss"] - x["rss"] >= MEM_FLOOR_MB:
            (warn if warn_perf else bad).append("WARN-MEMORY" if warn_perf else "MEMORY")
        note = ""
        if c in NONDET:
            pass
        elif tol:
            d = answers(base, new, c)
            if d is None:
                if x["fp"] != y["fp"]:
                    bad.append("FINGERPRINT")
                    note = "(no raw outputs: fingerprints compared)"
            else:
                note = d.text()
                if d.bad:
                    bad.append("ANSWER")
                    note = d.bad
        elif x["fp"] != y["fp"]:
            bad.append("FINGERPRINT")
        if c not in NONDET and y["stable"] == "NO":
            bad.append("UNSTABLE")
        flags += bool(bad)
        warns += bool(warn)
        print(f"{c:14} {x['wall']:10.3f} {y['wall']:10.3f} {dt*100:+7.1f}% {x['rss']:9.1f} {y['rss']:9.1f} {dm*100:+7.1f}%  {' '.join(bad + warn) or 'ok'}{'  ' + note if note else ''}")
    what = "answers outside principle 8's bars (raw outputs, number by number)" if tol else "any fingerprint change"
    if warn_perf:
        print(f"\n{flags} case(s) FAILED ({what}; mc6 answers not compared)")
        print(f"{warns} case(s) WARNING: speed (time > {TIME_TOL*100:.0f} %) or memory (> {MEM_TOL*100:.0f} %) worse; recorded, not a failure")
    else:
        print(f"\n{flags} case(s) flagged (time > {TIME_TOL*100:.0f} %, memory > {MEM_TOL*100:.0f} %, {what}; mc6 answers not compared)")
    return 1 if flags else 0


# ------------------------------------------------------------------ tolerance mode (principle 8)
# Bars of ARCHITECTURE.md principle 8 (the owner, 2026-12-16), per kind of answer:
#   preflop / ICM EVs: 1e-9 relative (exploitability, a difference of EVs: 1e-9 of the result's EVs); DE-ICM / MTT end equities: 1e-12 of the prize pool;
#   strategy frequencies: 1e-6; FGS end equities: 4 decimals (5e-5 in prize units); postflop:
#   exploitability no worse (1e-9 relative slack), strategies and hand EVs within convergence noise
#   (POSTFLOP_STRAT / POSTFLOP_EV below); range texts: one unit of their last printed digit.
EV_REL = 1e-9
STRAT_ABS = 1e-6
ICM_POOL = 1e-12
FGS_ABS = 5e-5
POSTFLOP_STRAT = 1e-3
POSTFLOP_EV = 1e-3          # relative to the hand's |EV| (floor 1)
TABLES_REL = 1e-12          # the table checksums: the same data
STRAT_KEYS = ("frequency", "strategy", "freq", "weight", "reached", "share", "probability")
NUM = re.compile(r"-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?")


class Diff:
    """Largest error per kind of number, and the first number outside its bar."""

    def __init__(self):
        self.worst = {}
        self.bad = None

    def num(self, kind, err, bar, where):
        if err > self.worst.get(kind, (-1.0, 0))[0]:
            self.worst[kind] = (err, bar)
        if err > bar and self.bad is None:
            self.bad = f"{where}: {kind} error {err:.3g} > {bar:.3g}"

    def fail(self, where):
        if self.bad is None:
            self.bad = where

    def text(self):
        parts = [f"{k} {e:.2g}" for k, (e, _) in sorted(self.worst.items()) if e > 0]
        return ", ".join(parts) if parts else "identical"


def rel(a, b):
    m = max(abs(a), abs(b))
    return abs(a - b) / m if m > 0 else 0.0


def text_numbers(a, b, d, where):
    """Two texts with numbers in them (range texts): equal outside the numbers, each number within one unit of
    its last printed digit."""
    if a == b:
        return
    sa, sb = NUM.split(a), NUM.split(b)
    na, nb = NUM.findall(a), NUM.findall(b)
    if sa != sb or len(na) != len(nb):
        d.fail(f"{where}: text differs ({a[:60]!r} vs {b[:60]!r})")
        return
    for x, y in zip(na, nb):
        decimals = max(len(x.split(".")[1]) if "." in x and "e" not in x.lower() else 0,
                       len(y.split(".")[1]) if "." in y and "e" not in y.lower() else 0)
        d.num("printed digit", abs(float(x) - float(y)), 10.0 ** -decimals * 1.0000001, where)


def ev_scale(v):
    """The size of a result's EVs (its `start_equity` / `ev` lists): the scale of quantities that are
    differences of EVs (exploitability), which are judged against the EVs, not against themselves."""
    if not isinstance(v, dict):
        return 0.0
    nums = [abs(x) for k in ("start_equity", "ev") for x in (v.get(k) or []) if isinstance(x, (int, float))]
    return max(nums, default=0.0)


def json_numbers(a, b, d, where="", key="", scale=None):
    if scale is None:
        scale = ev_scale(a)
    if isinstance(a, dict) and isinstance(b, dict):
        if set(a) != set(b):
            d.fail(f"{where}: keys differ {sorted(set(a) ^ set(b))[:5]}")
            return
        for k in a:
            json_numbers(a[k], b[k], d, f"{where}.{k}", k, scale)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            d.fail(f"{where}: lengths {len(a)} vs {len(b)}")
            return
        for i, (x, y) in enumerate(zip(a, b)):
            json_numbers(x, y, d, f"{where}[{i}]", key, scale)
    elif isinstance(a, bool) or isinstance(b, bool) or a is None or b is None:
        if a != b:
            d.fail(f"{where}: {a!r} vs {b!r}")
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if any(s in key.lower() for s in STRAT_KEYS):
            d.num("strategy", abs(a - b), STRAT_ABS, where)
        elif "exploitab" in key.lower() and scale > 0:
            d.num("exploitability (of the EVs)", abs(a - b) / scale, EV_REL, where)
        else:
            d.num("EV rel", rel(a, b), EV_REL, where)
    elif isinstance(a, str) and isinstance(b, str):
        text_numbers(a, b, d, where)
    elif a != b:
        d.fail(f"{where}: {a!r} vs {b!r}")


def read_json(path, last_line=False):
    text = open(path, encoding="utf-8").read()
    if last_line:
        text = [l for l in text.splitlines() if l.strip()][-1]
    return strip(json.loads(text))


def checksum(path):
    m = re.search(r"checksum (\S+)", open(path, encoding="utf-8").read())
    return float(m.group(1)) if m else None


def read_dump(path):
    """fgs_bench's FGS_BENCH_DUMP file: `pool P` then one end equity per line."""
    pool, values = None, []
    for line in open(path, encoding="utf-8"):
        if line.startswith("pool "):
            pool = float(line.split()[1])
        elif line.strip():
            values.append(float(line))
    return pool, values


def postflop_fp(a_path, b_path, d):
    """pf_perf's fingerprint file: `spot .. iterations N exploitability X ev ..`, `root_strategy ..`, `hand_evP ..`."""
    la, lb = open(a_path, encoding="utf-8").read().splitlines(), open(b_path, encoding="utf-8").read().splitlines()
    if len(la) != len(lb):
        d.fail(f"fingerprint lines {len(la)} vs {len(lb)}")
        return
    for x, y in zip(la, lb):
        tx, ty = x.split(), y.split()
        if not tx or tx[0] != ty[0] or len(tx) != len(ty):
            d.fail(f"line {tx[:1]} differs in shape")
            return
        if tx[0] == "spot":
            fx, fy = dict(zip(tx[0::2], tx[1::2])), dict(zip(ty[0::2], ty[1::2]))
            ex, ey = float(fx["exploitability"]), float(fy["exploitability"])
            d.num("exploitability worse (rel)", max(0.0, (ey - ex) / max(abs(ex), 1e-300)), 1e-9, "exploitability")
            for i, (u, v) in enumerate(zip(tx, ty)):
                if NUM.fullmatch(u) and tx[i - 1] not in ("exploitability", "iterations"):
                    d.num("EV rel", rel(float(u), float(v)), POSTFLOP_EV, tx[0])
        elif tx[0] == "root_strategy":
            for u, v in zip(tx[1:], ty[1:]):
                d.num("strategy", abs(float(u) - float(v)), POSTFLOP_STRAT, "root_strategy")
        else:
            for u, v in zip(tx[1:], ty[1:]):
                u, v = float(u), float(v)
                d.num("hand EV rel", abs(u - v) / max(1.0, abs(u)), POSTFLOP_EV, tx[0])


def answers(base, new, case):
    """Compare one case's answers in BASE/raw and NEW/raw within the bars. Returns a Diff, or None when the raw
    outputs needed are missing (then the fingerprints decide)."""
    ra, rb = f"{base}/raw", f"{new}/raw"
    one = f"{case}.1"
    if case.startswith("conc_"):
        one = f"{case}.1.1"
    sub = {"conc_turn4": "turn", "conc_fgs4": "fgs_ft9_2", "conc_nash6_4": "nash6"}.get(case, case)
    d = Diff()
    pa, pb = f"{ra}/{one}", f"{rb}/{one}"
    try:
        if sub in ("k72r", "turn", "river", "river2k"):
            postflop_fp(pa + ".fp", pb + ".fp", d)
        elif sub in ("nash6", "mc6_det", "play100"):
            json_numbers(read_json(pa + ".out"), read_json(pb + ".out"), d)
        elif sub in ("save", "play_turn", "play_river"):
            json_numbers(read_json(pa + ".out", True), read_json(pb + ".out", True), d)
        elif sub == "report":
            ja, jb = json.load(open(pa + ".out", encoding="utf-8")), json.load(open(pb + ".out", encoding="utf-8"))
            ja, jb = ja.get("result", ja), jb.get("result", jb)
            json_numbers(strip(ja.get("overall")), strip(jb.get("overall")), d, "overall")
        elif sub.startswith(("fgs_", "mtt")):
            if os.path.exists(pa + ".dump") and os.path.exists(pb + ".dump"):
                (pool, xa), (_, xb) = read_dump(pa + ".dump"), read_dump(pb + ".dump")
                if len(xa) != len(xb):
                    d.fail(f"end equities {len(xa)} vs {len(xb)}")
                elif sub.startswith("mtt"):
                    for u, v in zip(xa, xb):
                        d.num("of prize pool", abs(u - v) / pool, ICM_POOL, "end equity")
                else:
                    for u, v in zip(xa, xb):
                        d.num("FGS abs", abs(u - v), FGS_ABS, "end equity")
            else:
                ca, cb = checksum(pa + ".out"), checksum(pb + ".out")
                if ca is None or cb is None:
                    return None
                d.num("checksum rel", rel(ca, cb), EV_REL, "checksum (no dump: the 1e-9 bar on the sum)")
        elif sub.startswith("tables"):
            ca, cb = checksum(pa + ".out"), checksum(pb + ".out")
            if ca is None or cb is None:
                return None
            d.num("checksum rel", rel(ca, cb), TABLES_REL, "tables")
        else:
            return None
    except (OSError, ValueError, KeyError) as e:
        if isinstance(e, OSError):
            return None
        d.fail(f"unreadable output: {e}")
    return d


def main():
    cmd = sys.argv[1]
    if cmd == "fp-json":
        v = json.load(open(sys.argv[2], encoding="utf-8"))
        if "--report" in sys.argv:
            v = v.get("result", v)
            v = {"flops": len(v.get("flops", v.get("rows", []))), "overall": v.get("overall")}
        print(digest(v))
    elif cmd == "fp-last-json":
        lines = [l for l in open(sys.argv[2], encoding="utf-8").read().splitlines() if l.strip()]
        print(digest(json.loads(lines[-1])))
    elif cmd == "now":
        print(f"{time.time():.3f}")
    elif cmd == "summarize":
        summarize(sys.argv[2])
    elif cmd == "compare":
        args = [a for a in sys.argv[2:] if a not in ("--tol", "--warn-perf")]
        sys.exit(compare(args[0], args[1], tol="--tol" in sys.argv, warn_perf="--warn-perf" in sys.argv))
    else:
        sys.exit(f"unknown command {cmd}")


# Windows: Python writes cp1252 and "\r\n" to a pipe, and bash keeps the "\r" in what it reads (a fingerprint).
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
main()
