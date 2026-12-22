"""Medians of run.sh's runs.tsv (results/gpu_wgpu_fixes_2026-12-20): `snake summarize.py raw/runs.tsv > summary.md`."""
import json
import statistics
import sys
from collections import defaultdict

rows = defaultdict(list)
mem = {}
order = []
for i, line in enumerate(open(sys.argv[1])):
    if i == 0:
        continue
    pas, case, rep, var, rss, fp, res = line.rstrip("\n").split("\t", 6)
    r = json.loads(res)
    if case not in order:
        order.append(case)
    if pas == "time":
        rows[(case, var)].append(r)
    else:
        mem[(case, var)] = (int(rss or 0), int(fp or 0), r)


def med(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def f(x, d=4):
    return "-" if x is None else f"{x:.{d}f}"


def m(c, v, k):
    rs = rows.get((c, v)) or []
    return med([r.get(k) for r in rs if not r.get("error")])


VARS = ["cpu", "metal_sub", "metal_bf", "base", "copies", "safe", "new"]
print("## Speed: ms per iteration (medians; first iteration excluded on the GPU paths)\n")
print("| case | " + " | ".join(VARS) + " | new / base | new / safe (unchecked gain) | safe / copies (IEEE math cost) | new / best Metal |")
print("|---|" + "---|" * (len(VARS) + 4))
for c in order:
    x = {v: m(c, v, "ms_per_iter") for v in VARS}
    best = min([x[v] for v in ("metal_sub", "metal_bf") if x[v]], default=None)
    r = lambda a, b: f(x[a] / x[b], 3) if x.get(a) and x.get(b) else "-"
    rb = f(x["new"] / best, 2) if best and x["new"] else "-"
    print(f"| {c} | " + " | ".join(f(x[v]) for v in VARS) + f" | {r('new', 'base')} | {r('new', 'safe')} | {r('safe', 'copies')} | {rb} |")

print("\n## Sync and memory (sync: median of 5 per run, then of the repeats; memory: the single-build pass)\n")
print("| case | variant | sync ms | finish ms | cold build ms | GPU KB | peak RSS MB | peak footprint MB |")
print("|---|---|---|---|---|---|---|---|")
for c in order:
    for v in ["metal_sub", "metal_bf", "base", "copies", "new"]:
        if (c, v) not in mem:
            continue
        rss, fp, rr = mem[(c, v)]
        print(f"| {c} | {v} | {f(m(c, v, 'sync_ms'), 3)} | {f(m(c, v, 'finish_ms'), 1)} | {f(m(c, v, 'build_cold_ms'), 1)} | {rr.get('gpu_kb', '-')} | {rss / 1048576:.0f} | {fp / 1048576:.0f} |")

print("\n## Accuracy: mean exploitability (% pot) and OOP EV after the same iterations (last repeat)\n")
print("| case | " + " | ".join(f"{v} gain" for v in VARS) + " | " + " | ".join(f"{v} EV" for v in ["cpu", "base", "copies", "safe", "new"]) + " |")
print("|---|" + "---|" * (len(VARS) + 5))
for c in order:
    def last(v, k, d):
        rs = rows.get((c, v)) or []
        return f(rs[-1].get(k), d) if rs and not rs[-1].get("error") else "-"
    print(f"| {c} | " + " | ".join(last(v, "gain_pct", 5) for v in VARS) + " | " + " | ".join(last(v, "ev_oop", 3) for v in ["cpu", "base", "copies", "safe", "new"]) + " |")
