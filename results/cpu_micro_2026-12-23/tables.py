#!/usr/bin/env python3
"""The README's tables from raw/*.jsonl:  tables.py FILE BASE_ARM ARM [ARM ...]

One row per spot: BASE_ARM's median seconds (first iteration / each later one / each check) and, for every other arm,
its median seconds and the median of the paired ratios (same round) with the middle half in brackets."""
import json
import statistics as st
import sys

rows = [json.loads(line) for line in open(sys.argv[1])]
base, arms = sys.argv[2], sys.argv[3:]
parts = [("first iteration", lambda r: r["first_s"]), ("a later iteration", lambda r: r["rest_s"] / (r["iterations"] - 1)), ("a check", lambda r: r["check_s"] / r["checks"] if r["checks"] else 0)]
print("| spot | part | " + base + " (ms) | " + " | ".join(f"{a} (ms) | ratio" for a in arms) + " |")
print("|---|---|---|" + "---|---|" * len(arms))
spots = list(dict.fromkeys((r["kind"], r["board"], r["storage"]) for r in rows))
for s in spots:
    here = [r for r in rows if (r["kind"], r["board"], r["storage"]) == s]
    for name, f in parts:
        b = {r["round"]: f(r) for r in here if r["arm"] == base}
        if not any(x > 5e-5 for x in b.values()):
            continue
        cells = []
        for a in arms:
            v = {r["round"]: f(r) for r in here if r["arm"] == a}
            q = sorted(v[k] / b[k] for k in v if k in b)
            cells.append(f"{st.median(v.values()) * 1e3:.2f} | {st.median(q):.2f} ({q[len(q) // 4]:.2f}-{q[-1 - len(q) // 4]:.2f})")
        print(f"| {' '.join(s)} | {name} | {st.median(b.values()) * 1e3:.2f} | " + " | ".join(cells) + " |")
