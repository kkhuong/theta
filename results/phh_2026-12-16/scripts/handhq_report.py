"""Tables from handhq.py's counters.
snake -I handhq_report.py <pickle> <out dir>
Writes handhq_*.csv and handhq_tables.md (markdown tables pasted into the README)."""
import sys, os, pickle, json
from collections import defaultdict, Counter

d = pickle.load(open(sys.argv[1], 'rb'))
out = sys.argv[2]
C, PL, SD, Q = d['C'], d['PL'], d['SD'], d['Q']
STAKES = [25, 50, 100, 200, 400, 600, 1000]
SITES = ['PS', 'FTP', 'IPN', 'ONG', 'PTY', 'ABS']
md = []


def S(G, *k):
    return C.get((G,) + k, 0)


def agg(filt):
    """sum the counters over groups G passing filt -> dict keyed without G"""
    A = Counter()
    for k, v in C.items():
        if filt(k[0]):
            A[k[1:]] += v
    return A


def pct(a, b, dec=1):
    return round(100.0 * a / b, dec) if b else None


def hist_median(A, prefix):
    items = sorted((k[-1], v) for k, v in A.items() if k[:len(prefix)] == prefix)
    tot = sum(v for _, v in items)
    if not tot:
        return None
    acc = 0
    for x, v in items:
        acc += v
        if acc >= tot / 2:
            return x
    return None


def pf(A, spot, pos, extra, act):
    n = A.get(('pf', spot, pos, extra, 'n'), 0)
    return A.get(('pf', spot, pos, extra, act), 0), n


def sum_pf(A, spot, poss, extras, acts):
    a = n = 0
    for p in poss:
        for e in extras:
            n += A.get(('pf', spot, p, e, 'n'), 0)
            for ac in acts:
                a += A.get(('pf', spot, p, e, ac), 0)
    return a, n


POS6 = ['LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB']
ALLPOS = ['EP', 'U9', 'U8', 'U7'] + POS6
OPENERS = ALLPOS
EXTRAS_ALL = [o + c for o in OPENERS for c in ('', '+c')]


