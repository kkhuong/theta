"""Pool player models in theta's profile format (docs/reference/models.md, version 1 fields) from handhq.py counters.
snake -I models.py <pickle> <out dir>
One model per (table type, stake band); spots under 20 decisions are left out (equilibrium), as model_from_vault does."""
import sys, os, json, pickle
from collections import Counter

d = pickle.load(open(sys.argv[1], 'rb'))
out = sys.argv[2]
C = d['C']
os.makedirs(out, exist_ok=True)
MIN_N = 20
BANDS = {'25-50NL': (25, 50), '100-200NL': (100, 200), '400-1000NL': (400, 1000)}
POSMAP = {'U9': 'EP', 'U8': 'EP', 'U7': 'EP', 'EP': 'EP'}


def num(a, n):
    return {'value': round(a / n, 4), 'evidence': 'measured', 'n': n}


for tt in ('6max', 'FR'):
    for band, (lo, hi) in BANDS.items():
        A = Counter()
        hands = 0
        for k, v in C.items():
            G = k[0]
            if G[2] == tt and lo <= G[1] <= hi:
                A[k[1:]] += v
                if k[1] == 'hands':
                    hands += v
        if hands < 10000:
            continue
        pre = {}
        acts = Counter()
        sizes = Counter()
        for k, v in A.items():
            if k[0] == 'pf':
                _, spot, pos, extra, act = k
                acts[(POSMAP.get(pos, pos), spot, act)] += v
            elif k[0] == 'pfsize' and k[1] == 'rfi':
                sizes[(POSMAP.get(k[2], k[2]), k[3])] += v
        for (pos, spot, act), n in list(acts.items()):
            if act != 'n' or n < MIN_N:
                continue
            e = {a: num(acts[(pos, spot, a)], n) for a in ('fold', 'call', 'raise', 'allin')}
            if spot == 'rfi':
                hs = sorted((s, c) for (p, s), c in sizes.items() if p == pos)
                tot = sum(c for _, c in hs)
                acc = 0
                for s, c in hs:
                    acc += c
                    if acc >= tot / 2:
                        e['raise_to_bb'] = s
                        break
            pre.setdefault(pos, {})[spot] = e
        post = {}
        for stn in ('flop', 'turn', 'river'):
            def cnt(spot, act):
                return sum(v for k, v in A.items() if k[0] == 'po' and k[1] == stn and k[2] == spot and k[-1] == act)
            e = {}
            for key, spot, act in (('cbet', 'cbet', 'bet'), ('lead', 'lead', 'bet'), ('stab', 'stab', 'bet'),
                                   ('fold_to_bet', 'vs_bet', 'fold'), ('raise_vs_bet', 'vs_bet', 'raise'),
                                   ('fold_to_raise', 'vs_raise', 'fold'), ('reraise', 'vs_raise', 'raise')):
                n = cnt(spot, 'n')
                if n >= MIN_N:
                    e[key] = num(cnt(spot, act), n)
            hs = sorted((k[3], v) for k, v in A.items() if k[0] == 'bsize' and k[1] == stn)
            tot = sum(v for _, v in hs)
            acc = 0
            for s, v in hs:
                acc += v
                if acc >= tot / 2:
                    e['bet_size_pct'] = s + 2.5   # 5-point bucket midpoint
                    break
            post[stn] = e
        name = f'handhq2009_{tt}_{band}'
        model = {
            'name': name,
            'description': f'Pool of HandHQ July 2009 online cash NLHE, {tt} tables without antes, {band}, all sites in '
                           f'that band; {hands:,} hands. 2009 cash, rake, mixed stack depths, no antes: a study '
                           f'reference, not a 2026 MTT read.',
            'kind': 'custom',
            'preflop': pre,
            'postflop': post,
            'source': {'phh': {'dataset': 'PHH dataset v2, data/handhq', 'hands': hands, 'table_type': tt,
                               'stakes': band, 'min_n': MIN_N}},
        }
        json.dump(model, open(os.path.join(out, name + '.json'), 'w'), indent=1)
        print(name, hands, len(pre), 'positions')
