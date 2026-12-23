"""Summarises the leaf-net speed-up measurements (README.md): leafnet_fast_bench lines (bench.jsonl) and the
generator's subgame run (subs_data.jsonl, subs_data.sub.jsonl).

    snake results/leafnet_fast_2026-12-21/summarize.py DIR

Label differences are in % of the pot: per spot, the class-weighted mean |a - b| of the postflop minus check-down
values over both players' 169 classes ("class"), and the |difference| of the two range means ("range").
"""
import gzip
import json
import math
import statistics as st
import sys
from pathlib import Path

d = Path(sys.argv[1])


def lines(p):
    gz = p.with_name(p.name + ".gz")
    if gz.exists():
        return [json.loads(x) for x in gzip.open(gz, "rt") if x.strip()]
    return [json.loads(x) for x in open(p) if x.strip()] if p.exists() else []


def diff(a, b):
    """(class-weighted mean |a-b|, |range-mean a - range-mean b|), % pot, over both players."""
    num = den = 0.0
    rng = []
    for p in range(2):
        w = a["weight"][p]
        da, db = a["delta"][p], b["delta"][p]
        s = sum(w)
        num += sum(wi * abs(x - y) for wi, x, y in zip(w, da, db))
        den += s
        rng.append(abs(sum(wi * (x - y) for wi, x, y in zip(w, da, db)) / max(s, 1e-12)))
    return 100 * num / max(den, 1e-12), 100 * max(rng)


def signed(a, b):
    out = []
    for p in range(2):
        out += [x - y for x, y in zip(a["delta"][p], b["delta"][p])]
    return out


def corr(x, y):
    mx, my = st.fmean(x), st.fmean(y)
    sx = math.sqrt(sum((a - mx) ** 2 for a in x))
    sy = math.sqrt(sum((b - my) ** 2 for b in y))
    return sum((a - mx) * (b - my) for a, b in zip(x, y)) / max(sx * sy, 1e-300)


