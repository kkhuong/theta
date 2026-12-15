"""Medians of bench.sh's raw lines: per case, wall / CPU (user + sys) seconds and peak RSS for
each label, and the change from the first label.

    snake summary.py base final
"""
import json
import re
import statistics
import sys
from pathlib import Path

HERE = Path(__file__).parent
labels = sys.argv[1:]
cases = ["k72r", "turn", "river", "river2k", "report", "save", "play_turn", "play_river"]


def rows(label, case):
    f = HERE / "raw" / f"{label}_{case}.txt"
    if not f.exists():
        return []
    out = []
    for line in f.read_text().splitlines():
        m = re.match(r"(\{.*\}) wall=([\d.]+) user=([\d.]+) sys=([\d.]+) rss=(\d+)", line)
        if m:
            d = json.loads(m.group(1))
            out.append((d, float(m.group(2)), float(m.group(3)) + float(m.group(4)), int(m.group(5))))
    return out


print("| benchmark | " + " | ".join(f"{l}: wall s / CPU s / peak RSS MB (n)" for l in labels) + " | change |")
print("|---|" + "---|" * (len(labels) + 1))
for c in cases:
    cells, meds = [], []
    for l in labels:
        r = rows(l, c)
        if not r:
            cells.append("-")
            meds.append(None)
            continue
        # The in-program time where there is one (solve or re-solve), else the process's wall time.
        key = "total_s" if "total_s" in r[0][0] else None
        wall = statistics.median(x[0][key] if key else x[1] for x in r)
        cpu = statistics.median(x[2] for x in r)
        rss = statistics.median(x[3] for x in r) / 2**20
        extra = ""
        if c == "save":
            extra = f", save {statistics.median(x[0]['save_s'] for x in r):.3f} s, load {statistics.median(x[0]['load_s'] for x in r):.3f} s, {r[0][0]['bytes'] / 2**20:.1f} MB"
        cells.append(f"{wall:.3f} / {cpu:.2f} / {rss:.0f} ({len(r)}){extra}")
        meds.append((wall, cpu, rss))
    ch = "-"
    if meds[0] and meds[-1] and len(labels) > 1:
        a, b = meds[0], meds[-1]
        rel = lambda x, y: f"{100 * (y / x - 1):+.1f} %" if x > 0 else "n/a"
        ch = f"wall {rel(a[0], b[0])}, CPU {rel(a[1], b[1])}, RSS {rel(a[2], b[2])}"
    print(f"| {c} | " + " | ".join(cells) + f" | {ch} |")
