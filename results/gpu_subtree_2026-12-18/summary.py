"""Medians of gpu_bench's per-iteration times from bench.sh's runs.txt: CPU, levels (breadth-first GPU), subtree."""
import re, sys, statistics
from collections import defaultdict
t = defaultdict(lambda: defaultdict(list))
info = {}
for line in open(sys.argv[1]):
    m = re.search(r'(\S+) (\S+) (\S+) (levels|subtree): (\d+) iterations; CPU (\S+) ms/iteration .*?GPU (\S+) ms/iteration', line)
    if not m:
        continue
    spot, payoff, storage, kind, iters, cpu, gpu = m.groups()
    key = (spot, payoff, storage, int(iters))
    if cpu != 'NaN':
        t[key]['cpu'].append(float(cpu))
    t[key][kind].append(float(gpu))
    c = re.search(r'cut Cut \{ nodes: (\d+), units: (\d+), top: (\d+), largest: (\d+), terminals: (\d+)', line)
    g = re.search(r'mean gain CPU (\S+) % pot, GPU (\S+) %; OOP EV CPU (\S+), GPU (\S+)', line)
    if c:
        info[key] = c.groups()
    if g:
        t[key]['gain_' + kind].append(g.groups())
print('| spot | payoff | storage | iterations | nodes / terminals | units (top, largest) | CPU ms | levels ms | subtree ms | subtree vs CPU | subtree vs levels | n |')
print('|---|---|---|---|---|---|---|---|---|---|---|---|')
for key, d in t.items():
    med = {k: statistics.median(v) for k, v in d.items() if not k.startswith('gain')}
    n, u, top, big, terms = info.get(key, ('?',) * 5)
    cpu, lv, st = med.get('cpu'), med.get('levels'), med.get('subtree')
    r1 = f'{cpu / st:.2f}x' if cpu and st else ''
    r2 = f'{lv / st:.2f}x' if lv and st else ''
    print(f'| {key[0]} | {key[1]} | {key[2]} | {key[3]} | {n} / {terms} | {u} ({top}, {big}) | {cpu:.4f} | {lv:.4f} | {st:.4f} | {r1} | {r2} | {len(d.get("subtree", []))} |')
print()
print('Agreement (mean gain in % of the pot and OOP EV after the same iterations; CPU, then the GPU path):')
for key, d in t.items():
    for k in ('gain_levels', 'gain_subtree'):
        if d.get(k):
            print(f'- {key[0]} {key[1]} {key[2]} {k[5:]}: ' + '; '.join(f'gain {a} vs {b}, EV {c} vs {e}' for a, b, c, e in d[k][:1]))
