"""How much the recorded results with a rounded ante move: each hand solved with the ante it was played with until
2026-12-24 (0.13 for 0.125, a big blind of 1) and with the exact one.

usage: python3 recorded.py THETA_BIN fuzz|reference|models|raise|sampled     (one part; a minute or two each on 4 cores)

Antes: 0.125bb from every player, from the stack, in every hand here. Chip EV.
"""
import json, os, subprocess, sys, tempfile

THETA, PART = sys.argv[1:3]
HERE = os.path.dirname(os.path.abspath(__file__))
ENV = dict(os.environ, THETA_CACHE="off", THETA_TUNE="off")


def solve(args, op="nash"):
    with tempfile.NamedTemporaryFile("w", suffix=".json") as f:
        json.dump(args, f)
        f.flush()
        r = subprocess.run([THETA, "--json", "call", op, "@" + f.name], capture_output=True, text=True, env=ENV)
    out = json.loads(r.stdout or r.stderr)
    if "error" in out:
        raise SystemExit(out["error"])
    return out


def decisions(out):
    return [n for n in out["nodes"] if n.get("type") == "decision"]


def largest_move(a, b):
    """The largest change of an action's share, in points, over the decisions reached at least 1 % of the time."""
    best = (0.0, "")
    for x, y in zip(decisions(a), decisions(b)):
        if x.get("reached", 1) is not None and x.get("reached", 1) < 0.01:
            continue
        for p, q in zip(x["actions"], y["actions"]):
            best = max(best, (100 * abs(p["frequency"] - q["frequency"]), f"{x['seat']} after {x['path']}, {q['action']}"))
    return best


def both(hand):
    return solve(dict(hand, ante=0.13)), solve(dict(hand, ante=0.125))


def show(name, old, new):
    print(f"\n## {name}")
    print("EV (bb), ante 0.13:  ", " ".join(f"{x:.3f}" for x in old["ev"]))
    print("EV (bb), ante 0.125: ", " ".join(f"{x:.3f}" for x in new["ev"]))
    first = [[a["frequency"] for a in decisions(o)[0]["actions"]][-1] for o in (old, new)]
    print(f"first seat's last action (the all-in): {100 * first[0]:.2f} % -> {100 * first[1]:.2f} % of the time")
    move, where = largest_move(old, new)
    print(f"largest move of an action's share: {move:.2f} points ({where})")


def hand(stacks, **more):
    return dict({"stacks": stacks, "big_blind": 1, "small_blind": 0.5, "equity": {"model": "chip_ev"}}, **more)


if PART == "fuzz":
    show("preflop_fuzz_2026-12-24: 8-handed 10bb, max_active 2, 300 iterations", *both(hand([10] * 8, max_active=2, iterations=300)))
elif PART == "reference":
    show("mc_cache_2026-12-14: 6-handed 10bb, the enumerated reference, 2,000 iterations", *both(hand([10] * 6, max_active=3, iterations=2000)))
elif PART == "models":
    # As recorded on 2026-12-15, before the bunching effect was on by default.
    six = hand([12] * 6, iterations=300, bunching="none")
    old, new = both(six)
    show("models_2026-12-15 E2: 6-handed 12bb, no model", old, new)
    for o in (old, new):
        first_in = next(n for n in decisions(o) if n["path"] == "[F, F, F]")
        print(f"BU first in: all-in {100 * first_in['actions'][-1]['frequency']:.2f} % of the time")
    show("models_2026-12-15 E2: BU maniac, nodelocked", *both(dict(six, models={"seats": {"BU": "maniac"}})))
    old, new = both(dict(six, models={"seats": {"BU": "maniac"}, "hero": "BB", "trust": 0.5}))
    show("models_2026-12-15 E2: BU maniac, trust 50 %, hero BB", old, new)
    for o in (old, new):
        r = o["models"]["trust_readout"]
        print("trust readout for the BB:", " ".join(f"{k} {r[k]:.3f}" for k in ("ev_vs_read", "ev_vs_mix", "ev_vs_adapting")))
elif PART == "raise":
    pop = json.load(open(os.path.join(HERE, "../models_raise_2026-12-15/vault_population.json")))["profile"]
    four = hand([25] * 4, iterations=200, bunching="none", tree={"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [0, 1, 0]})
    old, new = both(dict(four, models={"seats": {"BB": pop}}))
    print("## models_raise_2026-12-15: 4-handed 25bb, the BB plays the population model: fold / call / raise / all-in")
    for x, y in zip(old["models"]["nodes"], new["models"]["nodes"]):
        f = [[100 * n["frequencies"].get(k, 0) for k in ("fold", "call", "raise", "allin")] for n in (x, y)]
        print(f"{y['path']:28} " + " / ".join(f"{v:.1f}" for v in f[0]) + "  ->  " + " / ".join(f"{v:.1f}" for v in f[1]))
    show("the other seats", old, new)
else:
    # Octopi's 8-max 20bb tree script, flops checked down: the preflop part of octopi20, realize, realize2 and leafnet.
    base = json.load(open(os.path.join(HERE, "../realize_2026-12-14/checkdown20.args.json")))
    runs = {}
    for ante in (0.13, 0.125):
        for seed in (1, 2):
            args = dict(base, ante=ante, seed=seed, iterations=int(os.environ.get("DEALS", "6000000")))
            args["threads"] = 0
            args["nodes"] = {"depth": 0, "open": ["[" + ", ".join(["F"] * k) + "]" for k in range(7)]}
            runs[ante, seed] = solve(args)
    print(f"{'first in':10} {'ante 0.13':>18} {'ante 0.125':>18}   (raises and all-ins, % of the time; two seeds)")
    for i, seat in enumerate(runs[0.13, 1]["seats"][:7]):
        cell = lambda ante: " ".join(f"{100 * sum(a['frequency'] for a in runs[ante, s]['nodes'][i]['actions'] if a['action'].startswith('R')):.2f}" for s in (1, 2))
        print(f"{seat:10} {cell(0.13):>18} {cell(0.125):>18}")
    for (ante, seed), o in runs.items():
        print(f"ante {ante}, seed {seed}: EV (bb)", " ".join(f"{x:.3f}" for x in o["ev"]))
