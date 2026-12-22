"""Compares two JSON outputs of a theta operation: every number, ignoring timing fields.

usage: snake compare.py A.json B.json [--tol REL]
Prints "identical" when every number (and string) is the same, else the largest absolute and
relative differences and where they are; with --tol, fails (exit 1) when a relative difference
exceeds REL. Strategies are compared to 4 decimals and other numbers to 1e-5 relative by
check(): the owner's bar for a change that may move the last bits.
"""
import json
import sys

SKIP = ("elapsed", "_ms", "seconds", "time", "session", "rate", "speed", "threads", "est_")


def walk(a, b, path, out):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if any(s in k for s in SKIP):
                continue
            if k not in a or k not in b:
                out.append((float("inf"), float("inf"), f"{path}.{k} missing"))
                continue
            walk(a[k], b[k], f"{path}.{k}", out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append((float("inf"), float("inf"), f"{path} length {len(a)} vs {len(b)}"))
            return
        for i, (x, y) in enumerate(zip(a, b)):
            walk(x, y, f"{path}[{i}]", out)
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        if a != b:
            d = abs(a - b)
            out.append((d, d / max(abs(a), abs(b), 1e-300), path))
    elif a != b:
        out.append((float("inf"), float("inf"), f"{path}: {str(a)[:40]} vs {str(b)[:40]}"))


a = json.load(open(sys.argv[1]))
b = json.load(open(sys.argv[2]))
diffs = []
walk(a, b, "", diffs)
if not diffs:
    print("identical")
    sys.exit(0)
print(f"{len(diffs)} differing values")
for d, r, p in sorted(diffs, key=lambda t: -t[1])[:5]:
    print(f"  rel {r:.3g} abs {d:.3g} at {p}")
if "--tol" in sys.argv:
    tol = float(sys.argv[sys.argv.index("--tol") + 1])
    sys.exit(1 if max(r for _, r, _ in diffs) > tol else 0)
