"""Summary of item6.sh: per case the breadth-first kernel's ms per iteration at each threadgroup width (medians) and
its GPU time per phase (profile run). Usage: snake item6_summary.py raw/item6.txt"""
import re
import statistics
import sys
from collections import defaultdict

t = defaultdict(list)
prof = defaultdict(list)
gain = defaultdict(set)
case = None
for line in open(sys.argv[1]):
    if line.startswith("== rep"):
        case = tuple(line.split()[3:])
        continue
    if case is None:
        continue
    m = re.search(r"profile ms/iteration: reach (\S+), terminals (\S+), values (\S+)", line)
    if m:
        prof[case[:-1]].append(tuple(float(x) for x in m.groups()))
    m = re.search(r"GPU (\S+) ms/iteration .*GPU (\S+) %;", line)
    if m and (case[-1].startswith("tgw") or case[-1] == "fuse"):
        t[case].append(float(m.group(1)))
        gain[case[:-1]].add(m.group(2))
keys = sorted({k[:-1] for k in t})
print("| spot | board | menu | ranges | storage | tgw 32 | 64 | 128 | 256 | fused (tgw 64) | phases reach / terminals / values (ms, profiled) | gains equal |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for k in keys:
    ws = [statistics.median(t[k + (f"tgw{w}",)]) if t.get(k + (f"tgw{w}",)) else float("nan") for w in (32, 64, 128, 256)]
    fu = statistics.median(t[k + ("fuse",)]) if t.get(k + ("fuse",)) else float("nan")
    p = prof.get(k, [])
    ph = " / ".join(f"{statistics.median(x[i] for x in p):.3f}" for i in range(3)) if p else "-"
    print(f"| {' | '.join(k)} | " + " | ".join(f"{w:.4f}" for w in ws) + f" | {fu:.4f} | {ph} | {'yes' if len(gain[k]) == 1 else 'NO: ' + ','.join(gain[k])} |")
