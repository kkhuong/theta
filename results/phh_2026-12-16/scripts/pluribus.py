"""Pluribus 10,000-hand study: full-information strategy tables, Pluribus vs the human pros.

snake -I pluribus.py <pluribus data dir> <out dir>
Every hand is read (no sampling). Writes CSVs + summary.json into <out dir>.
"""
import sys, os, json, random, statistics as stat
from collections import defaultdict
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import phhlib as L

root, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
BB = 100.0
POS6 = ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB']
POST = ['SB', 'BB', 'LJ', 'HJ', 'CO', 'BTN']

hands = []
skipped = defaultdict(int)
files = []
for dp, dn, fn in os.walk(root):
    for f in fn:
        if f.endswith('.phh'):
            files.append(os.path.join(dp, f))
files.sort()
for fp in files:
    with open(fp) as fh:
        h = L.parse(fh.read())
    H = L.replay(h)
    if H is None or not H.ok:
        skipped['unreadable'] += 1
        continue
    if H.n != 6:
        skipped['not 6 players'] += 1
        continue
    H.names = h['players']
    H.file = os.path.relpath(fp, root)
    # consistency: a folder's loss equals what it put in
    for k in range(6):
        if H.folded[k] and abs(H.profit[k] + H.contrib[k]) > 1e-6:
            skipped['profit mismatch'] += 1
            break
    hands.append(H)

who = lambda H, i: 'Pluribus' if H.names[i] == 'Pluribus' else 'Humans'


class C:
    """counter of actions per key"""
    def __init__(self):
        self.d = defaultdict(lambda: defaultdict(int))
        self.sz = defaultdict(list)

    def add(self, key, act, size=None):
        self.d[key][act] += 1
        self.d[key]['n'] += 1
        if size is not None:
            self.sz[key].append(size)


def pct(a, b):
    return round(100.0 * a / b, 1) if b else None


def med(xs):
    return round(stat.median(xs), 2) if xs else None


def write_csv(name, header, rows):
    with open(os.path.join(out, name), 'w') as f:
        f.write(','.join(header) + '\n')
        for r in rows:
            f.write(','.join('' if v is None else str(v) for v in r) + '\n')


def act_pf(d):
    if d.act == 'f':
        return 'fold'
    if d.act in ('x', 'c'):
        return 'call'
    return 'allin' if d.allin else 'raise'


# ------------------------------------------------------------------ preflop
pre = C()           # (who, spot, pos, extra)
cls = C()           # (who, spot, pos, extra, class)
sizes_raw = defaultdict(list)
for H in hands:
    open_pos = None
    tb_pos = None
    for d in H.decs:
        if d.st != 0:
            break
        w = who(H, d.p)
        pos = H.pos[d.p]
        hc = L.hand_class(H.hole[d.p])
        a = act_pf(d)
        extra = ''
        size = None
        if d.spot == 'rfi':
            if a == 'call':
                a = 'limp'
            if d.act == 'r':
                size = d.to / BB
        elif d.spot == 'vs_open':
            extra = open_pos + ('+callers' if d.ncall else '')
            if d.act == 'r':
                size = d.to / BB
                sizes_raw[(w, '3bet_x_open', pos)].append(d.to / d.face_to)
        elif d.spot == 'vs_3bet':
            extra = 'IP 3-bettor' if POST.index(tb_pos) > POST.index(pos) else 'OOP 3-bettor'
            if d.act == 'r':
                size = d.to / BB
                sizes_raw[(w, '4bet_x_3bet', '')].append(d.to / d.face_to)
        elif d.spot in ('vs_4bet', 'cold_vs_3bet', 'vs_limp', 'limp_vs_raise', 'call_vs_raise'):
            if d.act == 'r':
                size = d.to / BB
        pre.add((w, d.spot, pos, extra), a, size)
        pre.add((w, d.spot, 'any', ''), a, size)
        if d.spot == 'vs_open':
            pre.add((w, d.spot, pos, 'any'), a, size)
        if hc:
            cls.add((w, d.spot, pos, extra), a + ('' if a != 'allin' else ''), None)
            cls.d[(w, d.spot, pos, extra, hc)][a] += 1
            cls.d[(w, d.spot, pos, extra, hc)]['n'] += 1
            if d.spot == 'vs_open':
                cls.d[(w, d.spot, pos, 'any', hc)][a] += 1
                cls.d[(w, d.spot, pos, 'any', hc)]['n'] += 1
        if d.act == 'r':
            if d.nr == 0:
                open_pos = pos
            elif d.nr == 1:
                tb_pos = pos

