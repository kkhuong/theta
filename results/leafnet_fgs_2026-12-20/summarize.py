"""Error table of leafnet_fgs_eval's output: each method against FGS-exact flop solves.

    snake summarize.py eval.jsonl

Values are a class's postflop minus check-down value as a share of what the pot is worth to that
player in prize money (its swing). Per end and player: the whole-range error (the range-weighted
mean of method - truth, weights = the class's combos on the solved boards) and the single-class
error (weighted mean absolute). Reported in % of the swing: whole range as RMS over end-players,
single class as the mean over end-players.
"""
import json, math, sys
from collections import defaultdict

METHODS = [("check-down", None), ("chip exact, mapped (realization today)", "chip_mapped"),
           ("chip net, mapped (leafnet today)", "chip_net_mapped"), ("ICM net (ICM features)", "icm_net"),
           ("ICM exact (ICM payoffs)", "icm")]

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
acc = defaultdict(lambda: defaultdict(lambda: [0.0, 0.0, 0]))
means = defaultdict(list)
for r in rows:
    for i in range(2):
        w = r["weight"][i]
        ws = sum(w)
        if ws <= 0:
            continue
        t = r["fgs"][i]
        tm = sum(a * b for a, b in zip(w, t)) / ws
        role = "OOP" if r["order"][0] == i else "IP"
        b = r["behind"]
        cov = "equal" if abs(b[0] - b[1]) < 1.5 else ("covered" if b[i] < b[1 - i] else "covering")
        means[r["case"]].append((r["path"], role, cov, tm))
        for name, key in METHODS:
            p = [0.0] * len(t) if key is None else r[key][i]
            e = sum(a * (x - y) for a, x, y in zip(w, p, t)) / ws
            a = sum(a * abs(x - y) for a, x, y in zip(w, p, t)) / ws
            for g in ("all", r["case"], "bubble" if "bubble" in r["case"] or "sat" in r["case"] else "final table", "stacks " + cov):
                s = acc[g][name]
                s[0] += e * e; s[1] += a; s[2] += 1

print(f"{len(rows)} heads-up ends, errors vs FGS-exact in % of the pot's prize-money swing")
print("| group | n | " + " | ".join(n for n, _ in METHODS) + " |")
print("|---|---|" + "---|" * len(METHODS))
for g in ["all", "final table", "bubble", "stacks equal", "stacks covered", "stacks covering"] + sorted({r["case"] for r in rows}):
    if g not in acc:
        continue
    n = acc[g][METHODS[0][0]][2]
    cells = [f"{100*math.sqrt(acc[g][m][0]/n):.1f} / {100*acc[g][m][1]/n:.1f}" for m, _ in METHODS]
    print(f"| {g} | {n} | " + " | ".join(cells) + " |")
print("\n(cell: whole range RMS / single class mean abs)\n")
print("FGS-exact range means (postflop - check-down, share of own swing):")
for c, l in means.items():
    for path, role, cov, m in l:
        print(f"  {c:14s} {path:28s} {role:3s} {cov:8s} {100*m:+.1f}%")
