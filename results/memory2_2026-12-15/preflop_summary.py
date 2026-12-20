"""Medians of preflop.sh's raw lines (raw/preflop.txt) per case and label, and whether the answers
are the same in every process of every label (FGS: the end-equity checksum; nash6: every number of
the JSON, timing fields ignored, with results/pre_perf_2026-12-15/compare.py's rule).

    snake preflop_summary.py
"""
import json
import re
import statistics
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).parent
rows = {}
for line in (HERE / "raw" / "preflop.txt").read_text().splitlines():
    p = line.split()
    if len(p) < 7:
        continue
    case, label = p[0], p[1]
    rows.setdefault((case, label), []).append((float(p[3]), float(p[4]), int(p[5]), int(p[6]), " ".join(p[7:])))

mb = lambda b: b / 1e6
print("| case | label | n | wall s | CPU s | peak RSS MB | peak footprint MB (private) |")
print("|---|---|---|---|---|---|---|")
for (case, label), r in rows.items():
    med = lambda i: statistics.median(x[i] for x in r)
    print(f"| {case} | {label} | {len(r)} | {med(0):.3f} | {med(1):.2f} | {mb(med(2)):.0f} | {mb(med(3)):.0f} |")

# Load time reported by fgs_bench tables.
for (case, label), r in rows.items():
    if case == "tables":
        t3 = statistics.median(float(re.search(r"three-way ([\d.]+)s", x[4]).group(1)) for x in r)
        tt = statistics.median(float(re.search(r"total ([\d.]+)s", x[4]).group(1)) for x in r)
        print(f"tables {label}: three-way {t3:.3f} s, all tables {tt:.3f} s (median of {len(r)})")

# Answers.
outs = sorted((HERE / "raw").glob("preflop_conc_fgs_*.out"))
sums = {re.search(r"checksum (\S+)", o.read_text()).group(1) for o in outs}
print(f"conc_fgs: {len(outs)} outputs, checksums {sorted(sums)}")
outs = sorted((HERE / "raw").glob("preflop_conc_nash6_*.out"))
ref = outs[0]
same = 0
for o in outs[1:]:
    r = subprocess.run([sys.executable, str(HERE.parent / "pre_perf_2026-12-15" / "compare.py"), str(ref), str(o)], capture_output=True, text=True)
    if r.stdout.strip().startswith("identical"):
        same += 1
    else:
        print("nash6 differs:", o.name, r.stdout.strip()[:200])
print(f"conc_nash6: {len(outs)} outputs, {same + 1} identical to {ref.name}")
