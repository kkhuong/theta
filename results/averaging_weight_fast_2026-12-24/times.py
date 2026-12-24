# Medians of averaging_bench `time` and the default's before / after. usage: times.py RAW_FOLDER
import csv, glob, os, statistics as S, sys, collections as C
d = sys.argv[1]
M = S.median
print("| Spot | Storage | Target | Repeats | t^2: iterations, seconds | t^3 | t^4 | t^3 saves | t^4 saves (paired, smallest to largest) | per iteration, t^4 / t^2 | general kernel / fast loop |")
print("|---|---|---|---|---|---|---|---|---|---|---|")
allr = C.defaultdict(list)
for f in sorted(glob.glob(d + "/*.tsv")):
    if f.endswith("default.tsv"): continue
    g = C.OrderedDict()
    for r in csv.DictReader(open(f), delimiter="\t"):
        if r["check_seconds"]: g.setdefault((r["spot"], r["storage"], r["target"]), C.defaultdict(dict))[r["weight"]][r["repeat"]] = (int(r["iterations"]), float(r["seconds"]))
    for (sp, st, tg), v in g.items():
        if not all(k in v for k in ("dcfr", "dcfr-g3", "dcfr-g4")): continue
        it = {k: next(iter(x.values()))[0] for k, x in v.items()}
        s = {k: M(y[1] for y in x.values()) for k, x in v.items()}
        pair = {k: [100 * (1 - v[k][r][1] / v["dcfr"][r][1]) for r in v[k] if r in v["dcfr"]] for k in ("dcfr-g3", "dcfr-g4")}
        per = (s["dcfr-g4"] / it["dcfr-g4"]) / (s["dcfr"] / it["dcfr"])
        gen = s["dcfr-general"] / s["dcfr"] if "dcfr-general" in s else float("nan")
        p = pair["dcfr-g4"]
        kind = sp.split(":")[0]
        allr[(kind, tg)].append((M(pair["dcfr-g3"]), M(p), 100 * (1 - it["dcfr-g4"] / it["dcfr"]), 100 * (1 - it["dcfr-g3"] / it["dcfr"]), per, gen))
        c = lambda k: f'{it[k]}, {s[k]:.4g}'
        print(f'| {sp} | {st} | {tg} % | {len(p)} | {c("dcfr")} | {c("dcfr-g3")} | {c("dcfr-g4")} | {M(pair["dcfr-g3"]):.1f} % | {M(p):.1f} % ({min(p):.1f} to {max(p):.1f}) | {per:.3f} | {gen:.3f} |')
print("\n| Kind | Target | Rows | Iterations saved: t^3 | t^4 | Time saved: t^3 | t^4 | per iteration t^4 / t^2 | general / fast |\n|---|---|---|---|---|---|---|---|---|")
for (k, tg), v in allr.items():
    m = lambda i: M(x[i] for x in v)
    print(f'| {k} | {tg} % | {len(v)} | {m(3):.1f} % | {m(2):.1f} % | {m(0):.1f} % | {m(1):.1f} % | {m(4):.3f} | {m(5):.3f} |')
f = d + "/default.tsv"
if os.path.exists(f):
    x = C.defaultdict(lambda: C.defaultdict(list))
    for r in csv.reader(open(f), delimiter="\t"): x[r[2]][r[0]].append((int(r[4]), float(r[5]), int(r[6]), float(r[7])))
    print("\n| Default, `kernel_bench` | runs each | iterations before / after | seconds before | after | after / before |\n|---|---|---|---|---|---|")
    for sp, v in x.items():
        o, n = v["old"], v["new"]
        print(f'| {sp} to 0.3 % | {len(o)} | {o[0][2]} / {n[0][2]} | {M(a[3] for a in o):.4f} | {M(a[3] for a in n):.4f} | {M(a[3] for a in n)/M(a[3] for a in o):.3f} |')