def warm_report(path):
    bench = lines(path)
    if not bench:
        return
    names = list(bench[0]["variants"].keys())
    ref = "cold20" if "cold20" in names else names[0]
    print(f"\n## {path.name}: {len(bench)} spots (reference {ref}; cold20 = today's solve)\n")
    print("| variant | spots seeded | iterations (mean) | + seed's | CPU s (mean) | CPU vs ref | expl % pot (mean) | over target |"
          " vs ref: class / range | vs truth: class / range |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    base_cpu = sum(l["variants"][ref]["cpu"] for l in bench)
    for v in names:
        rows = [l["variants"][v] for l in bench]
        its = st.fmean(r["iterations"] for r in rows)
        wit = st.fmean(r["warm_iterations"] for r in rows)
        cpu = st.fmean(r["cpu"] for r in rows)
        rel = sum(r["cpu"] for r in rows) / base_cpu
        ex = st.fmean(r["exploitability_pct"] for r in rows)
        over = sum(r["exploitability_pct"] > 2.0 + 1e-9 for r in rows)
        seeded = sum(bool(r["warmed"]) for r in rows)
        vc = [diff(r, l["variants"][ref]) for r, l in zip(rows, bench)]
        vt = [diff(r, l["truth"]) for r, l in zip(rows, bench)]
        print(f"| {v} | {seeded} | {its:.1f} | {wit:.1f} | {cpu:.2f} | {rel:.3f} | {ex:.2f} | {over} | "
              f"{st.fmean(x[0] for x in vc):.3f} / {st.fmean(x[1] for x in vc):.3f} | "
              f"{st.fmean(x[0] for x in vt):.3f} / {st.fmean(x[1] for x in vt):.3f} |")
    print(f"\ntruth: {st.fmean(l['truth']['exploitability_pct'] for l in bench):.2f} % pot mean exploitability, "
          f"{st.fmean(l['truth']['iterations'] for l in bench):.0f} iterations mean")
    if "cold2" in names:
        print("\npaired with cold2 (same 2-iteration check): iterations saved per spot, mean (median), spots faster / equal / slower:")
        for v in names:
            if v == "cold2" or not v.startswith("w"):
                continue
            sv = [l["variants"]["cold2"]["iterations"] - l["variants"][v]["iterations"] - l["variants"][v]["warm_iterations"]
                  for l in bench if l["variants"][v]["warmed"]]
            if sv:
                print(f"  {v}: {st.fmean(sv):+.1f} ({st.median(sv):+.0f}), {sum(x > 0 for x in sv)} / {sum(x == 0 for x in sv)} / "
                      f"{sum(x < 0 for x in sv)} of {len(sv)} seeded spots (transfer iterations counted)")
    nd = [diff(b["truth"], a["truth"])[0] for a, b in zip(bench, bench[1:]) if a["flop"] == b["flop"]]
    if nd:
        print(f"\nneighbours (consecutive spots on a flop): their tight labels differ by {st.fmean(nd):.2f} % pot per class "
              f"(median {st.median(nd):.2f}); SPR ratio median "
              f"{st.median([b['spr'] / a['spr'] for a, b in zip(bench, bench[1:]) if a['flop'] == b['flop']]):.2f}")
    # Iteration histogram per variant.
    print("\niterations to the stop (spots per count):")
    for v in names:
        h = {}
        for l in bench:
            k = l["variants"][v]["iterations"]
            h[k] = h.get(k, 0) + 1
        print(f"  {v}: " + ", ".join(f"{k}: {h[k]}" for k in sorted(h)))
    # Pull toward the seed: in each warm chain the seed is the previous spot on the flop (bench lines are in that
    # order). corr(variant - truth, seed - truth) against corr(cold20 - truth, seed - truth): a warm start pulled
    # toward its seed shows a larger correlation than the cold solve's.
    print("\npull toward the seed: corr(label - truth, seed's label - truth), all classes of seeded spots:")
    for v in names:
        if not any(l["variants"][v]["warmed"] for l in bench):
            continue
        xs, xc, ys = [], [], []
        for prev, l in zip(bench, bench[1:]):
            r = l["variants"][v]
            if not r["warmed"] or prev["flop"] != l["flop"]:
                continue
            s = signed(prev["variants"][v], l["truth"])
            xs += signed(r, l["truth"])
            xc += signed(l["variants"][ref], l["truth"])
            ys += s
        print(f"  {v}: warm {corr(xs, ys):+.3f}   ref {corr(xc, ys):+.3f}   ({len(xs)} class values)")
    # Matched exploitability: spots where cold20 and the variant both ended within the target.
    print("\nwithin the target in both (matched accuracy): vs truth class error, ref / variant")
    for v in names:
        m = [l for l in bench if l["variants"][v]["exploitability_pct"] <= 2.0 and l["variants"][ref]["exploitability_pct"] <= 2.0]
        if m:
            c = st.fmean(diff(l["variants"][ref], l["truth"])[0] for l in m)
            w = st.fmean(diff(l["variants"][v], l["truth"])[0] for l in m)
            print(f"  {v}: {len(m)} spots, {c:.3f} / {w:.3f}")
    tw = [l for l in bench if l.get("truth_warm", {}).get("warmed")]
    if tw:
        print(f"\nboth tight solves ({len(tw)} seeded spots): cold truth against warm truth, class / range: "
              f"{st.fmean(diff(l['truth'], l['truth_warm'])[0] for l in tw):.3f} / {st.fmean(diff(l['truth'], l['truth_warm'])[1] for l in tw):.3f}")
        for v in names:
            a = st.fmean(diff(l["variants"][v], l["truth"])[0] for l in tw)
            b = st.fmean(diff(l["variants"][v], l["truth_warm"])[0] for l in tw)
            print(f"  {v}: class error against the cold truth {a:.3f}, against the warm truth {b:.3f}")
    if "subs2" in names:
        subs = [s for l in bench for s in l["variants"]["subs2"].get("subs", [])]
        kept = [s for s in subs if s["kept"]]
        ex = sorted(s["exploitability_pct"] for s in subs)
        print(f"\nsubgames (subs2): {len(subs)} read, {len(kept)} within the target "
              f"({len(subs) / len(bench):.1f} and {len(kept) / len(bench):.1f} per spot); own exploitability % of the "
              f"node's pot: median {st.median(ex):.2f}, 90th {ex[int(0.9 * len(ex))]:.2f}")
        c0 = sum(l["variants"][ref]["cpu"] for l in bench)
        c1 = sum(l["variants"]["subs2"]["cpu"] for l in bench)
        print(f"subs2 CPU vs ref: {c1 / c0:.3f}; samples per CPU-minute: {len(bench) / (c0 / 60):.2f} -> "
              f"{(len(bench) + len(kept)) / (c1 / 60):.2f}")



for f in sorted(d.glob("bench*.jsonl")):
    warm_report(f)

par = lines(d / "subs_data.jsonl")
sub = lines(d / "subs_data.sub.jsonl")
if par:
    cpu = sum(l["cpu_seconds"] for l in par)
    kept = sum(l["subs"]["kept"] for l in par)
    dropped = sum(l["subs"]["dropped"] for l in par)
    print(f"\n## Generator with LEAFNET_SUBS=2: {len(par)} parents, {kept} subgames kept, {dropped} dropped "
          f"(over the target or no reach); {len(sub)} sub lines")
    print(f"parents per CPU-minute {len(par) / (cpu / 60):.2f}, samples per CPU-minute {(len(par) + kept) / (cpu / 60):.2f}")
    print(f"parents' exploitability: mean {st.fmean(l['exploitability_pct'] for l in par):.2f} % pot")
for f in ["train_parents.log", "train_subs.log", "train_subs03.log"]:
    p = d / f
    if p.exists():
        keep = [x.strip() for x in open(p) if x.startswith(("ensemble", "split:", "held-out weighted")) or "subgame samples" in x]
        print(f"\n{f}:\n  " + "\n  ".join(keep))
