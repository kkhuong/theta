# From averaging_bench `cases`: errors at equal targets relative to t^2, and every row with more iterations than t^2.
# usage: quality.py FILE...
import csv, statistics as S, sys, collections as C
d = C.OrderedDict()
for f in sys.argv[1:]:
    for r in csv.reader(open(f), delimiter="\t"):
        if r[0] != "case" and len(r) == 11: d.setdefault((r[0], float(r[2])), {})[r[1]] = [int(r[3])] + [float(x) for x in r[4:]]
d = {k: v for k, v in d.items() if len(v) == 3}
print(len({k[0] for k in d}), "cases", len(d), "rows")
print("| Target | Rows | Iterations / t^2: t^3 | t^4 | Exploitability reached / t^2's: t^3 | t^4 | Value error: t^3 | t^4 | Hand EV error: t^3 | t^4 | Strategy distance: t^3 | t^4 |\n|---|---|---|---|---|---|---|---|---|---|---|---|")
for t in sorted({k[1] for k in d}, reverse=True):
    rows = [v for k, v in d.items() if k[1] == t]
    def m(i, g):
        # Against the reference of the other weight's end for each (t^2's reference for i, t^4's for i + 1): the larger ratio.
        cols = (i,) if i < 2 else (i, i + 1)
        return S.median(max(v[g][c] / max(v["dcfr"][c], 1e-9) for c in cols) for v in rows)
    print(f"| {t} % | {len(rows)} | " + " | ".join(f"{m(i, g):.2f}" for i in (0, 1, 2, 4, 6) for g in ("dcfr-g3", "dcfr-g4")) + " |")
print("\n| Case | Target | t^2 | t^3 | t^4 |\n|---|---|---|---|---|")
for (c, t), v in d.items():
    if v["dcfr-g3"][0] > v["dcfr"][0] or v["dcfr-g4"][0] > v["dcfr"][0]:
        print(f'| {c} | {t} % | {v["dcfr"][0]} | {v["dcfr-g3"][0]} | {v["dcfr-g4"][0]} |')
print("\nhand EV error more than 1.5 times t^2's at the same target (t^2's own reference), and over 0.1 % of the pot:")
for (c, t), v in d.items():
    for g in ("dcfr-g3", "dcfr-g4"):
        if v[g][4] > 1.5 * v["dcfr"][4] and v[g][4] > 0.1 and v[g][5] > 1.5 * v["dcfr"][5]: print(f'- {c} at {t} %, {g}: {v[g][4]:.2f} against {v["dcfr"][4]:.2f} % of the pot (exploitability {v[g][1]:.3f} against {v["dcfr"][1]:.3f})')
