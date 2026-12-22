"""Pluribus extras: exact bet-size menu, hand-group tables (theta's groups), per-node hand lists.
snake -I pluribus_extra.py <pluribus dir> <out dir>"""
import sys, os, json
from collections import defaultdict, Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import phhlib as L
from handhq import group
root, out = sys.argv[1], sys.argv[2]
hands = []
for dp, dn, fn in os.walk(root):
    for f in fn:
        if f.endswith('.phh'):
            h = L.parse(open(os.path.join(dp, f)).read()); H = L.replay(h); H.names = h['players']; hands.append(H)
who = lambda H, i: 'Pluribus' if H.names[i] == 'Pluribus' else 'Humans'
# 1. postflop size menu (bets and raises, % pot rounded to 1%)
menu = defaultdict(Counter)
for H in hands:
    for d in H.decs:
        if d.st and d.act == 'b':
            menu[(who(H, d.p), d.st)][round(100 * d.amt / d.pot)] += 1
rows = []
for (w, st), c in sorted(menu.items()):
    tot = sum(c.values())
    top = c.most_common(8)
    rows.append((w, ['flop', 'turn', 'river'][st - 1], tot, ' '.join(f'b{s}:{round(100*k/tot)}%' for s, k in top)))
with open(os.path.join(out, 'pluribus_size_menu.csv'), 'w') as f:
    f.write('who,street,bets,top sizes (b% pot : share of bets)\n')
    for r in rows: f.write(','.join(map(str, r)) + '\n')
for r in rows: print(r)
# 2. groups and hand lists for key nodes
POST = ['SB', 'BB', 'LJ', 'HJ', 'CO', 'BTN']
grp = defaultdict(Counter); cls = defaultdict(Counter)
for H in hands:
    opener = None
    for d in H.decs:
        if d.st: break
        pos = H.pos[d.p]; hc = L.hand_class(H.hole[d.p]); w = who(H, d.p)
        a = 'fold' if d.act == 'f' else ('call' if d.act in ('x', 'c') else 'raise')
        if d.spot == 'rfi': node = ('RFI', pos)
        elif d.spot == 'vs_open' and not d.ncall: node = ('vs open (no callers)', pos + ' vs ' + opener)
        elif d.spot == 'vs_3bet': node = ('opener vs 3-bet', pos)
        else: node = None
        if node:
            for nn in (node, (node[0], 'any') if node[0] != 'RFI' else node):
                grp[(w,) + nn + (group(hc),)][a] += 1
                cls[(w,) + nn + (hc,)][a] += 1
        if d.act == 'r' and d.nr == 0: opener = pos
G = ['pair', 'suited_ace', 'offsuit_ace', 'suited_broadway', 'offsuit_broadway', 'suited_connector', 'suited_other', 'offsuit_other']
with open(os.path.join(out, 'pluribus_preflop_by_group.csv'), 'w') as f:
    f.write('who,node,seat,group,n,fold_pct,call_or_limp_pct,raise_pct\n')
    for k in sorted(grp):
        c = grp[k]; n = sum(c.values())
        f.write(','.join(map(str, k)) + f',{n},{round(100*c["fold"]/n,1)},{round(100*c["call"]/n,1)},{round(100*c["raise"]/n,1)}\n')
def lst(w, node, seat, act, lo, minn=2):
    o = []
    for hc in L.grid_order():
        c = cls.get((w, node, seat, hc))
        if not c: continue
        n = sum(c.values())
        if n >= minn and 100 * c[act] / n >= lo: o.append(hc)
    return o
res = {}
for seat in ['BB vs BTN', 'BB vs CO', 'BB vs SB', 'SB vs BTN', 'BB vs LJ']:
    res[seat] = {a: ' '.join(lst('Pluribus', 'vs open (no callers)', seat, a, 50)) for a in ('raise', 'call', 'fold')}
res['opener vs 3-bet any'] = {a: ' '.join(lst('Pluribus', 'opener vs 3-bet', 'any', a, 50)) for a in ('raise', 'call', 'fold')}
json.dump(res, open(os.path.join(out, 'pluribus_hand_lists.json'), 'w'), indent=1)
for k, v in res.items(): print(k, v)
# 3. results by position, and "first to bet" frequency per street
pos_res = defaultdict(lambda: [0.0, 0])
for H in hands:
    for i in range(6):
        k = (who(H, i), H.pos[i]); pos_res[k][0] += H.profit[i] / 100.0; pos_res[k][1] += 1
with open(os.path.join(out, 'pluribus_bb100_by_position.csv'), 'w') as f:
    f.write('who,pos,hands,bb_per_100\n')
    for k in sorted(pos_res):
        s, n = pos_res[k]; f.write(f'{k[0]},{k[1]},{n},{round(s / n * 100, 1)}\n'); print(k, n, round(s / n * 100, 1))
first = defaultdict(Counter)
for H in hands:
    for d in H.decs:
        if d.st and d.nr == 0:
            first[(who(H, d.p), d.st, d.spot)][d.act] += 1
            first[(who(H, d.p), d.st, 'any')][d.act] += 1
for k in sorted(first):
    c = first[k]; n = sum(c.values()); print('first-in bet', k, n, round(100 * c['b'] / n, 1))
