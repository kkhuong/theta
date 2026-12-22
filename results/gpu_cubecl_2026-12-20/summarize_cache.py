"""The cache A/B (run_cache.sh): medians of 3 per spot, storage and variant; ratios to the native Metal kernel; bits.
snake summarize_cache.py raw/mac_cache.jsonl > summary_cache.md"""
import json, statistics, sys

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
key = lambda r: "metal_sub" if r["path"] == "metal_sub" else f"cc_metal p{r['plane']} c{r['cache']}"
cases = {}
for r in rows:
    cases.setdefault((r["spot"], r["storage"]), {}).setdefault(key(r), []).append(r)
variants = ["metal_sub", "cc_metal p1 c0", "cc_metal p1 c1", "cc_metal p0 c1"]
print("| case | native Metal | CubeCL plane | CubeCL plane + cache | CubeCL WGSL-style + cache | plane / native | **plane + cache / native** | bits (plane + cache vs native) |")
print("|---|---|---|---|---|---|---|---|")
for (spot, st), v in cases.items():
    med = {k: statistics.median(x["ms_per_iter"] for x in v[k]) for k in variants if k in v}
    bits = lambda k: {x["bits"] for x in v.get(k, [])}
    same = "identical" if bits("metal_sub") == bits("cc_metal p1 c1") and len(bits("metal_sub")) == 1 else f"{bits('metal_sub')} vs {bits('cc_metal p1 c1')}"
    n = med["metal_sub"]
    print(f"| {spot} {st} | {n:.4f} | {med['cc_metal p1 c0']:.4f} | {med['cc_metal p1 c1']:.4f} | {med['cc_metal p0 c1']:.4f} | {med['cc_metal p1 c0']/n:.2f} | **{med['cc_metal p1 c1']/n:.2f}** | {same} |")
