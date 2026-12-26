#!/usr/bin/env python3
"""The before / after tables of results/gpu_speed_2026-12-24 from the raw runs: python3 summary.py > summary.md

ab.jsonl: one cubecl_bench run a line (`side` old = the mirror's main 61deea21, new = this branch), each a fresh process, the
two sides rotated every repeat. 3way_SPOT_SIDE_REP.txt: gpu3_cubecl_bench. No ante: postflop, dead money in the pot."""
import json, re, statistics as st
from pathlib import Path

HERE = Path(__file__).parent
SPOTS = ["river_polar", "river", "river_big", "river_wide", "turn", "turn_big", "flop", "flop_real"]
WAY3 = ["river", "river_big", "turn_mid", "turn", "flop", "label"]


def span(v):
    return f"{st.median(v):.4g} ({min(v):.4g}-{max(v):.4g})"


def profile():
    """The profile's shares: differences of the ablated kernels' medians (gpu_profile.rs, mode parts)."""
    print("## The profile before any change (raw/pod1_profile_rtx4090)\n")
    print("| spot | nodes, terminals | ms per iteration | launches | sweeps | regret matching | updates | visiting nodes, reaches | the top walk (inside the others) |\n|---|---|---|---|---|---|---|---|---|")
    for spot in SPOTS:
        f = HERE / f"raw/pod1_profile_rtx4090/raw/hu_{spot}.txt"
        d = [json.loads(x) for x in f.read_text().splitlines() if '"mode":"parts"' in x]
        if not d:
            continue
        m = {x["kernel"]: x["ms"] for x in d}
        full = m["full"]
        parts = [m["empty"], m["no_update"] - m["no_update_no_sweep"], m["no_update_no_sweep"] - m["nodes_only"], full - m["no_update"],
                 m["nodes_only"] - m["empty"], m["top_no_update"] - (m["empty"] - m["units_empty"])]
        cells = " | ".join(f"{max(x, 0):.3g} ({100 * max(x, 0) / full:.0f} %)" for x in parts)
        print(f"| {spot} | {d[0]['nodes']:,}, {d[0]['terminals']:,} | {full:.3g} | {cells} |")
    print()


profile()
NOTES = {"ab.jsonl": "", "ab_rivers_final.jsonl": ", rivers again on the last commit's kernel", "ab_small_rivers.jsonl": ", the two small rivers again, longer runs", "ab_vulkan.jsonl": ", Vulkan (CubeCL's wgpu runtime)"}
files = [p.parent / n for p in sorted(HERE.glob("raw/*/raw/ab.jsonl")) for n in NOTES if (p.parent / n).exists()]
for pod in files:
    print(f"## {pod.parent.parent.name}{NOTES[pod.name]}\n")
    print("    " + (pod.parent.parent / "machine.txt").read_text().strip().replace("\n", "\n    ") + "\n")
    runs = {}
    for line in pod.read_text().splitlines():
        d = json.loads(line)
        if d["error"]:
            print(f"- error: {d['side']} {d['spot']} {d['storage']} {d['path']}: {d['error']}")
            continue
        runs.setdefault((d["path"], d["payoff"], d["storage"], d["spot"]), {}).setdefault(d["side"], []).append(d)
    print("Milliseconds per iteration: median (least-most).\n")
    print("| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    for k in sorted(runs, key=lambda k: (k[0], k[1] != "plain", k[2] != "f32", k[1], k[2], SPOTS.index(k[3]))):
        r = runs[k]
        if set(r) != {"old", "new"}:
            print(f"| {k[0]} | {k[1]} | {k[2]} | {k[3]} | only {list(r)} | | | | | |")
            continue
        ms = {s: [d["ms_per_iter"] for d in r[s]] for s in r}
        gain = {s: r[s][0]["gain_pct"] for s in r}
        first = {s: st.median(d["first_iter_ms"] for d in r[s]) for s in r}
        # Every repeat of a side gives the same bits, or the row says so.
        same = "" if all(len({d["bits"] for d in r[s]}) == 1 for s in r) else " (repeats differ)"
        print(f"| {k[0].replace('cc_min', 'Vulkan').replace('cc_cuda', 'CUDA')} | {k[1]} | {k[2]} | {k[3]} | {span(ms['old'])} | {span(ms['new'])} "
              f"| **{st.median(ms['old']) / st.median(ms['new']):.2f}x** | {len(ms['old'])} + {len(ms['new'])} | {gain['old']:.4g} / {gain['new']:.4g}{same} | {first['old']:.0f} / {first['new']:.0f} |")
    if pod.name != "ab.jsonl":
        print()
        continue
    rows = []
    for spot in WAY3:
        v = {}
        for side in ("old", "new"):
            for f in sorted(pod.parent.glob(f"3way_{spot}_{side}_[0-9].txt")):
                t = f.read_text()
                m = re.search(r"gpu: ([0-9.]+) s per iteration \(", t)
                g = re.search(r"largest gain ([0-9.]+) chips", t)
                if m:
                    v.setdefault(side, []).append((1e3 * float(m[1]), g and g[1]))
        if len(v) == 2:
            a, b = ([x[0] for x in v[s]] for s in ("old", "new"))
            rows.append(f"| {spot} | {span(a)} | {span(b)} | **{st.median(a) / st.median(b):.2f}x** | {len(a)} + {len(b)} | {v['old'][0][1]} / {v['new'][0][1]} |")
    if rows:
        print("\n3-way (CUDA, double-float sums), milliseconds per iteration:\n")
        print("| spot | before | after | before / after | runs | largest gain, chips |\n|---|---|---|---|---|---|")
        print("\n".join(rows))
    cpu = [json.loads(x) for f in [pod.parent / "cpu.txt"] if f.exists() for x in f.read_text().splitlines() if '"mode":"cpu"' in x]
    if cpu:
        print("\nThis machine's CPU, for scale: " + ", ".join(f"{d['spot']} {d['ms']:.3g} ms ({d['threads']} threads)" for d in cpu) + ".")
    print()
