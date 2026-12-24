#!/usr/bin/env python3
"""Interleaved A/B of two builds of theta-postflop's example `cpu_speed` (this folder's README).

    ab.py BASE_BIN NEW_BIN ROUNDS THREADS OUT.jsonl CASE ...      CASE = kind:board:storage:iterations:checks

A build is a path, or "VARIABLE=VALUE PATH" to set a variable for it (THETA_RIVER_PHASES=0 / 1: two walks of one build).

Each round runs both builds, a fresh process each, the first alternating. Prints a Markdown row per case: the median
seconds of the iterations and of the checks, the median (lowest-highest) of the paired ratios new / base, and whether
every run of both builds gave the same fingerprint. Appends every run to OUT.jsonl."""
import json
import os
import statistics
import subprocess
import sys

base, new, rounds, threads, out = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4], sys.argv[5]
print("| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |")
print("|---|---|---|---|---|---|---|---|", flush=True)
for case in sys.argv[6:]:
    kind, board, storage, its, checks = case.split(":")
    runs = {"base": [], "new": []}
    for r in range(rounds):
        order = [("base", base), ("new", new)]
        for name, binary in order if r % 2 == 0 else order[::-1]:
            env = dict(os.environ, RAYON_NUM_THREADS=threads)
            *variables, binary = binary.split(" ")
            env.update(v.split("=", 1) for v in variables)
            text = subprocess.run([binary, kind, board, storage, its, checks], env=env, capture_output=True, text=True, check=True).stdout
            row = dict(json.loads(text), build=name, round=r, threads=int(threads))
            runs[name].append(row)
            with open(out, "a") as f:
                f.write(json.dumps(row) + "\n")

    def cells(key):
        a, b = ([row[key] for row in runs[n]] for n in ("base", "new"))
        if not any(a):
            return "- | -"
        q = [y / x for x, y in zip(a, b)]
        return f"{statistics.median(a):.3f} -> {statistics.median(b):.3f} | **{statistics.median(q):.2f}** ({min(q):.2f}-{max(q):.2f})"

    same = len({row["bits"] for rows in runs.values() for row in rows}) == 1
    print(f"| {kind} {board} | {storage} | {threads} | {cells('iterate_s')} | {cells('check_s')} | {'same' if same else 'DIFFER'} |", flush=True)
