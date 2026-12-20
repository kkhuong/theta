"""Medians of run.sh's runs.tsv (results/gpu_wgpu_vs_metal_2026-12-20): `snake summarize.py raw/runs.tsv > summary.md`."""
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


VARS = ["cpu", "metal_sub", "metal_bf", "wgpu", "wgpu_safe", "wgpu_unchk", "wgpu_safe_unchk"]
print("## Speed: ms per iteration (median of the repeats; first iteration excluded on the GPU paths)\n")
print("| case | " + " | ".join(VARS) + " | wgpu / best Metal | wgpu_safe / best Metal |")
print("|---|" + "---|" * (len(VARS) + 2))
for c in order:
    m = {}
    errs = {}
    for v in VARS:
        rs = rows.get((c, v))
        if not rs:
            continue
        if rs[0].get("error"):
            errs[v] = rs[0]["error"]
            m[v] = None
        else:
            m[v] = med([r["ms_per_iter"] for r in rs])
    best = min([m[v] for v in ("metal_sub", "metal_bf") if m.get(v) is not None], default=None)
    cells = []
    for v in VARS:
        if v not in m:
            cells.append("")
        elif m[v] is None:
            cells.append("refused")
        else:
            cells.append(f(m[v]))
    ratio = lambda v: f(m[v] / best, 2) if best and m.get(v) else "-"
    print(f"| {c} | " + " | ".join(cells) + f" | {ratio('wgpu')} | {ratio('wgpu_safe')} |")
    for v, e in errs.items():
        print(f"|  ↳ {v} refused: {e} |" + " |" * (len(VARS) + 2))

print("\n## Accuracy: mean exploitability (% pot) and OOP EV after the same iterations (last repeat)\n")
print("| case | CPU gain | metal_sub | metal_bf | wgpu (fast math) | wgpu_safe | CPU EV OOP | metal_sub | metal_bf | wgpu | wgpu_safe |")
print("|---|---|---|---|---|---|---|---|---|---|---|")
for c in order:
    g = {}
    for v in ["cpu", "metal_sub", "metal_bf", "wgpu", "wgpu_safe"]:
        rs = rows.get((c, v))
        g[v] = rs[-1] if rs and not rs[-1].get("error") else None
    gc = lambda v, k, d: f(g[v][k], d) if g[v] else "-"
    print(
        f"| {c} | "
        + " | ".join(gc(v, "gain_pct", 5) for v in ["cpu", "metal_sub", "metal_bf", "wgpu", "wgpu_safe"])
        + " | "
        + " | ".join(gc(v, "ev_oop", 3) for v in ["cpu", "metal_sub", "metal_bf", "wgpu", "wgpu_safe"])
        + " |"
    )

print("\n## Setup, sync and memory (medians; memory from the single-build pass)\n")
print("| case | path | cold build ms | warm build ms | 1st iter ms | sync ms | finish ms | GPU KB | peak RSS MB | peak footprint MB |")
print("|---|---|---|---|---|---|---|---|---|---|")
for c in order:
    for v in ["cpu", "metal_sub", "metal_bf", "wgpu", "wgpu_safe"]:
        rs = rows.get((c, v))
        if not rs or rs[0].get("error"):
            continue
        rss, fp, mr = mem.get((c, v), (0, 0, {}))
        print(
            f"| {c} | {v} | {f(med([r['build_cold_ms'] for r in rs]), 1)} | {f(med([r['build_warm_ms'] for r in rs]), 2)} | "
            f"{f(med([r['first_iter_ms'] for r in rs]), 2)} | {f(med([r['sync_ms'] for r in rs]), 3)} | "
            f"{f(med([r['finish_ms'] for r in rs]), 2)} | {mr.get('gpu_kb', '-')} | {rss / 2**20:.0f} | {fp / 2**20:.0f} |"
        )
