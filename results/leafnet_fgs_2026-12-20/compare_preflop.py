"""Preflop effect of tournament flop payoffs: compares `nash` outputs of one case (realization with chip solves,
realization with `tournament: true`, the bucket model).

    snake compare_preflop.py DIR CASE

Prints each seat's EV (prize share) per variant, and for every decision node reached in at least 2 % of deals the
action frequencies per variant, with the largest difference between chip and tournament realization; then the
mean and largest action-frequency change over those nodes, weighted by how often a node is reached.
"""
import json, sys

d, case = sys.argv[1], sys.argv[2]
vs = ["chip", "tournament", "basic"]
out = {v: json.load(open(f"{d}/nash_{case}_{v}.json")) for v in vs}
seats = out["chip"]["seats"]
print(f"case {case}: EV per seat (share of the prize pool)")
print("seat   " + "".join(f"{v:>12s}" for v in vs) + "   tour-chip")
for i, s in enumerate(seats):
    e = [out[v]["ev"][i] for v in vs]
    print(f"{s:6s} " + "".join(f"{x:12.5f}" for x in e) + f"   {e[1]-e[0]:+.5f}")

def nodes(o):
    return {n["path"]: n for n in o["nodes"] if n.get("type") == "decision" and n.get("street", 0) == 0}

N = {v: nodes(out[v]) for v in vs}
total = out["chip"]["nodes"][0]["visits"]
rows, wsum, dsum, dmax = [], 0.0, 0.0, 0.0
for path, n in N["chip"].items():
    reach = n["visits"] / total
    if reach < 0.02 or path not in N["tournament"]:
        continue
    fc = {a["action"]: a["frequency"] for a in n["actions"]}
    ft = {a["action"]: a["frequency"] for a in N["tournament"][path]["actions"]}
    fb = {a["action"]: a["frequency"] for a in N["basic"][path]["actions"]} if path in N["basic"] else {}
    diff = max(abs(fc.get(a, 0) - ft.get(a, 0)) for a in set(fc) | set(ft))
    wsum += reach; dsum += reach * diff; dmax = max(dmax, diff)
    rows.append((reach, path, n["seat"], fc, ft, fb, diff))
print(f"\ndecisions reached in >= 2% of deals: {len(rows)}; action-frequency change tournament vs chip: "
      f"mean {100*dsum/max(wsum,1e-9):.1f} pp (reach-weighted), largest {100*dmax:.1f} pp")
for reach, path, seat, fc, ft, fb, diff in sorted(rows, key=lambda r: -r[6])[:12]:
    acts = sorted(set(fc) | set(ft))
    cells = "  ".join(f"{a} {100*fc.get(a,0):.1f}/{100*ft.get(a,0):.1f}/{100*fb.get(a,0):.1f}" for a in acts)
    print(f"  {seat:5s} reach {100*reach:5.1f}%  {path:40s} {cells}  (max {100*diff:.1f} pp)")
print("(each action: chip / tournament / bucket %)")
