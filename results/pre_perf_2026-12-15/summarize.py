"""Medians per (label, benchmark) of bench.sh's runs.tsv: wall, CPU (user + sys), peak RSS.

usage: snake summarize.py runs.tsv [BASE_LABEL]
With BASE_LABEL, a speed-up column compares every other label with it.
"""
import statistics
import sys
from collections import defaultdict

rows = defaultdict(list)
order = []
for line in open(sys.argv[1]):
    f = line.rstrip("\n").split("\t")
    if len(f) < 7 or not f[3]:
        continue
    label, bench = f[0], f[1]
    if bench not in order:
        order.append(bench)
    rows[(label, bench)].append((float(f[3]), float(f[4]) + float(f[5]), int(f[6]) / 2**20))
labels = sorted({k[0] for k in rows})
base = sys.argv[2] if len(sys.argv) > 2 else None
print("| benchmark | " + " | ".join(f"{l} wall s | {l} CPU s | {l} RSS MB" for l in labels) + (" | speed-up |" if base else " |"))
print("|---" * (1 + 3 * len(labels) + (1 if base else 0)) + "|")
for b in order:
    cells, med = [], {}
    for l in labels:
        v = rows.get((l, b))
        if not v:
            cells += ["", "", ""]
            continue
        w, c, m = (statistics.median(x[i] for x in v) for i in range(3))
        med[l] = w
        cells += [f"{w:.3f} (n={len(v)})", f"{c:.2f}", f"{m:.0f}"]
    extra = ""
    if base:
        others = [l for l in labels if l != base and l in med]
        extra = " | " + ", ".join(f"{med[base] / med[l]:.2f}x" for l in others if med[l] > 0) if base in med else " | "
    print(f"| {b} | " + " | ".join(cells) + extra + " |")
