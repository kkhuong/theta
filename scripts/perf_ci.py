"""The CI speed-regression check's analysis (.github/workflows/perf.yml; docs/PLATFORMS.md "Speed regressions in CI").
Run with snake on the Mac, python3 / python on the CI runners; standard library only.

    perf_ci.py report OUT_DIR --platform NAME [--baseline results/perf_ci/baseline.json] [--previous DIR]
                      [--summary FILE]
        OUT_DIR is scripts/perf-ci.sh's folder. Writes OUT_DIR/result.json, appends a markdown table to FILE
        (the job summary; default stdout) and prints GitHub annotations (::warning / ::notice) on stdout.
        Exit 0 whatever it finds: shared runners are noisy, so this never fails a build.
    perf_ci.py rebaseline --out FILE [--baseline OLD] RESULT_OR_DIR...
        A new baseline from one or more result.json files (directories are searched): per runner type and processor
        model, the median normalised time of each case over the runs given and a tolerance from their spread. Entries
        of OLD for other runner types / processors are kept. FILE is committed by hand to results/perf_ci/.

Normalised time = median over rounds of (case wall time / calibration time of the same round), the calibration
being scripts/perf_calib.rs (SINGLE for one-thread cases, MULTI for the rest) timed before and after each round.
A case is
  slower?     normalised time above the baseline by more than its tolerance (default 15 %) in this run: a notice;
  REGRESSION  the same in this run and in main's previous run on the same runner type (each run against the baseline
              of its own processor model): a warning annotation;
  faster      below the baseline by more than the tolerance (a speed-up landed, or rebaseline);
  ok          within it.
Only a run on the processor model the baseline was recorded on can warn; another model is reported (notice) and
compared for information only.
"""
import glob
import json
import os
import statistics
import sys

DEFAULT_TOL = 0.15
# Cases that run on one thread: normalised by the single-thread calibration. The rest use every core.
SINGLE = {"river2k", "treebuild", "mc6_det", "river", "play_river", "tables_cold", "tables_warm"}
NOISY = 0.30  # a case whose rounds spread more than this (spread(): middle rounds, over the median) is not escalated


def read_kv(path):
    d = {}
    if os.path.exists(path):
        for line in open(path, encoding="utf-8", errors="replace"):
            if ":" in line:
                k, v = line.split(":", 1)
                d[k.strip()] = v.strip()
    return d


def measure(out, platform):
    calib = []
    for line in open(os.path.join(out, "calib.tsv"), encoding="utf-8"):
        p = line.split()
        if len(p) >= 3 and p[0] != "round":
            calib.append((int(p[0]), float(p[1]), float(p[2])))
    calib.sort()
    rows = []
    for line in open(os.path.join(out, "bench", "runs.tsv"), encoding="utf-8"):
        p = line.rstrip("\n").split("\t")
        if len(p) >= 9 and p[0] != "case" and p[2] == "0":
            rows.append(p)
    m = read_kv(os.path.join(out, "machine.txt"))
    cases = {}
    for p in rows:
        cases.setdefault(p[0], []).append(p)
    res = {
        "platform": platform,
        "cpu": m.get("cpu", "?"),
        "cpus": m.get("cpus", "?"),
        "os": m.get("os", "?"),
        "rustc": m.get("rustc", "?"),
        "commit": os.environ.get("GITHUB_SHA", m.get("commit", "?"))[:12],
        "run_id": os.environ.get("GITHUB_RUN_ID", ""),
        "ref": os.environ.get("GITHUB_REF_NAME", ""),
        "calib": {
            "single": statistics.median(c[1] for c in calib),
            "multi": statistics.median(c[2] for c in calib),
            "single_samples": [c[1] for c in calib],
            "multi_samples": [c[2] for c in calib],
        },
        "cases": {},
    }
    for c, ps in cases.items():
        kind = "single" if c in SINGLE else "multi"
        col = 1 if kind == "single" else 2
        walls, norms, fps = [], [], set()
        for i, p in enumerate(ps):  # row i is round i + 1: calibrations i (before) and i + 1 (after)
            w = float(p[3])
            fps.add(p[8])
            walls.append(w)
            around = [x[col] for x in calib if x[0] in (i, i + 1)] or [res["calib"][kind]]
            norms.append(w / statistics.mean(around))
        med = statistics.median(norms)
        res["cases"][c] = {
            "class": kind,
            "wall": statistics.median(walls),
            "norm": med,
            "walls": walls,
            "norms": norms,
            "spread": spread(norms),
            "failed": any(f in ("FAILED", "MISMATCH") for f in fps),
            "fingerprints": sorted(fps),
        }
    return res


def spread(norms):
    """The rounds' spread over their median, without the fastest and slowest round when there are 5 or more (a
    shared runner's one-off stall should not mark a case noisy)."""
    xs = sorted(norms)
    if len(xs) >= 5:
        xs = xs[1:-1]
    med = statistics.median(norms)
    return (xs[-1] - xs[0]) / med if med > 0 else 0.0


