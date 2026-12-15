# Noise of Monte Carlo preflop solves: key frequencies across seeds, and the distance of every first decision
# (paths of at most 7 actions: each player's first decision) to a reference run.
# usage: snake analyze.py REF.json LABEL=f1.json,f2.json,... [LABEL=...]
# Distance of a node = mean over hand classes (weighted by combos) of the total-variation distance between the two
# strategies (half the L1 distance, in points); a run's distance = mean over nodes weighted by the reference's visits,
# nodes reached in at least 0.5% of the reference's deals.
import json, sys, statistics as st, itertools

def combos(c):
    # theta's class order: 13 pairs? Read from weight of the class name instead.
    return None

def load(path):
    d = json.load(open(path))
    out = {}
    for n in d['nodes']:
        if n.get('type') != 'decision' or n.get('street') != 0:
            continue
        p = n['path'][1:-1]
        k = 0 if p == '' else p.count(',') + 1 if False else len([x for x in p.split(', ') if x])
        out[n['path']] = {'visits': n['visits'], 'depth': k, 'freq': {a['action']: a['frequency'] for a in n['actions']},
                          'strategy': {a['action']: a['strategy'] for a in n['actions']}}
    return d['iterations'], out

CLASSW = None
def classw(names_len):
    global CLASSW
    if CLASSW is None:
        CLASSW = json.load(open('class_weights.json'))
    return CLASSW

def tv(a, b, w):
    tot = 0.0
    for c in range(169):
        s = sum(abs(a[x][c] - b[x][c]) for x in a if x in b) / 2
        tot += w[c] * s
    return 100 * tot / sum(w)

def distance(ref, run, w, nref):
    num = den = 0.0
    for path, r in ref.items():
        if r['depth'] > 7 or r['visits'] < 0.005 * nref or path not in run:
            continue
        num += r['visits'] * tv(r['strategy'], run[path]['strategy'], w)
        den += r['visits']
    return num / den

def keys(n):
    # Spots by seat for an n-max table (n-1 = BB, n-2 = SB, n-3 = BTN).
    p = lambda acts: '[' + ', '.join(acts) + ']'
    F = ['F']
    k = [('UTG open', p([]), 'R2')]
    if n >= 8:
        k.append(('HJ open', p(F * 3), 'R2'))
    k += [('CO open', p(F * (n - 4)), 'R2'), ('BTN jam', p(F * (n - 3)), 'R19.87'), ('BTN raise', p(F * (n - 3)), 'R2'),
          ('SB jam', p(F * (n - 2)), 'R19.87'), ('SB raise', p(F * (n - 2)), 'R2.8'), ('SB limp', p(F * (n - 2)), 'C0.5'),
          ('BB vs UTG open: call', p(['R2'] + F * (n - 2)), 'C'),
          ('BB vs CO open: call', p(F * (n - 4) + ['R2', 'F', 'F']), 'C'),
          ('BB vs BTN open: call', p(F * (n - 3) + ['R2', 'F']), 'C'),
          ('SB vs BTN jam: call', p(F * (n - 3) + ['R19.87']), 'C'),
          ('BB vs BTN jam: call', p(F * (n - 3) + ['R19.87', 'F']), 'C'),
          ('BB vs SB jam: call', p(F * (n - 2) + ['R19.87']), 'C')]
    return k

def key(run, path, act):
    n = run.get(path)
    if not n:
        return float('nan')
    return 100 * sum(f for a, f in n['freq'].items() if a == act or (act == 'C' and a.startswith('C')))

w = json.load(open('class_weights.json'))
nref, ref = load(sys.argv[1])
KEY = keys(json.load(open(sys.argv[1]))['seats'].__len__())
groups = []
for g in sys.argv[2:]:
    label, files = g.split('=')
    groups.append((label, [load(f) for f in files.split(',')]))
print('| spot | ' + ' | '.join(f'{l} mean ± sd' for l, _ in groups) + ' | reference |')
print('|---|' + '---|' * len(groups) + '---|')
for name, path, act in KEY:
    cells = []
    for _, runs in groups:
        v = [key(r, path, act) for _, r in runs]
        cells.append(f'{st.mean(v):.1f} ± {st.stdev(v):.2f}' if len(v) > 1 else f'{v[0]:.1f}')
    print(f'| {name} | ' + ' | '.join(cells) + f' | {key(ref, path, act):.1f} |')
print()
print('| group | mean SD of the key frequencies (points) | distance to reference (points, per run) | mean | pairwise distance between seeds |')
print('|---|---|---|---|---|')
for label, runs in groups:
    sds = [st.stdev([key(r, p, a) for _, r in runs]) for _, p, a in KEY] if len(runs) > 1 else [float('nan')]
    ds = [distance(ref, r, w, nref) for _, r in runs]
    pw = [distance(a, b, w, a_n) for (a_n, a), (_, b) in itertools.combinations(runs, 2)]
    print(f'| {label} | {st.mean(sds):.2f} | {", ".join(f"{x:.2f}" for x in ds)} | {st.mean(ds):.2f} | {st.mean(pw) if pw else float("nan"):.2f} |')
