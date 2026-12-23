"""Agreement of two engine versions on one spot, from `pf_perf`'s fingerprints, with theta-check's
rule: the OOP values may differ by at most both exploitabilities + 0.1 % of the pot. Also the
per-hand EV mean |difference| (% pot) per player and the largest root strategy difference.

    snake compare.py BEFORE.fingerprint AFTER.fingerprint POT
"""
import sys


def read(path):
    d = {}
    for line in open(path):
        k, *v = line.split()
        d[k] = v
    head = d["spot"]
    return {
        "iterations": int(head[2]),
        "expl": float(head[4]),
        "ev": float(head[6]),
        "root": [float(x) for x in d["root_strategy"]],
        "hand": [[float(x) for x in d[f"hand_ev{p}"]] for p in range(2)],
    }


a, b, pot = read(sys.argv[1]), read(sys.argv[2]), float(sys.argv[3])
pct = lambda x: 100 * x / pot
dv = pct(abs(a["ev"] - b["ev"]))
tol = pct(a["expl"]) + pct(b["expl"]) + 0.1
hands = [sum(abs(x - y) for x, y in zip(a["hand"][p], b["hand"][p])) / len(a["hand"][p]) for p in range(2)]
root = max(abs(x - y) for x, y in zip(a["root"], b["root"]))
print(
    f"iterations {a['iterations']} -> {b['iterations']}, exploitability {pct(a['expl']):.4f} -> {pct(b['expl']):.4f} % pot, "
    f"OOP value diff {dv:.4f} % pot (allowed {tol:.3f}) {'PASS' if dv <= tol else 'FAIL'}, "
    f"per-hand EV mean |diff| OOP {pct(hands[0]):.4f} IP {pct(hands[1]):.4f} % pot, root strategy max |diff| {root:.4f}"
)