def stats(A):
    r = {}
    ph = sum(A.get(('ph', p), 0) for p in ALLPOS)
    r['player-hands'] = ph
    r['VPIP'] = pct(sum(A.get(('vpip', p), 0) for p in ALLPOS), ph)
    r['PFR'] = pct(sum(A.get(('pfr', p), 0) for p in ALLPOS), ph)
    a, n = sum_pf(A, 'vs_open', ALLPOS, EXTRAS_ALL, ['raise', 'allin'])
    r['3-bet'] = pct(a, n)
    a, n = sum_pf(A, 'vs_3bet', ALLPOS, ['IP', 'OOP'], ['fold'])
    r['fold to 3-bet'] = pct(a, n)
    a, n = sum_pf(A, 'vs_3bet', ALLPOS, ['IP', 'OOP'], ['raise', 'allin'])
    r['4-bet'] = pct(a, n)
    a, n = sum_pf(A, 'rfi', ['CO', 'BTN', 'SB'], [''], ['raise', 'allin'])
    r['steal (CO/BTN/SB)'] = pct(a, n)
    a, n = sum_pf(A, 'rfi', ALLPOS, [''], ['call'])
    r['open-limp'] = pct(a, n)
    a, n = sum_pf(A, 'vs_open', ['BB'], ['CO', 'BTN', 'SB'], ['fold'])
    r['BB fold to steal'] = pct(a, n)
    a, n = sum_pf(A, 'vs_open', ['BB'], ['CO', 'BTN', 'SB'], ['raise', 'allin'])
    r['BB 3-bet vs steal'] = pct(a, n)
    a, n = sum_pf(A, 'vs_open', ['SB'], ['CO', 'BTN'], ['fold'])
    r['SB fold to steal'] = pct(a, n)
    r['BTN open to (bb, median)'] = hist_median(A, ('pfsize', 'rfi', 'BTN'))
    r['3-bet to (x open, median)'] = hist_median(A, ('pfx', '3bet_x'))

    def po(stn, spot, pt, hu, ips, act):
        n = sum(A.get(('po', stn, spot, pt, hu, ip, 'n'), 0) for ip in ips)
        a = sum(A.get(('po', stn, spot, pt, hu, ip, act), 0) for ip in ips)
        return a, n
    a, n = po('flop', 'cbet', 'SRP', 'HU', ['IP'], 'bet'); r['flop c-bet SRP HU IP'] = pct(a, n)
    a, n = po('flop', 'cbet', 'SRP', 'HU', ['OOP'], 'bet'); r['flop c-bet SRP HU OOP'] = pct(a, n)
    a, n = po('flop', 'cbet', '3BP', 'HU', ['IP', 'OOP'], 'bet'); r['flop c-bet 3BP HU'] = pct(a, n)
    a, n = po('turn', 'cbet', 'SRP', 'HU', ['IP', 'OOP'], 'bet'); r['turn c-bet SRP HU (after flop c-bet called)'] = pct(a, n)
    a, n = po('river', 'cbet', 'SRP', 'HU', ['IP', 'OOP'], 'bet'); r['river c-bet SRP HU'] = pct(a, n)

    def fc(stn, pt, hu, ips, act):
        n = sum(A.get(('fcb', stn, pt, hu, ip, 'n'), 0) for ip in ips)
        a = sum(A.get(('fcb', stn, pt, hu, ip, act), 0) for ip in ips)
        return a, n
    a, n = fc('flop', 'SRP', 'HU', ['IP', 'OOP'], 'fold'); r['fold to flop c-bet SRP HU'] = pct(a, n)
    a, n = fc('flop', 'SRP', 'HU', ['IP', 'OOP'], 'raise'); r['raise flop c-bet SRP HU'] = pct(a, n)
    a, n = fc('turn', 'SRP', 'HU', ['IP', 'OOP'], 'fold'); r['fold to turn c-bet SRP HU'] = pct(a, n)
    a, n = fc('river', 'SRP', 'HU', ['IP', 'OOP'], 'fold'); r['fold to river c-bet SRP HU'] = pct(a, n)
    for stn in ('flop', 'turn', 'river'):
        n = A.get(('xr', stn, 'SRP', 'HU', 'n'), 0)
        r[f'{stn} check-raise SRP HU'] = pct(A.get(('xr', stn, 'SRP', 'HU', 'raise'), 0), n)
    a, n = po('flop', 'lead', 'SRP', 'HU', ['OOP', 'IP'], 'bet'); r['flop donk SRP HU'] = pct(a, n)
    a, n = po('turn', 'stab', 'SRP', 'HU', ['IP'], 'bet'); r['turn stab IP (no bet yet, not the c-bettor)'] = pct(a, n)
    # aggression postflop
    bets = sum(v for k, v in A.items() if k[0] == 'po' and k[-1] in ('bet', 'raise'))
    calls = sum(v for k, v in A.items() if k[0] == 'po' and k[-1] == 'call')
    r['postflop AF'] = round(bets / calls, 2) if calls else None
    r['WTSD'] = pct(A.get(('wtsd',), 0), A.get(('sawflop',), 0))
    r['W$SD'] = pct(A.get(('wsd',), 0), A.get(('sd_known',), 0))
    for stn in ('flop', 'turn', 'river'):
        n = sum(v for k, v in A.items() if k[:2] == ('bsize_n', stn))
        s = sum(v for k, v in A.items() if k[:2] == ('bsize_sum', stn))
        r[f'{stn} bet size (mean % pot)'] = round(s / n) if n else None
        ob = sum(v for k, v in A.items() if k[:2] == ('bsize', stn) and k[3] > 100)
        r[f'{stn} overbets (>100% pot) share of bets'] = pct(ob, n)
    return r


def table(rows, cols, title, fname):
    md.append(f'\n### {title}\n')
    md.append('| ' + ' | '.join([''] + [c for c, _ in rows]) + ' |')
    md.append('|' + '---|' * (len(rows) + 1))
    for col in cols:
        md.append('| ' + ' | '.join([col] + ['' if r.get(col) is None else str(r.get(col)) for _, r in rows]) + ' |')
    with open(os.path.join(out, fname), 'w') as f:
        f.write('stat,' + ','.join(c for c, _ in rows) + '\n')
        for col in cols:
            f.write(col + ',' + ','.join('' if r.get(col) is None else str(r.get(col)) for _, r in rows) + '\n')


# ---- volume
groups = sorted({k[0] for k in C})
vol = defaultdict(Counter)
for G in groups:
    vol[(G[0], G[1])][G[2]] += C.get((G, 'hands'), 0)
