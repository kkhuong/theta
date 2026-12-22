"""HandHQ July 2009 cash NLHE: population tendencies by site, stake and table size.

snake -I handhq.py <handhq dir> <out pickle> [--workers 10] [--sample K]
Reads every .phhs file (or the first K files per folder with --sample), counts
per-group statistics in worker processes and writes the merged counters to a
pickle; handhq_report.py turns it into tables. Nothing in the data is executed.
"""
import sys, os, re, time, pickle
from collections import defaultdict, Counter
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import phhlib as L

POSTORDER = {'SB': 0, 'BB': 1}
FOLDER_RE = re.compile(r'^([A-Z]+)-2009-07-01_2009-07-23_(\d+)NLH_OBFU$')


def ttype_of(h, n, table_max):
    sc = h.get('seat_count')
    if isinstance(sc, float):
        m = sc
    else:
        m = table_max
    if m is None:
        seats = h.get('seats') or []
        m = max([s for s in seats if isinstance(s, float)] + [n])
    return '6max' if m <= 6 else 'FR'


def stake_band(stake):
    return 'low (25-50NL)' if stake <= 50 else ('mid (100-200NL)' if stake <= 200 else 'high (400-1000NL)')


def size_bucket(x):
    # % of pot, 5-point buckets up to 300
    return min(int(x // 5) * 5, 300)


LOCK = os.path.expanduser('~/Code/.bench_lock')


def work(args):
    path, site, stake = args
    while os.path.isdir(LOCK):      # another agent is benchmarking: wait
        time.sleep(5)
    C = Counter()          # all counters, tuple keys
    PL = defaultdict(lambda: [0, 0, 0, 0.0, 0])   # player -> hands, vpip, pfr, profit_bb, profit_known
    SD = Counter()         # showdown-revealed strength by line
    Q = Counter()          # data quirks
    with open(path, encoding='utf-8', errors='replace') as fh:
        text = fh.read()
    blocks = list(L.iter_blocks(text, True))
    # table -> max seat number seen (table size inference)
    tmax = {}
    parsed = []
    for b in blocks:
        try:
            h = L.parse(b)
        except Exception:
            Q['skip: unparsable block'] += 1
            continue
        parsed.append(h)
        t = h.get('table')
        seats = h.get('seats') or []
        if t and t != 'HandHQ' and seats:
            m = max(s for s in seats if isinstance(s, float)) if any(isinstance(s, float) for s in seats) else None
            if m:
                tmax[t] = max(tmax.get(t, 0), m)
    times = set()
    for h in parsed:
        Q['hands read'] += 1
        times.add(h.get('time'))
        acts = h.get('actions')
        blinds = h.get('blinds_or_straddles')
        if not acts or not blinds:
            Q['skip: no actions or blinds'] += 1
            continue
        n = len(blinds)
        if n < 2:
            Q['skip: fewer than 2 players'] += 1
            continue
        if n == 2:
            Q['skip: heads-up (PHH heads-up blind order)'] += 1
            continue
        if any(b for b in blinds[2:]):
            Q['skip: extra blind posted or straddle'] += 1
            continue
        if not blinds[1] or blinds[0] > blinds[1]:
            Q['skip: one blind only (no small blind posted)'] += 1
            continue
        has_ante = any(a for a in (h.get('antes') or []))
        if has_ante:
            Q['note: antes present'] += 1
        st = h.get('starting_stacks') or []
        if any(x == float('inf') for x in st):
            Q['note: inf stacks'] += 1
        try:
            H = L.replay(h)
        except Exception:
            Q['skip: replay error'] += 1
            continue
        if H is None or not H.ok:
            Q['skip: replay error'] += 1
            continue
        names = h.get('players') or []
        if len(names) != n:
            Q['skip: players list length'] += 1
            continue
        ttype = ttype_of(h, n, tmax.get(h.get('table'))) + ('-ante' if has_ante else '')
        G = (site, stake, ttype)
        Q['hands used'] += 1
        C[(G, 'hands')] += 1
        C[(G, 'dealt', n)] += 1
        bb = H.bb
        inf_st = any(x == float('inf') for x in st)
        # known cards: shown at showdown (sm) or in the deal line
        cards = [H.shown[i] or H.hole[i] for i in range(n)]
        for i in range(n):
            if H.hole[i] and not H.shown[i]:
                Q['note: hole cards in deal line without a show'] += 1
                if H.folded[i]:
                    Q['note: hole cards known for a player who folded'] += 1
        # winnings availability (site rules found in the data: PTY winnings include the returned uncalled bet,
        # ONG gives finishing stacks, PS/ABS/FTP leave winnings out of showdown hands, IPN winnings are always 0)
        win = h.get('winnings')
        fs = h.get('finishing_stacks')
        profit = None
        if site == 'ONG' and fs and len(fs) == n:
            profit = [fs[k] - st[k] for k in range(n)]
        elif site == 'PTY' and win and len(win) == n:
            profit = [win[k] - H.contrib[k] - H.refunded[k] for k in range(n)]
            rake = -sum(profit)
            Q['PTY hands with profit'] += 1
            if rake < -1e-6:
                Q['PTY rake < 0 (winnings inconsistent)'] += 1
                profit = None
        if win is None and fs is None:
            Q['note: no winnings or finishing stacks'] += 1
        elif H.showdown and win is not None and all(abs(x) < 1e-9 for x in win) and fs is None:
            Q['note: showdown but all winnings 0'] += 1
        # showdown winner from the cards: best shown hand wins (ties count as wins), live players who did not
        # show are counted as losers (mucked)
        sd_win = None
        if H.showdown and len(H.board) == 5:
            shown = [i for i in H.live if cards[i]]
            if shown:
                vals = {i: L.eval7(L.split_cards(cards[i]) + H.board) for i in shown}
                best = max(vals.values())
                sd_win = {i for i in shown if vals[i] == best}
            else:
                Q['note: showdown with no cards shown'] += 1
        pos = H.pos
        # per player-hand
        for i in range(n):
            p = pos[i]
            C[(G, 'ph', p)] += 1
            C[(G, 'vpip', p)] += H.vpip[i]
            C[(G, 'pfr', p)] += H.pfr[i]
            pl = PL[names[i]]
            pl[0] += 1
            pl[1] += H.vpip[i]
            pl[2] += H.pfr[i]
            if profit is not None:
                pl[3] += profit[i] / bb
                pl[4] += 1
            if H.saw[i] >= 1:
                C[(G, 'sawflop')] += 1
                if H.showdown and i in H.live:
                    C[(G, 'wtsd')] += 1
                    if sd_win is not None:
                        C[(G, 'sd_known')] += 1
                        C[(G, 'wsd')] += i in sd_win
        if H.streets >= 1:
            C[(G, 'flops')] += 1
        if H.showdown:
            C[(G, 'showdowns')] += 1
        # ---- decisions
        open_pos = None
        tb_pos = None
        river_bettor = None
        river_bet_size = None
        river_xr = None
        barrels = defaultdict(int)
        pot_type = None
        for d in H.decs:
            p = pos[d.p]
            if d.st == 0:
                a = 'fold' if d.act == 'f' else ('call' if d.act in ('x', 'c') else ('allin' if d.allin else 'raise'))
                extra = ''
                if d.spot == 'vs_open':
                    extra = open_pos + ('+c' if d.ncall else '')
                elif d.spot == 'vs_3bet':
                    extra = 'IP' if (tb_pos is not None and _post_idx(tb_pos, pos) > _post_idx(p, pos)) else 'OOP'
                C[(G, 'pf', d.spot, p, extra, a)] += 1
                C[(G, 'pf', d.spot, p, extra, 'n')] += 1
                if d.act == 'r':
                    to_bb = d.to / bb
                    C[(G, 'pfsize', d.spot, p, round(to_bb * 4) / 4 if to_bb < 30 else 30)] += 1
                    if d.spot == 'vs_open':
                        C[(G, 'pfx', '3bet_x', round(d.to / d.face_to, 1))] += 1
                    elif d.spot == 'vs_3bet':
                        C[(G, 'pfx', '4bet_x', round(d.to / d.face_to, 1))] += 1
                    if d.nr == 0:
                        open_pos = p
                    elif d.nr == 1:
                        tb_pos = p
                continue
            if pot_type is None:
                pot_type = 'SRP' if H.pf_raises == 1 else ('3BP' if H.pf_raises == 2 else (
                    'limped' if H.pf_raises == 0 else '4BP+'))
            stn = ('', 'flop', 'turn', 'river')[d.st]
            hu = 'HU' if d.nact == 2 else 'MW'
            ip = 'IP' if d.ip else 'OOP'
            a = ('fold', 'check', 'call', 'bet', 'raise')['fxcbr'.index(d.act)]
            C[(G, 'po', stn, d.spot, pot_type, hu, ip, a)] += 1
            C[(G, 'po', stn, d.spot, pot_type, hu, ip, 'n')] += 1
            if d.act == 'b':
                sz = 100.0 * d.amt / d.pot if d.pot else 0
                C[(G, 'bsize', stn, d.spot, size_bucket(sz))] += 1
                C[(G, 'bsize_sum', stn, d.spot)] += sz
                C[(G, 'bsize_n', stn, d.spot)] += 1
                barrels[d.p] += 1 if barrels[d.p] == d.st - 1 else 0
                if d.st == 3:
                    river_bettor = d.p
                    river_bet_size = sz
            if d.st == 1 and d.spot == 'cbet' and pot_type == 'SRP' and hu == 'HU':
                C[(G, 'cbtex', L.texture_bucket(H.board[:3]), ip, a)] += 1
                C[(G, 'cbtex', L.texture_bucket(H.board[:3]), ip, 'n')] += 1
            if d.spot == 'vs_bet':
                if d.checked:
                    C[(G, 'xr', stn, pot_type, hu, a)] += 1
                    C[(G, 'xr', stn, pot_type, hu, 'n')] += 1
                    if d.st == 3 and d.act == 'r':
                        river_xr = d.p
                if hu == 'HU' and d.nr == 1:
                    base = d.pot - d.face_to
                    fsz = 100.0 * d.face_to / base if base > 0 else 0
                    fb = '<40%' if fsz < 40 else ('40-60%' if fsz < 60 else ('60-85%' if fsz < 85 else ('85-110%' if fsz < 110 else '>110%')))
                    C[(G, 'facesize', stn, fb, a)] += 1
                    C[(G, 'facesize', stn, fb, 'n')] += 1
                if d.vs_cbet:
                    C[(G, 'fcb', stn, pot_type, hu, ip, a)] += 1
                    C[(G, 'fcb', stn, pot_type, hu, ip, 'n')] += 1
        # ---- showdown-revealed ranges (only hands that reached showdown with cards shown)
        if H.showdown and len(H.board) == 5:
            band = stake_band(stake)
            def strength_of(i):
                c = cards[i]
                if not c:
                    return None
                return L.STRENGTH[L.strength(L.split_cards(c), H.board)]
            rb = river_bettor
            if rb is not None and rb in H.live:
                # the river bet was called (showdown reached with the bettor live)
                s = strength_of(rb)
                szb = '<=55%' if river_bet_size <= 55 else ('55-100%' if river_bet_size <= 100 else '>100%')
                if s:
                    SD[(band, 'river bet called: bettor', szb, s)] += 1
                    SD[(band, 'river bet called: bettor', 'all', s)] += 1
                    if barrels.get(rb, 0) >= 3:
                        SD[(band, 'triple barrel called: bettor', 'all', s)] += 1
                else:
                    SD[(band, 'river bet called: bettor', szb, 'not shown')] += 1
                for i in H.live:
                    if i != rb:
                        s2 = strength_of(i)
                        SD[(band, 'river bet: caller', 'all', s2 or 'not shown')] += 1
            if river_xr is not None and river_xr in H.live:
                s = strength_of(river_xr)
                SD[(band, 'river check-raise called: raiser', 'all', s or 'not shown')] += 1
            if H.pf_raises == 2 and H.threebettor is not None:
                # players who called the 3-bet preflop and reached showdown: shown preflop class group
                for i in H.live:
                    if i != H.threebettor and cards[i]:
                        SD[(band, '3-bet called: caller class', 'all', group(L.hand_class(cards[i])))] += 1
                    if i == H.threebettor and cards[i]:
                        SD[(band, '3-bettor at showdown: class', 'all', group(L.hand_class(cards[i])))] += 1
    Q['distinct times in file'] += len(times)
    Q['files'] += 1
    if len(times) == 1 and len(parsed) > 1:
        Q['files with one time stamp for every hand'] += 1
    # keep players keyed by site+stake (names are obfuscated per site)
    PLk = {(site, stake, k): v for k, v in PL.items()}
    return C, PLk, SD, Q


def _post_idx(p, pos):
    order = ['SB', 'BB', 'EP', 'U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN']
    return order.index(p)


def group(hc):
    """theta's hand groups (models.md)"""
    if hc is None:
        return None
    if len(hc) == 2:
        return 'pair'
    hi, lo, s = hc[0], hc[1], hc[2] == 's'
    BR = 'AKQJT'
    if hi == 'A':
        return 'suited_ace' if s else 'offsuit_ace'
    if hi in BR and lo in BR:
        return 'suited_broadway' if s else 'offsuit_broadway'
    if s and L.RV[hi] - L.RV[lo] <= 2:
        return 'suited_connector'
    return 'suited_other' if s else 'offsuit_other'


def main():
    root, outp = sys.argv[1], sys.argv[2]
    workers = 10
    sample = None
    if '--workers' in sys.argv:
        workers = int(sys.argv[sys.argv.index('--workers') + 1])
    if '--sample' in sys.argv:
        sample = int(sys.argv[sys.argv.index('--sample') + 1])
    jobs = []
    for folder in sorted(os.listdir(root)):
        m = FOLDER_RE.match(folder)
        if not m:
            continue
        site, stake = m.group(1), int(m.group(2))
        files = []
        for dp, dn, fn in os.walk(os.path.join(root, folder)):
            for f in fn:
                if f.endswith('.phhs'):
                    files.append(os.path.join(dp, f))
        files.sort()
        if sample:
            files = files[:sample]
        for f in files:
            jobs.append((f, site, stake))
    jobs.sort(key=lambda j: -os.path.getsize(j[0]))
    t0 = time.time()
    C, PL, SD, Q = Counter(), {}, Counter(), Counter()
    with Pool(workers) as pool:
        for k, (c, pl, sd, q) in enumerate(pool.imap_unordered(work, jobs, chunksize=4)):
            C.update(c)
            SD.update(sd)
            Q.update(q)
            for key, v in pl.items():
                o = PL.get(key)
                if o is None:
                    PL[key] = v
                else:
                    for j in range(5):
                        o[j] += v[j]
            if k % 1000 == 0:
                print(f'{k}/{len(jobs)} files {time.time() - t0:.0f}s hands {Q["hands read"]}', flush=True)
    Q['seconds'] = round(time.time() - t0, 1)
    with open(outp, 'wb') as f:
        pickle.dump({'C': C, 'PL': PL, 'SD': SD, 'Q': Q, 'files': len(jobs)}, f)
    print(dict(Q))


if __name__ == '__main__':
    main()