def baseline_entry(base, res):
    """(entry, same_cpu) for this run's runner type: the entry of its processor model, else the first one."""
    plat = (base or {}).get("platforms", {}).get(res["platform"], {})
    if res["cpu"] in plat:
        return plat[res["cpu"]], True
    if plat:
        k = sorted(plat)[0]
        return plat[k], False
    return None, False


def verdict(norm, b, tol):
    r = norm / b["norm"]
    if r > 1 + tol:
        return r, "slower?"
    if r < 1 - tol:
        return r, "faster"
    return r, "ok"


def report(args):
    out = args[0]
    opts = parse(args[1:], ["--platform", "--baseline", "--previous", "--summary"])
    platform = opts.get("--platform") or "unknown"
    res = measure(out, platform)
    base = None
    bpath = opts.get("--baseline")
    if bpath and os.path.exists(bpath):
        base = json.load(open(bpath, encoding="utf-8"))
    prev = None
    pdir = opts.get("--previous")
    if pdir:
        found = glob.glob(os.path.join(pdir, "**", "result.json"), recursive=True)
        if found:
            prev = json.load(open(found[0], encoding="utf-8"))
    entry, same_cpu = baseline_entry(base, res)
    plat_entries = (base or {}).get("platforms", {}).get(platform, {})
    lines = [f"### Speed check: {platform}", ""]
    lines.append(f"{res['cpu']}, {res['cpus']} CPUs, {res['os']}, {res['rustc']}; commit {res['commit']}. "
                 f"Calibration (scripts/perf_calib.rs) median: one thread {res['calib']['single']:.3f} s, "
                 f"all cores {res['calib']['multi']:.3f} s.")
    notes = []
    if entry is None:
        notes.append(f"No baseline for {platform} yet: this run only records (rebaseline: docs/PLATFORMS.md).")
    else:
        notes.append(f"Baseline: commit {entry.get('commit', '?')}, {entry.get('date', '?')}, "
                     f"{entry.get('runs', '?')} run(s), {entry.get('cpu', '?')}.")
        if not same_cpu:
            notes.append(f"This runner's processor ({res['cpu']}) is not the baseline's: compared for information, "
                         "no warning (rebaseline to add this processor).")
        if entry.get("rustc") and entry["rustc"] != res["rustc"]:
            notes.append(f"Compiler differs from the baseline's ({entry['rustc']}): a shift in every case may be the "
                         "compiler's.")
    if prev:
        notes.append(f"Previous run on main: commit {prev.get('commit', '?')} (run {prev.get('run_id', '?')}), "
                     f"{prev.get('cpu', '?')}.")
    else:
        notes.append("No previous run on main found: a slowdown can be at most `slower?` this time.")
    lines += [""] + ["- " + n for n in notes] + [""]
    lines.append("| case | threads | wall s (median) | normalised | baseline | ratio | tolerance | previous ratio "
                 "| round spread | status |")
    lines.append("|---|---|---|---|---|---|---|---|---|---|")
    annotations = []
    if entry is not None and not same_cpu:
        annotations.append(f"::notice title=perf {platform}::processor {res['cpu']} has no baseline; compared with "
                           f"{entry.get('cpu')} for information only")
    for c in sorted(res["cases"]):
        x = res["cases"][c]
        b = (entry or {}).get("cases", {}).get(c)
        status, ratio, tol, pr = "recorded", None, DEFAULT_TOL, None
        if x["failed"]:
            status = "FAILED"
            annotations.append(f"::warning title=perf {platform} {c}::the case failed or its answers differed "
                               f"between processes ({', '.join(x['fingerprints'])})")
        elif b:
            tol = b.get("tol", DEFAULT_TOL)
            ratio, status = verdict(x["norm"], b, tol)
            # main's previous run, against the baseline of its own processor (runners of one label change
            # processor from run to run; each known processor has its own entry).
            px = (prev or {}).get("cases", {}).get(c)
            pb = plat_entries.get((prev or {}).get("cpu"), {}).get("cases", {}).get(c)
            if px and pb:
                pr = px["norm"] / pb["norm"]
            if status == "slower?":
                if x["spread"] > NOISY:
                    status = "slower? (noisy)"
                elif same_cpu and pr is not None and pr > 1 + tol:
                    status = "REGRESSION"
                    annotations.append(
                        f"::warning title=perf regression {platform} {c}::{c} is {100 * (ratio - 1):.0f} % slower "
                        f"than the baseline (normalised; previous main run {100 * (pr - 1):+.0f} %), tolerance "
                        f"{100 * tol:.0f} %. Job summary and artifact perf-{platform}.")
                elif same_cpu:
                    annotations.append(
                        f"::notice title=perf {platform} {c}::{c} {100 * (ratio - 1):.0f} % slower than the baseline "
                        f"in this run (tolerance {100 * tol:.0f} %); a warning if main's next run agrees")
        cell = lambda v, f: (f % v) if v is not None else "-"
        lines.append(f"| {c} | {x['class']} | {x['wall']:.3f} | {x['norm']:.3f} | "
                     f"{cell(b['norm'] if b else None, '%.3f')} | {cell(ratio, '%.3f')} | {100 * tol:.0f} % | "
                     f"{cell(pr, '%.3f')} | {100 * x['spread']:.0f} % | {status} |")
    lines += ["", "Normalised = wall time / calibration time of the same round (median of the rounds). "
              "`slower?` once is a notice; `REGRESSION` (two main runs in a row, each on a processor the baseline knows) is a "
              "warning. "
              "Never fails the build.", ""]
    md = "\n".join(lines) + "\n"
    res["summary_md"] = md
    json.dump(res, open(os.path.join(out, "result.json"), "w", encoding="utf-8"), indent=1)
    open(os.path.join(out, "summary.md"), "w", encoding="utf-8").write(md)
    if opts.get("--summary"):
        open(opts["--summary"], "a", encoding="utf-8").write(md)
    else:
        sys.stdout.write(md)
    for a in annotations:
        print(a)
    return 0


