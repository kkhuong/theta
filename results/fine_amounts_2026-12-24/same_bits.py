"""Hands that hundredths of a chip hold: the same answer, byte for byte, from two builds of theta (before and after).

usage: python3 same_bits.py THETA_BEFORE THETA_AFTER [HANDS]

Random hands with 2 to 6 players, both engines, chip EV, rake, ICM, bounties, satellites, FGS; antes of 0, 0.1, 0.25 and 1bb
from every player or as a big-blind ante, from the stack; big blind 1, 25 or 100. Saved Monte Carlo hands are compared as files.
"""
import json, os, random, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

BINS, COUNT = sys.argv[1:3], int(sys.argv[3]) if len(sys.argv) > 3 else 200
ENV = dict(os.environ, THETA_CACHE="off", THETA_TUNE="off", THETA_THREADS="1")
TIMES = {"seconds", "elapsed_ms", "ms", "memory", "run", "saved"}


def strip(v):
    if isinstance(v, dict):
        return {k: strip(x) for k, x in v.items() if k not in TIMES}
    return [strip(x) for x in v] if isinstance(v, list) else v


def hand(seed):
    d = random.Random(seed)
    n, bb = d.randint(2, 6), d.choice([1, 25, 100])
    x = lambda bbs: round(bbs * bb, 2)
    bounty = d.choice([None, {"type": "knockout", "amount": 7.5}, {"type": "progressive", "bounties": [2.5 * k for k in range(n)]}])
    model = d.choice([
        {"model": "chip_ev"}, {"model": "chip_ev", "rake": {"fraction": 0.05, "cap": x(3)}},
        {"model": "icm", "payouts": [50, 30, 20], "bounty": bounty},
        {"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [x(40.1), x(12.3)], "bounty": bounty},
        {"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40]},
        {"model": "fgs", "payouts": [50, 30, 20], "next_level": {"at_depth": 1, "big_blind": x(2), "small_blind": x(1), "ante": x(0.25)}},
    ])
    a = {"stacks": [x(d.choice([0.3, 1, 2.5, 7.99, 10, 20, 50.25, 200])) for _ in range(n)], "big_blind": bb, "small_blind": x(0.5),
         "ante": x(d.choice([0, 0.1, 0.25, 1])), "ante_type": d.choice(["regular", "bb_blind_first", "bb_ante_first"]),
         "splash": x(d.choice([0, 0, 2.5])), "equity": model, "full": True, "max_active": 2,
         "tree": d.choice([{"type": "push_fold"}, {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "all-in"], "allowed_flats_per_raise": [1, 1]},
                           {"type": "general", "max_bet": x(30)}])}
    if d.random() < 0.5 or a["tree"]["type"] != "push_fold":
        a.update(engine="monte_carlo", iterations=400, threads=1, seed=seed + 1)
    else:
        a.update(iterations=6)
    return a


def answer(binary, args, folder, name):
    if args.get("engine") == "monte_carlo":
        args = dict(args, save=os.path.join(folder, name + ".theta"))
    r = subprocess.run([binary, "--json", "call", "nash", json.dumps(args)], capture_output=True, text=True, env=ENV)
    out = strip(json.loads(r.stdout or r.stderr))
    file = args.get("save")
    data = open(file, "rb").read() if file and os.path.exists(file) else b""
    return json.dumps(out), data, "error" in out


def check(seed):
    with tempfile.TemporaryDirectory() as folder:
        a = hand(seed)
        (x, f, bad), (y, g, _) = (answer(b, a, folder, str(i)) for i, b in enumerate(BINS))
        return seed, x == y, f == g, bad, bool(f)


with ThreadPoolExecutor(max(1, (os.cpu_count() or 2) - 1)) as pool:
    rows = list(pool.map(check, range(COUNT)))
print(f"{COUNT} hands: {sum(r[3] for r in rows)} refused by both alike, {sum(r[4] for r in rows)} saved")
print("different answers:", [r[0] for r in rows if not r[1]], " different files:", [r[0] for r in rows if not r[2]])
