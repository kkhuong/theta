#!/usr/bin/env python3
"""The tables of README.md from raw/storages.jsonl: EV against f32 in % of the pot, the solves' own error, iterations, memory."""
import json, sys
cases = {c["id"]: c for c in json.load(open("cases.json"))}
rows = {}
for r in map(json.loads, open("raw/storages.jsonl")):
    if "error" not in r: rows[(r["id"], r["storage_asked"])] = r
def pot(c, r):
    # ICM: values are prize money; what the pot is worth there (postflop_solve's pot_value).
    return {'i14-covered-Kc8c3d': 2.3575, 'i25-covering-9h7d2s': 1.6555, 'i40-Js5d5h': 1.412}.get(c["id"], c["spot"]["pot"])
# f32 gives the same bits before and after the merge (checked on every case both runs have): its columns not repeated.
for r in map(json.loads, open("raw/storages_before_suit_twins.jsonl")):
    if "error" in r: continue
    k = (r["id"], r["storage_asked"])
    if k in rows and k[1].startswith("f32"): assert r["oop_ev"] == rows[k]["oop_ev"], k
    if k[1] in ("tight", "f32_dcfr+"): rows.setdefault(k, r)
O = ["tight", "f32_dcfr+", "compact_avg", "compact"]
print("| Case | Group | f32 EV | tight | f32 DCFR+ | compact_avg | compact | own error | iterations f32 / avg / compact |\n|---|---|---|---|---|---|---|---|---|")
tot = {k: [] for k in O}
for id, c in cases.items():
    f = rows.get((id, "f32"))
    if not f: continue
    hero = "ip_ev" if c.get("player") == "oop" else "oop_ev"
    P = pot(c, f); cells = []
    for k in O:
        r = rows.get((id, k))
        d = (r[hero] - f[hero]) / P * 100 if r else None
        if r: tot[k].append((abs(d), id))
        cells.append(f"{d:+.2f}" if r else "")
    a = rows.get((id, "compact_avg"))
    own = sum(r[k] for r in (f, a) if r for k in ("expl", "expl_again")) if a else 0
    it = " / ".join(str(rows[(id, k)]["iterations"]) if (id, k) in rows else "-" for k in ("f32", "compact_avg", "compact"))
    print(f"| {id} | {c['group']} | {f[hero]:.2f} | {' | '.join(cells)} | {own:.2f} | {it} |")
noisy = {k for k, v in json.load(open("raw/size_warnings.json")).items() if v}  # the report's own size_warning
for k, v in tot.items():
    v.sort(); n = len(v)
    if n: print(f"{k}: n {n} median {v[n//2][0]:.2f} mean {sum(x for x, _ in v)/n:.2f} over 1%: {sum(x > 1 for x, _ in v)} over 2.5%: {sum(x > 2.5 for x, _ in v)} worst {v[-1]}")
    w = [x for x in v if x[1] in noisy]
    if w: print(f"   warned: n {len(w)} median {w[len(w)//2][0]:.2f} over 1%: {sum(x > 1 for x, _ in w)} over 2.5%: {sum(x > 2.5 for x, _ in w)} worst {w[-1]}")
    v = [x for x in v if x[1] not in noisy]; n = len(v)
    if n: print(f"   not warned: median {v[n//2][0]:.2f} mean {sum(x for x, _ in v)/n:.2f} over 1%: {sum(x > 1 for x, _ in v)} over 2.5%: {sum(x > 2.5 for x, _ in v)} worst {v[-1]}")
print("\npeak MB (plan MB) and seconds, one thread, three runs at a time")
for id in cases:
    if all((id, k) in rows for k in ("f32", "compact_avg", "compact")):
        print(f"| {id} | " + " | ".join(f"{rows[(id,k)]['peak_mb']:.0f} ({rows[(id,k)]['plan_mb']:.0f}) | {rows[(id,k)]['seconds']:.0f}" for k in ("f32", "compact_avg", "compact")) + " |")
