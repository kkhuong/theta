"""Summary of timings.sh: per case (spot, board, menu, ranges, storage) and lock mode, the median ms per iteration of
the CPU and of each Metal kernel, the GPU's build ms, and CPU / GPU (above 1 the GPU is faster), with the same ratio
unlocked beside it. Usage: snake summary.py raw/timings.txt"""
import re
import statistics
import sys
from collections import defaultdict

runs = defaultdict(list)
case = None
for line in open(sys.argv[1]):
    if line.startswith("== rep"):
        case = tuple(line.split()[3:])  # spot board menu ranges storage locks path
        continue
    if case is None:
        continue
    if case[-1] == "cpu":
        m = re.search(r"CPU (\S+) ms/iteration", line)
        if m:
            runs[case].append((float(m.group(1)), 0.0))
            case = None
    else:
        m = re.search(r"GPU (\S+) ms/iteration \(build (\S+) ms", line)
        if m:
            runs[case].append((float(m.group(1)), float(m.group(2))))
            case = None
med = {k: (statistics.median(r[0] for r in v), statistics.median(r[1] for r in v)) for k, v in runs.items()}
keys = sorted({k[:-2] for k in runs})
print("| spot | board | menu | ranges | storage | locks | CPU ms | breadth-first ms (build) | subtree ms (build) | CPU / best GPU | unlocked CPU / best GPU |")
print("|---|---|---|---|---|---|---|---|---|---|---|")
def ratio(k, lk):
    c, b, s = med.get(k + (lk, "cpu")), med.get(k + (lk, "levels")), med.get(k + (lk, "subtree"))
    if not c or not (b or s):
        return None
    best = min(x[0] for x in (b, s) if x)
    return c[0] / best
for k in keys:
    for lk in ["0", "1", "combo"]:
        c, b, s = med.get(k + (lk, "cpu")), med.get(k + (lk, "levels")), med.get(k + (lk, "subtree"))
        if not c:
            continue
        f = lambda x: f"{x[0]:.4f} ({x[1]:.0f})" if x else "-"
        r, r0 = ratio(k, lk), ratio(k, "0")
        print(f"| {' | '.join(k)} | {lk} | {c[0]:.4f} | {f(b)} | {f(s)} | {r:.2f}x | {r0:.2f}x |" if r and r0 else f"| {' | '.join(k)} | {lk} | {c[0]:.4f} | {f(b)} | {f(s)} | - | - |")