rows = []
for k, v in sorted(pre.d.items()):
    w, spot, pos, extra = k
    n = v['n']
    sz = pre.sz.get(k, [])
    rows.append([w, spot, pos, extra, n, pct(v['fold'], n), pct(v['call'] + v['limp'], n),
                 pct(v['raise'], n), pct(v['allin'], n), med(sz),
                 round(min(sz), 2) if sz else None, round(max(sz), 2) if sz else None])
write_csv('pluribus_preflop_nodes.csv',
          ['who', 'spot', 'pos', 'facing', 'n', 'fold_pct', 'call_or_limp_pct', 'raise_pct', 'allin_pct',
           'median_raise_to_bb', 'min_to_bb', 'max_to_bb'], rows)

# raise-size histograms (to, bb) for the key nodes
hist = defaultdict(lambda: defaultdict(int))
for H in hands:
    for d in H.decs:
        if d.st != 0 or d.act != 'r':
            continue
        w = who(H, d.p)
        key = (w, d.spot, H.pos[d.p])
        hist[key][round(d.to / BB, 2)] += 1
size_rows = []
for k, v in sorted(hist.items()):
    tot = sum(v.values())
    for s, c in sorted(v.items(), key=lambda kv: -kv[1])[:6]:
        size_rows.append([k[0], k[1], k[2], s, c, pct(c, tot)])
write_csv('pluribus_preflop_sizes.csv', ['who', 'spot', 'pos', 'raise_to_bb', 'count', 'share_pct'], size_rows)

# per-class tables (169 classes) for key nodes
G = L.grid_order()
key_nodes = [('rfi', p, '') for p in ['LJ', 'HJ', 'CO', 'BTN', 'SB']] + \
            [('vs_open', 'BB', o) for o in ['LJ', 'HJ', 'CO', 'BTN', 'SB']] + \
            [('vs_open', 'SB', o) for o in ['LJ', 'HJ', 'CO', 'BTN']] + \
            [('vs_open', 'BB', 'any'), ('vs_open', 'SB', 'any'), ('vs_open', 'BTN', 'any'), ('vs_open', 'CO', 'any')]
crow = []
for spot, pos, extra in key_nodes:
    for w in ['Pluribus', 'Humans']:
        for hc in G:
            v = cls.d.get((w, spot, pos, extra, hc))
            if not v:
                crow.append([w, spot, pos, extra, hc, 0, '', '', '', ''])
                continue
            n = v['n']
            crow.append([w, spot, pos, extra, hc, n, pct(v['fold'], n), pct(v['call'] + v['limp'], n),
                         pct(v['raise'], n), pct(v['allin'], n)])
write_csv('pluribus_preflop_by_class.csv',
          ['who', 'spot', 'pos', 'facing', 'class', 'n', 'fold_pct', 'call_or_limp_pct', 'raise_pct', 'allin_pct'], crow)


def class_list(w, spot, pos, extra, act, lo, hi=101, min_n=2):
    """hands whose act share is in [lo, hi)"""
    out_ = []
    for hc in G:
        v = cls.d.get((w, spot, pos, extra, hc))
        if not v or v['n'] < min_n:
            continue
        f = 100.0 * sum(v[a] for a in act) / v['n']
        if lo <= f < hi:
            out_.append(hc)
    return out_


summary = {'hands': len(hands), 'files': len(files), 'skipped': dict(skipped)}
summary['rfi_lists'] = {}
for p in ['LJ', 'HJ', 'CO', 'BTN', 'SB']:
    summary['rfi_lists'][p] = {
        'always_raise(n>=2)': class_list('Pluribus', 'rfi', p, '', ['raise', 'allin'], 99.9),
        'mixed_raise': class_list('Pluribus', 'rfi', p, '', ['raise', 'allin'], 0.1, 99.9),
        'limp_any': class_list('Pluribus', 'rfi', p, '', ['limp'], 0.1, min_n=1),
    }

