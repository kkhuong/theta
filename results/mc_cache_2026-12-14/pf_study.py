# Small variance study that needs little memory: 6-max 10bb push/fold, ChipEV, SB 0.5 / BB 1, ante 0.125 bb from every
# player ("regular": from the stack), at most 3 players per pot. Reference: the enumerated engine (exact all-in
# equities, the same game). Monte Carlo with 1 and 8 runouts, several seeds and deal counts, 3 threads.
# usage: snake pf_study.py THETA_BIN
import json, subprocess, sys, time, statistics as st, os
bin_ = sys.argv[1]
base = {"stacks": [10] * 6, "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "ante_type": "regular",
        "equity": {"model": "chip_ev"}, "max_active": 3, "full": True, "cache": False}
w = json.load(open('class_weights.json'))
env = dict(os.environ, THETA_CACHE='off')

def run(args):
    t = time.time()
    out = subprocess.run([bin_, 'call', '--json', 'nash', json.dumps(args)], capture_output=True, text=True, env=env, check=True)
    d = json.loads(out.stdout)
    nodes = {n['path']: n for n in d['nodes'] if n.get('type') == 'decision'}
    return nodes, time.time() - t

def dist(ref, run_):
    num = den = 0.0
    for p, r in ref.items():
        if p not in run_:
            continue
        reach = r.get('reach', None)
        a = {x['action']: x['strategy'] for x in r['actions']}
        b = {x['action']: x['strategy'] for x in run_[p]['actions']}
        tv = sum(w[c] * sum(abs(a[k][c] - b[k][c]) for k in a if k in b) / 2 for c in range(169)) / sum(w)
        wt = run_[p]['visits']
        num += wt * tv; den += wt
    return 100 * num / den

ref, _ = run(dict(base, engine='enumerated', iterations=2000))
rows = []
DEALS = [int(x) for x in os.environ.get("DEALS", "1000000,3000000,10000000").split(",")]
RUNOUTS = [int(x) for x in os.environ.get("RUNOUTS", "1,8").split(",")]
for deals in DEALS:
    for r in RUNOUTS:
        ds, ts = [], []
        for seed in [1, 2, 3, 4]:
            nodes, t = run(dict(base, engine='monte_carlo', iterations=deals, seed=seed, runouts=r, threads=3))
            ds.append(dist(ref, nodes)); ts.append(t)
        rows.append((deals, r, st.mean(ds), st.stdev(ds), st.median(ts)))
        print(f'| {deals/1e6:.0f}M | {r} | {st.mean(ds):.3f} ± {st.stdev(ds):.3f} | {st.median(ts):.1f} |', flush=True)
