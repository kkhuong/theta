"""Medians per case and mode from bench.sh's runs.txt (ms per iteration; the GPU column of gpu_bench for gpu / both)."""
import re, statistics, sys
from collections import defaultdict
t = defaultdict(list)
share = defaultdict(list)
for line in open(sys.argv[1]):
    m = re.match(r"rep \d+ mode (\S+) case (\S+): (.*)", line)
    if not m:
        continue
    mode, case, out = m.groups()
    key = "CPU" if mode == "cpu" else "GPU"
    x = re.search(key + r" ([0-9.]+|NaN) ms/iteration", out)
    if x and x.group(1) != "NaN":
        t[(case, mode)].append(float(x.group(1)))
    s = re.search(r"split: share ([0-9.]+)", out)
    if s:
        share[(case, mode)].append(float(s.group(1)))
cases = list(dict.fromkeys(c for c, _ in t))
modes = list(dict.fromkeys(m for _, m in t))
print("| case | " + " | ".join(modes) + " | best | both vs best single | GPU share (both) |")
print("|---|" + "---|" * (len(modes) + 3))
for c in cases:
    med = {m: statistics.median(t[(c, m)]) for m in modes if t[(c, m)]}
    single = min(v for m, v in med.items() if m in ("cpu", "gpu"))
    both = med.get("both")
    best = min(med, key=med.get)
    sh = share.get((c, "both"), [])
    print(f"| {c} | " + " | ".join(f"{med[m]:.4f}" if m in med else "-" for m in modes)
          + f" | {best} | {single / both:.2f}x | {', '.join(f'{x:.2f}' for x in sh)} |" if both else " | - | - |")
print(f"\nn = {max(len(v) for v in t.values())} per cell; ms per iteration (gpu_bench, warm-up iteration excluded).")