# ------------------------------------------------------------------ postflop
post = C()
str_c = C()
bet_sizes = defaultdict(list)
river_bets = C()
for H in hands:
    if H.streets == 0:
        continue
    srp = H.pf_raises == 1
    pot_type = 'SRP' if H.pf_raises == 1 else ('3BP' if H.pf_raises == 2 else ('limped' if H.pf_raises == 0 else '4BP+'))
    flop = H.board[:3]
    tb = L.texture_bucket(flop) if len(flop) == 3 else None
    suit = L.texture(flop)[0] if len(flop) == 3 else None
    for d in H.decs:
        if d.st == 0:
            continue
        w = who(H, d.p)
        stn = ['', 'flop', 'turn', 'river'][d.st]
        hu = 'HU' if d.nact == 2 else 'MW'
        ip = 'IP' if d.ip else 'OOP'
        a = {'f': 'fold', 'x': 'check', 'c': 'call', 'b': 'bet', 'r': 'raise'}[d.act]
        size = None
        if d.act == 'b':
            size = 100.0 * d.amt / d.pot
            bet_sizes[(w, stn, d.spot)].append(size)
            bet_sizes[(w, stn, 'all')].append(size)
        elif d.act == 'r':
            # raise size as % of the pot after calling
            size = 100.0 * (d.to - d.face_to) / (d.pot + (d.face_to - (d.to - d.amt)))
        post.add((w, stn, d.spot, pot_type, hu, ip), a, size)
        post.add((w, stn, d.spot, 'all', 'all', 'all'), a, size)
        post.add((w, stn, d.spot, pot_type, hu, 'all'), a, size)
        if d.spot == 'vs_bet':
            if d.checked:
                post.add((w, stn, 'check-raise opp', pot_type, hu, ip), a, size)
                post.add((w, stn, 'check-raise opp', 'all', 'all', 'all'), a, size)
            if d.vs_cbet:
                post.add((w, stn, 'vs_cbet', pot_type, hu, ip), a, size)
                post.add((w, stn, 'vs_cbet', 'all', 'all', 'all'), a, size)
        if d.st == 1 and d.spot == 'cbet' and tb:
            post.add((w, 'flop', 'cbet_by_texture', pot_type, hu, tb), a, size)
            post.add((w, 'flop', 'cbet_by_suit', pot_type, hu, suit), a, size)
        hole = H.hole[d.p]
        if hole and d.nr == 0:
            board = H.board[:{1: 3, 2: 4, 3: 5}[d.st]]
            hcards = L.split_cards(hole)
            s = L.STRENGTH[L.strength(hcards, board)]
            if s == 'air' and d.st < 3:
                fd, sd = L.draws(hcards, board)
                if fd or sd == 2:
                    s = 'air + strong draw'
                elif sd == 1:
                    s = 'air + gutshot'
            str_c.add((w, stn, d.spot, pot_type, hu, s), a, size)
        if hole and d.st == 3 and d.act in ('b', 'r'):
            s = L.STRENGTH[L.strength(L.split_cards(hole), H.board[:5])]
            river_bets.add((w, 'bet' if d.act == 'b' else 'raise', 'all'), s)
            if d.act == 'b' and size is not None and size > 100:
                river_bets.add((w, 'bet', 'overbet'), s)
        if hole and d.st == 3 and d.spot == 'vs_bet' and d.act in ('c', 'f'):
            s = L.STRENGTH[L.strength(L.split_cards(hole), H.board[:5])]
            river_bets.add((w, 'faces bet: ' + a, 'all'), s)

prow = []
for k, v in sorted(post.d.items()):
    n = v['n']
    sz = post.sz.get(k, [])
    prow.append(list(k) + [n, pct(v['check'], n), pct(v['bet'], n), pct(v['fold'], n), pct(v['call'], n),
                           pct(v['raise'], n), med(sz)])
write_csv('pluribus_postflop_nodes.csv',
          ['who', 'street', 'spot', 'pot_type', 'players', 'ip_or_texture', 'n', 'check_pct', 'bet_pct', 'fold_pct',
           'call_pct', 'raise_pct', 'median_size_pct_pot'], prow)

