#!/usr/bin/env python3
"""One postflop_report against a player model per case and storage, each in a fresh process: EVs, exploitabilities,
iterations, seconds and the peak memory (VmHWM as wait4 reports it) against the plan.

  python3 measure.py THETA_BIN CASES.json OUT.jsonl [--storages f32,compact_avg,compact] [--jobs 2] [--threads 2] [--only RE]

A case: {"id", "group", "spot": {...}, "flop", "model": {...}, "player", "aggressor"}. No ante unless the case says so: the
pot is the money in the middle at the root. Runs already in OUT.jsonl are skipped, so a run can go on."""
import argparse, json, os, re, subprocess, sys, tempfile, threading, queue

ap = argparse.ArgumentParser()
ap.add_argument("bin"); ap.add_argument("cases"); ap.add_argument("out")
ap.add_argument("--storages", default="f32,compact_avg,compact")
ap.add_argument("--jobs", type=int, default=2)
ap.add_argument("--threads", type=int, default=2)
ap.add_argument("--only", default="")
a = ap.parse_args()
env = dict(os.environ, THETA_CACHE="off", THETA_TUNE="off")
done = set()
if os.path.exists(a.out):
    done = {(r["id"], r["storage_asked"]) for r in map(json.loads, open(a.out))}
work, lock = queue.Queue(), threading.Lock()
for c in json.load(open(a.cases)):
    if re.search(a.only, c["id"]):
        for s in a.storages.split(","):
            if (c["id"], s) not in done:
                work.put((c, s))


def run(c, storage):
    spot = dict(c["spot"], threads=a.threads)
    # "auto:MB" leaves the choice to the solve under that limit; "tight" is f32 at a third of the accuracy.
    if storage.startswith("auto:"):
        spot["memory_mb"] = float(storage[5:])
    elif storage == "tight":
        spot.update(storage="f32", accuracy=spot["accuracy"] / 3)
    elif storage == "f32_dcfr+":  # compact_avg's algorithm (DCFR+ with its average) without its rounding
        spot.update(storage="f32", **{"cfr_variant": "dcfr+"})
    elif storage == "compact_avg_tight":
        spot.update(storage="compact_avg", accuracy=spot["accuracy"] / 3)
    else:
        spot["storage"] = storage
    args = {"spot": spot, "flops": [c["flop"]], "refresh": True, "lead_raise": "", "device": "cpu",
            "villain_model": {"model": c["model"], "player": c.get("player", "ip"), "aggressor": c.get("aggressor", "none")}}
    if "trust" in c:
        args["villain_model"]["trust"] = c["trust"]
    with tempfile.NamedTemporaryFile("w", suffix=".json") as f, tempfile.TemporaryFile("w+") as out, tempfile.TemporaryFile("w+") as err:
        json.dump(args, f); f.flush()
        p = subprocess.Popen([a.bin, "--json", "call", "postflop_report", "@" + f.name], stdout=out, stderr=err, env=env)
        _, status, ru = os.wait4(p.pid, 0)
        p.returncode = status
        out.seek(0); err.seek(0)
        text, etext = out.read(), err.read()
        plan = None
        json.dump(dict(args, estimate_only=True), open(f.name, "w"))
        e = subprocess.run([a.bin, "--json", "call", "postflop_report", "@" + f.name], capture_output=True, text=True, env=env)
        try:
            plan = json.loads(e.stdout)["estimate"]
        except Exception:
            pass
    row = {"id": c["id"], "group": c["group"], "storage_asked": storage, "peak_mb": round(ru.ru_maxrss * 1024 / 1e6, 1)}
    if plan:
        row.update(plan_mb=round(plan["memory_bytes"] / 1e6, 1), plan_storage=plan["storage"], hands=plan["hands"])
    try:
        x = json.loads(text)["flops"][0]
    except Exception:
        return dict(row, error=(text + etext)[-400:])
    v = x["villain_model"]; again = v["solved_again"]
    row.update(storage=x["storage"], oop_ev=x["oop"]["ev"], ip_ev=x["ip"]["ev"], expl=x["exploitability_pct"], expl_again=again["exploitability_pct"],
               iterations=x["iterations"], iterations_again=again["iterations"], seconds=x["seconds"], fitted_to=v.get("fitted_to"),
               sizes_from_noise=v.get("sizes_from_noise"),
               ip_after_check={b["key"]: b["frequency"] for b in x["ip"]["actions_after_check"] or []}, oop={b["key"]: b["frequency"] for b in x["oop"]["actions"]})
    return row


def worker():
    while True:
        try:
            c, s = work.get_nowait()
        except queue.Empty:
            return
        r = run(c, s)
        with lock:
            with open(a.out, "a") as f:
                f.write(json.dumps(r) + "\n")
            print(r["id"], s, r.get("oop_ev"), r.get("seconds"), r.get("peak_mb"), r.get("plan_mb"), (r.get("error") or "")[-160:], flush=True)


ts = [threading.Thread(target=worker) for _ in range(a.jobs)]
[t.start() for t in ts]; [t.join() for t in ts]
