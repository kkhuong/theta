"""The VAULT population model on the big blind, with and without raise corrections.
Usage: snake apply.py path/to/theta   (run by run.sh; writes apply_*.json and prints tables)
Chip EV. Heads-up: BB ante 1bb posted by the big blind before the blind, from the stack (bb_ante_first).
Four-handed: ante 0.125bb from every player (regular), from the stack."""
import json, os, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
theta = sys.argv[1]
pop = json.load(open(os.path.join(here, "vault_population.json")))["profile"]
plain = {k: v for k, v in pop.items() if k not in ("corrections", "version")}
env = dict(os.environ, THETA_CACHE="off")


def nash(args):
    r = subprocess.run([theta, "--json", "call", "nash", json.dumps(args)], capture_output=True, text=True, env=env)
    j = json.loads(r.stdout or r.stderr)
    if "error" in j:
        raise SystemExit(f"{args}: {j['error']}")
    return j


def hu(stack, sizes):
    return {"stacks": [stack, stack], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
            "equity": {"model": "chip_ev"}, "iterations": 300,
            "tree": {"type": "simple", "preflop_sizes": sizes, "allowed_flats_per_raise": [1, 1, 0]}}


def four(stack):
    return {"stacks": [stack] * 4, "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "equity": {"model": "chip_ev"},
            "iterations": 200, "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [0, 1, 0]}}


rows = []
cases = [("HU 12bb", hu(12, ["2bb", "all-in"])), ("HU 20bb", hu(20, ["2bb", "3bb", "all-in"])), ("HU 40bb", hu(40, ["2bb", "3bb", "all-in"])),
         ("4-max 25bb", four(25))]
for name, base in cases:
    out = {}
    for label, model in (("corrected", pop), ("plain", plain)):
        a = dict(base, models={"seats": {"BB": model}})
        out[label] = nash(a)["models"]
    with open(os.path.join(here, f"apply_{name.replace(' ', '_').replace('-', '')}.json"), "w") as f:
        json.dump(out, f, indent=1)
    by_path = {n["path"]: n for n in out["plain"]["nodes"]}
    for n in out["corrected"]["nodes"]:
        c = n.get("correction")
        if not c:
            continue
        p = by_path.get(n["path"], {})
        rows.append({"case": name, "path": n["path"], "spot": n["spot"], "situation": c["situation"], "cell": c.get("cell"),
                     "evidence": c["evidence"], "n": c.get("n"), "plain": p.get("frequencies"), "corrected": n["frequencies"]})
with open(os.path.join(here, "apply_summary.json"), "w") as f:
    json.dump(rows, f, indent=1)
pct = lambda d, k: f"{100 * d.get(k, 0):.1f}" if d else "-"
print("| case | BB faces | spot | cell (n) | fold | call | raise | all-in |")
print("|---|---|---|---|---|---|---|---|")
for r in rows:
    s = r["situation"]
    cell = " · ".join(x for x in (r["cell"] or {}).values() if x != "*") or "fallback"
    faced = f"{s['raiser']} to {s['faced_bb']}bb ({s['faced_pct']}%)"
    acts = [f"{pct(r['plain'], k)} → {pct(r['corrected'], k)}" if k in (r["corrected"] or {}) else "-" for k in ("fold", "call", "raise", "allin")]
    print(f"| {r['case']} | {faced} | {r['spot']} | {cell} ({r['n'] or '-'}) | " + " | ".join(acts) + " |")