md.append('### Volume: hands used by site, stake and table type\n')
md.append('| site | stake | 6-max | full ring | 6-max ante | full ring ante | total |')
md.append('|---|---|---|---|---|---|---|')
vrows = []
for site in SITES:
    for st in STAKES:
        v = vol.get((site, st))
        if not v:
            continue
        tot = sum(v.values())
        vrows.append([site, st, v['6max'], v['FR'], v['6max-ante'], v['FR-ante'], tot])
        md.append(f'| {site} | {st}NL | {v["6max"]:,} | {v["FR"]:,} | {v["6max-ante"]:,} | {v["FR-ante"]:,} | {tot:,} |')
with open(os.path.join(out, 'handhq_volume.csv'), 'w') as f:
    f.write('site,stake_nl,6max,full_ring,6max_ante,full_ring_ante,total\n')
    for r in vrows:
        f.write(','.join(map(str, r)) + '\n')

COLS = None
for tt, label in (('6max', '6-max tables (no ante), all sites pooled'), ('FR', 'Full-ring tables (no ante), all sites pooled')):
    rows = []
    for st in STAKES:
        A = agg(lambda G, st=st: G[1] == st and G[2] == tt)
        if A.get(('hands',), 0) < 1000:
            continue
        r = stats(A)
        r['hands'] = A.get(('hands',), 0)
        rows.append((f'{st}NL', r))
    cols = ['hands'] + [c for c in rows[0][1] if c != 'hands']
    table(rows, cols, f'Population by stake: {label}', f'handhq_by_stake_{tt}.csv')

# per site, 6-max, all stakes
rows = []
for site in SITES:
    A = agg(lambda G, s=site: G[0] == s and G[2] == '6max')
    if A.get(('hands',), 0) < 1000:
        continue
    r = stats(A)
    r['hands'] = A.get(('hands',), 0)
    rows.append((site, r))
table(rows, ['hands'] + [c for c in rows[0][1] if c != 'hands'], 'Population by site: 6-max, all stakes pooled',
      'handhq_by_site_6max.csv')

# antes (Absolute)
rows = []
for tt in ('6max', '6max-ante', 'FR', 'FR-ante'):
    A = agg(lambda G, tt=tt: G[0] == 'ABS' and G[2] == tt)
    if A.get(('hands',), 0) < 1000:
        continue
    r = stats(A)
    r['hands'] = A.get(('hands',), 0)
    rows.append((tt, r))
if rows:
    table(rows, ['hands'] + [c for c in rows[0][1] if c != 'hands'], 'Absolute Poker: ante tables vs no-ante tables (all stakes)',
          'handhq_abs_antes.csv')

# RFI by position and stake band (6-max)
md.append('\n### 6-max open-raise (RFI) % of the time by position and stake (limps in brackets)\n')
md.append('| stake | ' + ' | '.join(['LJ', 'HJ', 'CO', 'BTN', 'SB']) + ' | BB defends vs BTN (call/3-bet) | SB vs BTN (call/3-bet) |')
md.append('|---|---|---|---|---|---|---|---|')
rfi_rows = []
for st in STAKES:
    A = agg(lambda G, st=st: G[1] == st and G[2] == '6max')
    if A.get(('hands',), 0) < 1000:
        continue
    cells = []
    for p in ['LJ', 'HJ', 'CO', 'BTN', 'SB']:
        a, n = sum_pf(A, 'rfi', [p], [''], ['raise', 'allin'])
        l, _ = sum_pf(A, 'rfi', [p], [''], ['call'])
        cells.append(f'{pct(a, n)} ({pct(l, n)})')
        rfi_rows.append([st, p, n, pct(a, n), pct(l, n), hist_median(A, ('pfsize', 'rfi', p))])
    c, n = sum_pf(A, 'vs_open', ['BB'], ['BTN'], ['call'])
    r3, _ = sum_pf(A, 'vs_open', ['BB'], ['BTN'], ['raise', 'allin'])
    c2, n2 = sum_pf(A, 'vs_open', ['SB'], ['BTN'], ['call'])
    r32, _ = sum_pf(A, 'vs_open', ['SB'], ['BTN'], ['raise', 'allin'])
    md.append(f'| {st}NL | ' + ' | '.join(cells) + f' | {pct(c, n)} / {pct(r3, n)} | {pct(c2, n2)} / {pct(r32, n2)} |')
with open(os.path.join(out, 'handhq_rfi_6max.csv'), 'w') as f:
    f.write('stake_nl,pos,n,raise_pct,limp_pct,median_open_to_bb\n')
    for r in rfi_rows:
        f.write(','.join(map(str, r)) + '\n')


