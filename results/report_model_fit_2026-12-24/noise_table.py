#!/usr/bin/env python3
"""The size-noise tables of README.md. python3 noise_table.py 'raw/noise/*.tsv' raw/noise_ev.txt   (model_size_noise's output)"""
import collections, glob, re, statistics as st, sys
rows = []
for f in glob.glob(sys.argv[1]):
    for l in open(f):
        i, path, cards, reach, pct, a, b, fa, fb = l.rstrip("\n").split("\t")
        rows.append((i, path, int(cards), float(reach), float(pct), float(a), float(b), float(fa), float(fb)))
print(len(rows), "sizes at decisions,", len({r[0] for r in rows}), "spots")
def q(v, p): v = sorted(v); return v[min(len(v) - 1, int(p * len(v)))]
B = [0, 1e-4, 1e-3, .0025, .005, .01, .02, .03, .05, .075, .1, .15, .2, .3, .6]
# A size matters where the fit moves chips with it: share of the bets x size of 5 % of the pot or more in either solve.
print("\n| Size taken in the solve | street | sizes | fitted share off by a factor of (median, 75 %) | more than 2x apart |\n|---|---|---|---|---|")
for name, cs in (("flop", (3,)), ("turn", (4,)), ("river", (5,))):
    for lo, hi in zip(B, B[1:]):
        v = [max(r[7], r[8]) / max(min(r[7], r[8]), 1e-3) for r in rows if r[2] in cs and lo <= r[5] < hi and r[3] > .05 and max(r[7], r[8]) * r[4] >= 5]
        if len(v) >= 3: print(f"| {lo*100:g} to {hi*100:g} % | {name} | {len(v)} | {q(v,.5):.1f}, {q(v,.75):.1f} | {sum(x > 2 for x in v)/len(v)*100:.0f} % |")
ev = {}
for l in open(sys.argv[2]):
    p = l.rstrip("\n").split("\t"); ev[p[0]] = [float(x.split()[0]) for x in p[1:]]
first = collections.defaultdict(list)
for r in rows:
    if r[2] == 3: first[r[0]].append(r)
print("\n| Spot | rarest size that matters: % of the pot, taken % (DCFR, DCFR+), of the fitted bets % | as built: DCFR, DCFR+ | apart | one size | range's mix |\n|---|---|---|---|---|---|")
T = []
for i, e in sorted(ev.items(), key=lambda x: -abs(x[1][0] - x[1][3])):
    s = [r for r in first[i] if max(r[7], r[8]) * r[4] >= 5]
    m = min(s, key=lambda r: r[5]) if s else None
    gap = [abs(e[k] - e[k + 3]) for k in range(3)]
    T.append((m, gap, i))
    d = f"{m[4]:.0f}: {m[5]*100:.2f}, {m[6]*100:.2f}: {m[7]*100:.0f}, {m[8]*100:.0f}" if m else "-"
    print(f"| {i} | {d} | {e[0]:.2f}, {e[3]:.2f} | {gap[0]:.2f} | {gap[1]:.2f} | {gap[2]:.2f} |")
for k, n in enumerate(("as built", "one size", "range's mix")):
    v = [g[k] for _, g, _ in T]; print(f"{n}: median {st.median(v):.2f}, mean {st.mean(v):.2f}, over 1 %: {sum(x > 1 for x in v)} of {len(v)}, worst {max(v):.2f}")
print("\n| Warn where a size that matters is taken under | spots warned | their gap: median, worst | the others': median, worst |\n|---|---|---|---|")
for th in (.001, .0025, .005, .01, .02, .03, .05, .1, .15):
    w = [g[0] for m, g, _ in T if m and m[5] < th]; o = [g[0] for m, g, _ in T if not (m and m[5] < th)]
    f = lambda v: f"{st.median(v):.2f}, {max(v):.2f}" if v else "-"
    print(f"| {th*100:g} % | {len(w)} of {len(T)} | {f(w)} | {f(o)} |")
print("\n| Spot | chips the fit puts in with sizes taken under 3 % (% of the pot) | EV that hangs on them (as built less one size, the larger of the two solves) |\n|---|---|---|")
H = []
for i, e in ev.items():
    stake = sum(.6 * r[7] * r[4] for r in first[i] if r[5] < .03)
    H.append((stake, max(abs(e[0] - e[1]), abs(e[3] - e[4])), i))
for s, h, i in sorted(H, reverse=True): print(f"| {i} | {s:.1f} | {h:.2f} |")
HELD = {"n100-Qh7s5c", "n100-8d8h3c", "n85-3bet-Jc6c2d"}  # not used to choose the rule
print("\n| Sizes under | chips from | warned | EV that hangs on them: median, worst | not warned: median, worst |\n|---|---|---|---|---|")
for th in (.005, .01, .03, .05, .1):
    for m in (2, 5, 10):
        X = [(sum(.6 * r[7] * r[4] for r in first[i] if r[5] < th), h) for _, h, i in H if i not in HELD]
        w, o = [h for s, h in X if s >= m], [h for s, h in X if s < m]
        print(f"| {th*100:g} % | {m} % of the pot | {len(w)} of {len(X)} | {st.median(w):.2f}, {max(w):.2f} | {st.median(o):.2f}, {max(o):.2f} |")
