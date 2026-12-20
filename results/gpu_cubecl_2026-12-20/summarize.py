"""Tables of results/gpu_cubecl_2026-12-20 from raw/*.jsonl: `snake summarize.py > summary.md`.

Medians of the repeats (ms per iteration, first iteration excluded), the answers (exploitability, % of the pot) and
the bit fingerprints (FNV of every regret and strategy sum; equal = bit-identical runs)."""

import json
import os
import statistics

HERE = os.path.dirname(os.path.abspath(__file__))
RAW = os.path.join(HERE, "raw")
SPOTS = ["river", "river_big", "river_wide", "river_polar", "turn"]


def load(path):
    rows = []
    with open(os.path.join(RAW, path)) as f:
        for line in f:
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    return rows


def med(rows, **k):
    v = [r["ms_per_iter"] for r in rows if all(r.get(a) == b for a, b in k.items()) and r.get("ms_per_iter") is not None]
    return statistics.median(v) if v else None


def first(rows, field, **k):
    for r in rows:
        if all(r.get(a) == b for a, b in k.items()):
            return r.get(field)
    return None


def fmt(x, d=4):
    return "-" if x is None else f"{x:.{d}f}"


def ratio(a, b):
    return "-" if a is None or b is None else f"{a / b:.2f}"


def table(title, rows, paths, base, others, storages=("f32", "li"), extra=None):
    print(f"## {title}\n")
    head = ["case"] + paths + [f"{o} / {base}" for o in others]
    print("| " + " | ".join(head) + " |")
    print("|" + "---|" * len(head))
    for s in SPOTS:
        for st in storages:
            m = {p: med(rows, spot=s, storage=st, path=p, **(extra or {})) for p in paths}
            if all(v is None for v in m.values()):
                continue
            cells = [f"{s} {st}"] + [fmt(m[p]) for p in paths] + [f"**{ratio(m[o], m[base])}**" for o in others]
            print("| " + " | ".join(cells) + " |")
    print()


def answers(title, rows, paths, storages=("f32", "li")):
    print(f"## {title}\n")
    print("| case | " + " | ".join(f"{p} gain % / bits" for p in paths) + " |")
    print("|" + "---|" * (len(paths) + 1))
    for s in SPOTS:
        for st in storages:
            cells = []
            for p in paths:
                g, b = first(rows, "gain_pct", spot=s, storage=st, path=p), first(rows, "bits", spot=s, storage=st, path=p)
                cells.append("-" if g is None else f"{g:.6f} `{b[:8]}`")
            print(f"| {s} {st} | " + " | ".join(cells) + " |")
    print()


mac = load("mac_runs.jsonl")
table("Mac M3 Pro: ms per iteration (CubeCL launches checked)", mac, ["cpu", "metal_sub", "wgpu", "cc_metal", "cc_auto", "cc_wgsl"], "metal_sub", ["cc_metal", "cc_auto", "wgpu"])
answers("Mac M3 Pro: answers", mac, ["cpu", "metal_sub", "wgpu", "cc_metal", "cc_auto"])

if os.path.exists(os.path.join(RAW, "mac_unchecked_ab.jsonl")):
    ab = load("mac_unchecked_ab.jsonl")
    for r in ab:
        if r["path"].startswith("cc_") and r.get("unchecked") == 1:
            r["path"] += "_unchk"
    table("Mac M3 Pro: CubeCL unchecked (THETA_CUBECL_UNCHECKED=1)", ab, ["metal_sub", "wgpu", "cc_metal", "cc_metal_unchk", "cc_auto_unchk"], "metal_sub", ["cc_metal", "cc_metal_unchk", "cc_auto_unchk"])

p3 = load("pod3/gpu_cubecl_cloud_2026-12-20_nvidia_geforce_rtx_4090/raw/runs.jsonl")
table("RTX 4090 (secure pod, AMD EPYC 7532, driver 595.112.07): ms per iteration", p3, ["cpu", "wgpu", "cc_min", "cc_cuda"], "wgpu", ["cc_min", "cc_cuda"])
answers("RTX 4090 (secure pod): answers", p3, ["cpu", "wgpu", "cc_min", "cc_cuda"])

p1 = load("rtx4090_pod1_vulkan_runs.jsonl")
table("RTX 4090 (community pod 1, Xeon 8352V, driver 580.173.02; CUDA broken on the host): ms per iteration", p1, ["cpu", "wgpu", "cc_min"], "wgpu", ["cc_min"])
p2 = load("pod2/gpu_cubecl_cloud_2026-12-20_nvidia_geforce_rtx_4090/raw/runs.jsonl")
table("RTX 4090 (community pod 2, same host type; CUDA broken): ms per iteration", p2, ["cpu", "wgpu", "cc_min"], "wgpu", ["cc_min"])

ab = load("rtx4090_pod1_unchecked_ab.jsonl")
print("## RTX 4090 pod 1: CubeCL WGSL (cc_min) checked vs unchecked, f32\n")
print("| spot | hand-written WGSL (pod 1 runs) | cc_min checked | cc_min unchecked | unchecked / WGSL |")
print("|---|---|---|---|---|")
for s in SPOTS:
    w = med(p1, spot=s, storage="f32", path="wgpu")
    c = statistics.median([r["ms_per_iter"] for r in ab if r["spot"] == s and r["unchecked"] == 0])
    u = statistics.median([r["ms_per_iter"] for r in ab if r["spot"] == s and r["unchecked"] == 1])
    print(f"| {s} | {fmt(w)} | {fmt(c)} | {fmt(u)} | **{ratio(u, w)}** |")
print()

pl = load("mac_plane_ab.jsonl")
for r in pl:
    if r["path"] == "cc_metal":
        r["path"] = f"cc_metal_p{r['plane']}u{r['unchecked']}"
table(
    "Mac M3 Pro: the plane-op sweep (THETA_CUBECL_PLANE=1; p = plane sweep, u = unchecked launch)",
    pl,
    ["metal_sub", "cc_metal_p0u0", "cc_metal_p1u0", "cc_metal_p1u1"],
    "metal_sub",
    ["cc_metal_p0u0", "cc_metal_p1u0", "cc_metal_p1u1"],
)
print("Bits of cc_metal_p1 against metal_sub (equal = bit-identical answers):\n")
for s in SPOTS:
    for st in ("f32", "li"):
        a = first(pl, "bits", spot=s, storage=st, path="metal_sub")
        b = first(pl, "bits", spot=s, storage=st, path="cc_metal_p1u1")
        print(f"- {s} {st}: metal_sub `{a[:8]}`, cc_metal plane `{b[:8]}`: {'identical' if a == b else 'different'}")
print()

p4 = os.path.join(RAW, "pod4")
if os.path.isdir(p4):
    import glob
    f = glob.glob(os.path.join(p4, "*", "raw", "ab.jsonl"))
    if f:
        ab4 = load(os.path.relpath(f[0], RAW))
        for r in ab4:
            r["path"] = f"{r['path']}_p{r['plane']}u{r['unchecked']}"
        table("RTX 4090 (secure pod 4): CubeCL variants, f32", ab4, ["wgpu_p0u0", "cc_min_p0u1", "cc_cuda_p0u1", "cc_cuda_p1u0", "cc_cuda_p1u1"], "wgpu_p0u0", ["cc_min_p0u1", "cc_cuda_p0u1", "cc_cuda_p1u0", "cc_cuda_p1u1"], storages=("f32",))