# ---- folds by the size of the bet faced (heads-up, first bet of the street), 6-max, by stake band
BANDS = [('25-50NL', (25, 50)), ('100-200NL', (100, 200)), ('400-1000NL', (400, 1000))]
FB = ['<40%', '40-60%', '60-85%', '85-110%', '>110%']
md.append('\n### Fold % of the time facing one bet heads-up, by bet size (% pot) and street, 6-max (n in brackets)\n')
md.append('| street | stakes | ' + ' | '.join(FB) + ' |')
md.append('|---|---|' + '---|' * len(FB))
fs_rows = []
for stn in ('flop', 'turn', 'river'):
    for bname, (lo, hi) in BANDS:
        A = agg(lambda G, lo=lo, hi=hi: lo <= G[1] <= hi and G[2] == '6max')
        cells = []
        for fb in FB:
            n = A.get(('facesize', stn, fb, 'n'), 0)
            f_ = A.get(('facesize', stn, fb, 'fold'), 0)
            r_ = A.get(('facesize', stn, fb, 'raise'), 0)
            cells.append(f'{pct(f_, n)} ({n:,})')
            fs_rows.append([stn, bname, fb, n, pct(f_, n), pct(r_, n)])
        md.append(f'| {stn} | {bname} | ' + ' | '.join(cells) + ' |')
with open(os.path.join(out, 'handhq_fold_by_bet_size.csv'), 'w') as f:
    f.write('street,stakes,bet_size_pct_pot,n,fold_pct,raise_pct\n')
    for r in fs_rows:
        f.write(','.join(map(str, r)) + '\n')

# ---- flop c-bet by texture (SRP heads-up), 6-max
TEX = ['A-high', 'A-high connected', 'K/Q-high', 'K/Q-high connected', 'J/T-high', 'J/T-high connected',
       '9-high or lower', '9-high or lower connected', 'paired', 'monotone']
md.append('\n### Flop c-bet % of the time by texture, SRP heads-up, 6-max (IP / OOP)\n')
md.append('| stakes | ' + ' | '.join(TEX) + ' |')
md.append('|---|' + '---|' * len(TEX))
tex_rows = []
for bname, (lo, hi) in BANDS:
    A = agg(lambda G, lo=lo, hi=hi: lo <= G[1] <= hi and G[2] == '6max')
    cells = []
    for t in TEX:
        c = []
        for ip in ('IP', 'OOP'):
            n = A.get(('cbtex', t, ip, 'n'), 0)
            b = A.get(('cbtex', t, ip, 'bet'), 0)
            c.append(str(pct(b, n)))
            tex_rows.append([bname, t, ip, n, pct(b, n)])
        cells.append(' / '.join(c))
    md.append(f'| {bname} | ' + ' | '.join(cells) + ' |')
with open(os.path.join(out, 'handhq_cbet_by_texture.csv'), 'w') as f:
    f.write('stakes,texture,ip,n,cbet_pct\n')
    for r in tex_rows:
        f.write(','.join(map(str, r)) + '\n')

# ---- showdown-revealed ranges
md.append('\n### Showdown-revealed hands (only hands shown at showdown; see the bias note)\n')
STR = ['air', 'weak pair', 'top pair/overpair', 'two pair', 'set/trips', 'straight+', 'not shown']
lines = sorted({(k[1], k[2]) for k in SD})
sd_rows = []
md.append('| line | subset | stake band | n shown | ' + ' | '.join(STR[:-1]) + ' | not shown |')
md.append('|---|---|---|---|' + '---|' * len(STR))
for line, sub in lines:
    if 'class' in line:
        continue
    for band in ('low (25-50NL)', 'mid (100-200NL)', 'high (400-1000NL)'):
        cnt = {s: SD.get((band, line, sub, s), 0) for s in STR}
        shown = sum(cnt[s] for s in STR[:-1])
        if not shown:
            continue
        sd_rows.append([line, sub, band, shown] + [pct(cnt[s], shown) for s in STR[:-1]] + [cnt['not shown']])
        md.append(f'| {line} | {sub} | {band} | {shown:,} | ' + ' | '.join(str(pct(cnt[s], shown)) for s in STR[:-1]) + f' | {cnt["not shown"]:,} |')