def rebaseline(args):
    opts, rest = {}, []
    i = 0
    while i < len(args):
        if args[i] in ("--out", "--baseline"):
            opts[args[i]] = args[i + 1]
            i += 2
        else:
            rest.append(args[i])
            i += 1
    if "--out" not in opts or not rest:
        usage()
    files = []
    for r in rest:
        files += glob.glob(os.path.join(r, "**", "result.json"), recursive=True) if os.path.isdir(r) else [r]
    old = {}
    if opts.get("--baseline") and os.path.exists(opts["--baseline"]):
        old = json.load(open(opts["--baseline"], encoding="utf-8"))
    plats = old.get("platforms", {})
    groups = {}
    for f in files:
        r = json.load(open(f, encoding="utf-8"))
        groups.setdefault((r["platform"], r["cpu"]), []).append(r)
    for (plat, cpu), rs in sorted(groups.items()):
        rs.sort(key=lambda r: r.get("run_id", ""))
        cases = {}
        for c in sorted({c for r in rs for c in r["cases"]}):
            xs = [r["cases"][c] for r in rs if c in r["cases"] and not r["cases"][c]["failed"]]
            if not xs:
                continue
            norms = [x["norm"] for x in xs]
            med = statistics.median(norms)
            # The tolerance: 15 %, or wider where this case moved more than that between the baseline's runs or
            # rounds (1.5 x the range between runs, half the round spread) or is short, capped at 40 %.
            between = (max(norms) - min(norms)) / med if len(norms) > 1 else 0.0
            rounds = statistics.median(x["spread"] for x in xs)
            # At least two ticks of the coarsest timer (GNU / BSD time print 10 ms) over the case's time.
            wall = statistics.median(x["wall"] for x in xs)
            tol = min(0.40, max(DEFAULT_TOL, 1.5 * between, 0.5 * rounds, 0.02 / wall if wall > 0 else 0))
            cases[c] = {"norm": round(med, 5), "wall": round(wall, 4),
                        "class": xs[0]["class"], "tol": round(tol, 3), "between_runs": round(between, 4),
                        "round_spread": round(rounds, 4)}
        plats.setdefault(plat, {})[cpu] = {
            "cpu": cpu, "cpus": rs[-1].get("cpus"), "os": rs[-1].get("os"), "rustc": rs[-1].get("rustc"),
            "commit": rs[-1].get("commit"), "runs": len(rs), "run_ids": [r.get("run_id") for r in rs],
            "date": os.environ.get("PERF_DATE") or __import__("datetime").date.today().isoformat(),
            "calib": {"single": statistics.median(r["calib"]["single"] for r in rs),
                      "multi": statistics.median(r["calib"]["multi"] for r in rs)},
            "cases": cases,
        }
    new = {
        "about": "Baseline of the CI speed check (.github/workflows/perf.yml, scripts/perf_ci.py, docs/PLATFORMS.md "
                 "'Speed regressions in CI'): per runner type and processor model, each case's normalised time "
                 "(wall / calibration) and tolerance. Written by `perf_ci.py rebaseline`; committed by hand.",
        "version": 1,
        "platforms": plats,
    }
    with open(opts["--out"], "w", encoding="utf-8", newline="\n") as f:
        json.dump(new, f, indent=1, sort_keys=True)
        f.write("\n")
    for (plat, cpu), rs in sorted(groups.items()):
        print(f"{plat} / {cpu}: {len(rs)} run(s), {len(plats[plat][cpu]['cases'])} cases")
    return 0


def parse(args, names):
    d = {}
    i = 0
    while i < len(args):
        if args[i] in names and i + 1 < len(args):
            d[args[i]] = args[i + 1]
            i += 2
        else:
            usage()
    return d


def usage():
    sys.stderr.write(__doc__)
    sys.exit(2)


if __name__ == "__main__":
    # Windows: Python writes cp1252 and "\r\n" to a pipe; bash would keep the "\r" in what it reads.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    if len(sys.argv) < 3:
        usage()
    cmd = sys.argv[1]
    if cmd == "report":
        sys.exit(report(sys.argv[2:]))
    if cmd == "rebaseline":
        sys.exit(rebaseline(sys.argv[2:]))
    usage()