srow = []
for k, v in sorted(str_c.d.items()):
    n = v['n']
    srow.append(list(k) + [n, pct(v['bet'], n), pct(v['check'], n)])
write_csv('pluribus_bet_by_strength.csv',
          ['who', 'street', 'spot', 'pot_type', 'players', 'strength', 'n', 'bet_pct', 'check_pct'], srow)

# size histograms
BUCKETS = [(0, 30), (30, 45), (45, 60), (60, 80), (80, 101), (101, 150), (150, 1e9)]
brow = []
for k, xs in sorted(bet_sizes.items()):
    tot = len(xs)
    row = list(k) + [tot, med(xs)]
    for lo, hi in BUCKETS:
        row.append(pct(sum(1 for x in xs if lo <= x < hi), tot))
    brow.append(row)
write_csv('pluribus_bet_sizes.csv', ['who', 'street', 'spot', 'n', 'median_pct_pot'] +
          [f'b{lo}-{int(hi) if hi < 1e8 else "up"}_pct' for lo, hi in BUCKETS], brow)

rrow = []
for k, v in sorted(river_bets.d.items()):
    n = v['n']
    rrow.append(list(k) + [n] + [pct(v[s], n) for s in L.STRENGTH])
write_csv('pluribus_river_strength.csv', ['who', 'action', 'subset', 'n'] + [s + '_pct' for s in L.STRENGTH], rrow)

# ------------------------------------------------------------------ players: HUD stats + results
P = defaultdict(lambda: defaultdict(float))
for H in hands:
    for i in range(6):
        nm = H.names[i]
        p = P[nm]
        p['hands'] += 1
        p['profit'] += H.profit[i]
        p['vpip'] += H.vpip[i]
        p['pfr'] += H.pfr[i]
        if H.saw[i] >= 1:
            p['saw_flop'] += 1
            if H.showdown and i in H.live:
                p['wtsd'] += 1
                if H.profit[i] > 0:
                    p['wsd'] += 1
    for d in H.decs:
        p = P[H.names[d.p]]
        if d.st == 0:
            if d.spot == 'vs_open':
                p['3b_opp'] += 1
                p['3b'] += d.act == 'r'
            if d.spot == 'vs_3bet':
                p['f3b_opp'] += 1
                p['f3b'] += d.act == 'f'
            if d.spot == 'rfi' and H.pos[d.p] in ('CO', 'BTN', 'SB'):
                p['steal_opp'] += 1
                p['steal'] += d.act == 'r'
            if d.spot == 'rfi':
                p['limp'] += d.act == 'c'
                p['rfi_opp'] += 1
        else:
            if d.act in ('b', 'r'):
                p['aggr'] += 1
            elif d.act == 'c':
                p['calls'] += 1
            p['postdec'] += d.act != 'x' or True
            if d.st == 1 and d.spot == 'cbet':
                p['cb_opp'] += 1
                p['cb'] += d.act == 'b'
            if d.st == 1 and d.spot == 'vs_bet' and d.vs_cbet:
                p['fcb_opp'] += 1
                p['fcb'] += d.act == 'f'
            if d.st == 1 and d.spot == 'vs_bet' and d.checked:
                p['xr_opp'] += 1
                p['xr'] += d.act == 'r'

# all-in luck adjustment: when every chip is in before the river and cards are known, replace the actual
# result of the hand by the all-in equity share of the pot (exact enumeration for turn, Monte Carlo 4000 runouts
# before that). Side pots ignored (all 100bb stacks reset every hand: the all-ins are between equal stacks).
rng = random.Random(1)


def equity(holes, board):
    used = set(board)
    for hcs in holes:
        used |= set(hcs)
    deck = [c for c in L.DECK if c not in used]
    need = 5 - len(board)
    wins = [0.0] * len(holes)
    tot = 0
    if need <= 1:
        runs = [[c] for c in deck] if need == 1 else [[]]
    elif need == 2:
        runs = [[deck[a], deck[b]] for a in range(len(deck)) for b in range(a + 1, len(deck))]
    else:
        runs = [rng.sample(deck, need) for _ in range(4000)]
    for r in runs:
        b = board + r
        vals = [L.eval7(hcs + b) for hcs in holes]
        m = max(vals)
        ws = [k for k, v in enumerate(vals) if v == m]
        for k in ws:
            wins[k] += 1.0 / len(ws)
        tot += 1
    return [w / tot for w in wins]