GR = ['pair', 'suited_ace', 'offsuit_ace', 'suited_broadway', 'offsuit_broadway', 'suited_connector', 'suited_other', 'offsuit_other']
md.append('\n| line | stake band | n shown | ' + ' | '.join(GR) + ' |')
md.append('|---|---|---|' + '---|' * len(GR))
for line in ('3-bet called: caller class', '3-bettor at showdown: class'):
    for band in ('low (25-50NL)', 'mid (100-200NL)', 'high (400-1000NL)'):
        cnt = {g: SD.get((band, line, 'all', g), 0) for g in GR}
        tot = sum(cnt.values())
        if not tot:
            continue
        sd_rows.append([line, 'all', band, tot] + [pct(cnt[g], tot) for g in GR])
        md.append(f'| {line} | {band} | {tot:,} | ' + ' | '.join(str(pct(cnt[g], tot)) for g in GR) + ' |')
with open(os.path.join(out, 'handhq_showdown_ranges.csv'), 'w') as f:
    f.write('line,subset,stake_band,n_shown,' + ','.join(STR[:-1]) + ',not_shown_or_groups\n')
    for r in sd_rows:
        f.write(','.join(map(str, r)) + '\n')

# ---- pool composition from per-player totals
md.append('\n### Pool composition: players with 500+ hands at that site and stake (all sites)\n')
md.append('| stake | players (500+ hands) | share of their hands played by VPIP 40%+ players | median VPIP | median PFR |')
md.append('|---|---|---|---|---|')
comp_rows = []
for st in STAKES:
    ps = [v for (site, s, _), v in PL.items() if s == st and v[0] >= 500]
    if not ps:
        continue
    hands_all = sum(v[0] for v in ps)
    fish = [v for v in ps if v[1] / v[0] >= 0.40]
    vp = sorted(v[1] / v[0] for v in ps)
    pr = sorted(v[2] / v[0] for v in ps)
    row = [st, len(ps), pct(sum(v[0] for v in fish), hands_all), round(100 * vp[len(vp) // 2], 1),
           round(100 * pr[len(pr) // 2], 1)]
    comp_rows.append(row)
    md.append(f'| {st}NL | {len(ps):,} | {row[2]} | {row[3]} | {row[4]} |')
with open(os.path.join(out, 'handhq_pool_composition.csv'), 'w') as f:
    f.write('stake_nl,players_500plus,fish_hand_share_pct,median_vpip,median_pfr\n')
    for r in comp_rows:
        f.write(','.join(map(str, r)) + '\n')

md.append('\n### Who wins: bb/100 by player type (PartyPoker and Ongame only: the sites whose files give complete results; after rake)\n')
md.append('| site | stake | type | players (500+ hands with results) | hands | bb/100 |')
md.append('|---|---|---|---|---|---|')
TYPES = [('reg (VPIP 15-28%, PFR/VPIP > 0.65)', lambda v: 0.15 <= v[1] / v[0] <= 0.28 and v[1] and v[2] / v[1] > 0.65),
         ('nit (VPIP < 15%)', lambda v: v[1] / v[0] < 0.15),
         ('loose-passive (VPIP 28%+, PFR/VPIP < 0.5)', lambda v: v[1] / v[0] >= 0.28 and v[1] and v[2] / v[1] < 0.5),
         ('fish (VPIP 40%+)', lambda v: v[1] / v[0] >= 0.40),
         ('everyone', lambda v: True)]
win_rows = []
for site in ('PTY', 'ONG'):
    for st in STAKES:
        ps = [v for (s_, s, _), v in PL.items() if s_ == site and s == st and v[4] >= 500]
        if not ps:
            continue
        for name, f_ in TYPES:
            g = [v for v in ps if f_(v)]
            k = sum(v[4] for v in g)
            if not k:
                continue
            bb100 = round(sum(v[3] for v in g) / k * 100, 1)
            win_rows.append([site, st, name, len(g), k, bb100])
            md.append(f'| {site} | {st}NL | {name} | {len(g):,} | {k:,} | {bb100} |')
with open(os.path.join(out, 'handhq_winrates_by_type.csv'), 'w') as f:
    f.write('site,stake_nl,type,players,hands,bb_per_100\n')
    for r in win_rows:
        f.write(','.join(map(str, r)) + '\n')

# ---- quirks
md.append('\n### Parse counts and quirks\n')
for k, v in sorted(Q.items()):
    if 'example' not in k:
        md.append(f'- {k}: {v:,}')
md.append(f'- unique (site, stake, player) ids: {len(PL):,}')
open(os.path.join(out, 'handhq_tables.md'), 'w').write('\n'.join(md) + '\n')
print('\n'.join(md))
