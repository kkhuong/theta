"""Summary of timings.sh: per case the median ms per iteration and the GPU bytes of each kernel, the ratio
(subtree / breadth-first: above 1 the breadth-first kernel is faster) and the mean gain of each (agreement).
Usage: snake summary.py raw/timings.txt"""
import re
import statistics
import sys
from collections import defaultdict

runs = defaultdict(list)
case = None
for line in open(sys.argv[1]):
    if line.startswith("== rep"):
        case = tuple(line.split()[3:])  # spot board menu ranges payoff storage kernel
        continue
    m = re.search(r"GPU (\S+) ms/iteration \(build \S+ ms, (\d+) KB.*?mean gain CPU \S+ % pot, GPU (\S+) %", line)
    if m and case:
        runs[case].append((float(m.group(1)), int(m.group(2)), float(m.group(3))))
        case = None
keys = sorted({k[:-1] for k in runs}, key=lambda k: (k[5], k[0], k[2], k[3], k[1], k[4]))
print("| spot | board | menu | ranges | payoff | storage | breadth-first ms | subtree ms | subtree / bf | bf MB | subtree MB | gain bf / subtree % pot |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for k in keys:
    bf, st = runs.get(k + ("levels",)), runs.get(k + ("subtree",))
    if not bf or not st:
        continue
    mb, ms = statistics.median(r[0] for r in bf), statistics.median(r[0] for r in st)
    print(f"| {' | '.join(k)} | {mb:.4f} | {ms:.4f} | {ms / mb:.2f}x | {bf[0][1] / 1024:.1f} | {st[0][1] / 1024:.2f} | {bf[0][2]:.4f} / {st[0][2]:.4f} |")