adj = defaultdict(float)
n_allin = 0
for H in hands:
    if not H.showdown or not any(H.allin):
        for i in range(6):
            adj[H.names[i]] += H.profit[i]
        continue
    # street when the last chips went in: the board length at showdown time is all dealt; find the street of the
    # last money-in decision
    last_st = max((d.st for d in H.decs if d.act in ('c', 'b', 'r')), default=0)
    if last_st >= 3:
        for i in range(6):
            adj[H.names[i]] += H.profit[i]
        continue
    n_allin += 1
    board = H.board[:{0: 0, 1: 3, 2: 4}[last_st]]
    live = H.live
    eq = equity([L.split_cards(H.hole[k]) for k in live], board)
    pot = sum(H.contrib)
    for i in range(6):
        if i in live:
            adj[H.names[i]] += eq[live.index(i)] * pot - H.contrib[i]
        else:
            adj[H.names[i]] += H.profit[i]

pl_rows = []
agg = defaultdict(lambda: defaultdict(float))
for nm, p in sorted(P.items(), key=lambda kv: -kv[1]['hands']):
    g = 'Pluribus' if nm == 'Pluribus' else 'Humans'
    for k, v in p.items():
        agg[g][k] += v
    agg[g]['adj'] += adj[nm]
for nm, p in list(sorted(P.items(), key=lambda kv: -kv[1]['hands'])) + [(k, v) for k, v in agg.items()]:
    hnd = p['hands']
    a = adj[nm] if nm in adj else p['adj']
    pl_rows.append([nm, int(hnd), pct(p['vpip'], hnd), pct(p['pfr'], hnd), pct(p['3b'], p['3b_opp']),
                    pct(p['f3b'], p['f3b_opp']), pct(p['steal'], p['steal_opp']), pct(p['limp'], p['rfi_opp']),
                    pct(p['cb'], p['cb_opp']), pct(p['fcb'], p['fcb_opp']), pct(p['xr'], p['xr_opp']),
                    round(p['aggr'] / p['calls'], 2) if p['calls'] else None,
                    pct(p['wtsd'], p['saw_flop']), pct(p['wsd'], p['wtsd']),
                    round(p['profit'] / BB / hnd * 100, 2), round(a / BB / hnd * 100, 2)])
write_csv('pluribus_players.csv',
          ['player', 'hands', 'vpip', 'pfr', '3bet', 'fold_to_3bet', 'steal', 'limp_rfi', 'cbet_flop',
           'fold_to_cbet_flop', 'xr_flop', 'af', 'wtsd', 'wsd', 'bb_per_100', 'allin_adj_bb_per_100'], pl_rows)

# bootstrap-free standard error of Pluribus's raw result (per-hand SD)
pl_res = [H.profit[H.names.index('Pluribus')] / BB for H in hands]
sd = stat.pstdev(pl_res)
summary['pluribus_bb_per_100'] = round(sum(pl_res) / len(pl_res) * 100, 2)
summary['pluribus_se_bb_per_100'] = round(sd / len(pl_res) ** 0.5 * 100, 2)
summary['pluribus_sd_bb_per_hand'] = round(sd, 2)
summary['allin_hands_adjusted'] = n_allin
summary['seats_pluribus'] = {p: sum(1 for H in hands if H.pos[H.names.index('Pluribus')] == p) for p in POS6}
summary['pot_types'] = {}
for H in hands:
    t = 'no flop' if H.streets == 0 else ('SRP' if H.pf_raises == 1 else ('3BP' if H.pf_raises == 2 else (
        'limped' if H.pf_raises == 0 else '4BP+')))
    summary['pot_types'][t] = summary['pot_types'].get(t, 0) + 1
json.dump(summary, open(os.path.join(out, 'pluribus_summary.json'), 'w'), indent=1)
print(json.dumps({k: v for k, v in summary.items() if k != 'rfi_lists'}, indent=1))
