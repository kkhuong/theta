#!/usr/bin/env python3
"""The tables of results/gpu_crossover_2026-12-24 from the raw runs: python3 summary.py > summary.md"""
import json
import statistics as st
from pathlib import Path

HERE = Path(__file__).parent


def lines(f):
    return [json.loads(x) for x in f.read_text().splitlines() if x.startswith("{")] if f.exists() else []


for name in ("rtx4090", "rtx2000ada"):
    raw = HERE / "raw" / name / "raw"
    print(f"## {name}\n\n    " + (HERE / "raw" / name / "machine.txt").read_text().strip().replace("\n", "\n    ") + "\n")
    print("3-way, whole solves (set-up, iterations, write-back), milliseconds: median (least-most) of 5.\n")
    print("| threads | spot | decisions | hands | iterations | CPU | GPU, warm | CPU / GPU | GPU, first solve of the process | largest gain, chips, CPU / GPU |\n|---|---|---|---|---|---|---|---|---|---|")
    for d in sorted(lines(raw / "race3.jsonl"), key=lambda d: (-d["threads"], d["decisions"], sum(d["hands"]), d["iterations"])):
        c, g = d["cpu_ms"], d["gpu_ms"]
        print(f"| {d['threads']} | {d['class']} | {d['decisions']:,} | {'/'.join(map(str, d['hands']))} | {d['iterations']} | {c[1]:.0f} ({c[0]:.0f}-{c[2]:.0f}) | {g[1]:.0f} ({g[0]:.0f}-{g[2]:.0f}) "
              f"| **{c[1] / g[1]:.2f}x** | {d['gpu_first_ms']:.0f} | {d['gain_cpu']:.3f} / {d['gain_gpu']:.3f} |")
    print("\n2-way, whole solves to 0.3 % of the pot, a check every 25 iterations, milliseconds (GPU: median after the first).\n")
    print("| threads | spot | iterations, CPU / GPU | CPU | GPU, warm | CPU / GPU | GPU, first solve of the process |\n|---|---|---|---|---|---|---|")
    runs, th = {}, 0
    for d in lines(raw / "solve2.jsonl"):
        if d["mode"] == "info":
            th = d["threads"]
        else:
            runs.setdefault((th, d["spot"]), {}).setdefault(d["mode"], []).append(d)
    for (th, spot), v in runs.items():
        if len(v) < 2:
            continue
        g, c = v["solve"], v["cpusolve"]
        gm, cm = st.median(x["total_ms"] for x in g[1:]), st.median(x["total_ms"] for x in c)
        print(f"| {th} | {spot} | {c[0]['iterations']} / {g[0]['iterations']} | {cm:.1f} | {gm:.1f} | **{cm / gm:.2f}x** | {g[0]['total_ms']:.0f} |")
    print()
