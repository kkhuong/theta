"""PHH reader + hand replay for the 2026-12-16 PHH study (theta results).

Reads PHH text (.phh one hand, .phhs many hands under [n] headers) as plain text:
nothing in the data is ever executed. Replays the action list to label every
player decision with street, pot, price and the spot names theta's player
models use (docs/reference/models.md).
"""
import re
from itertools import combinations

RANKS = '23456789TJQKA'
RV = {r: i + 2 for i, r in enumerate(RANKS)}
STR_RE = re.compile(r"'([^']*)'")
HDR_RE = re.compile(r'(?m)^\[\d+\]\s*$')
NONBLIND = ['U9', 'U8', 'U7', 'LJ', 'HJ', 'CO', 'BTN']


def _num(x):
    x = x.strip()
    if x == 'inf':
        return float('inf')
    try:
        return float(x)
    except ValueError:
        return x


def iter_blocks(text, multi):
    if not multi:
        yield text
        return
    for part in HDR_RE.split(text):
        if 'actions' in part:
            yield part


def parse(block):
    h = {}
    for line in block.split('\n'):
        k, sep, v = line.partition(' = ')
        if not sep:
            continue
        k = k.strip()
        v = v.strip()
        if k in ('actions', 'players'):
            h[k] = STR_RE.findall(v)
        elif v.startswith('['):
            h[k] = [_num(x) for x in v[1:-1].split(',') if x.strip()]
        elif v.startswith("'"):
            h[k] = v[1:-1]
        else:
            h[k] = v
    return h


def positions(n):
    """p1 = SB, p2 = BB, then clockwise to the BTN (our names, counted back from the BB)."""
    if n < 3:
        return None
    rest = n - 2
    nb = NONBLIND[-rest:] if rest <= len(NONBLIND) else ['EP'] * (rest - len(NONBLIND)) + NONBLIND
    return ['SB', 'BB'] + nb


def hand_class(cards):
    """'AsKd' -> 'AKo'; None when unknown."""
    if not cards or '?' in cards or len(cards) != 4:
        return None
    r1, s1, r2, s2 = cards[0], cards[1], cards[2], cards[3]
    if RV[r1] < RV[r2]:
        r1, s1, r2, s2 = r2, s2, r1, s1
    if r1 == r2:
        return r1 + r2
    return r1 + r2 + ('s' if s1 == s2 else 'o')


def grid_order():
    R = 'AKQJT98765432'
    out = []
    for i in range(13):
        for j in range(13):
            if i == j:
                out.append(R[i] + R[j])
            elif i < j:
                out.append(R[i] + R[j] + 's')
            else:
                out.append(R[j] + R[i] + 'o')
    return out


def class_combos(c):
    return 6 if len(c) == 2 else (4 if c[2] == 's' else 12)


def split_cards(s):
    return [s[i:i + 2] for i in range(0, len(s), 2)]


# ---------------------------------------------------------------- hand values
def _straight_high(rset):
    if 14 in rset:
        rset = rset | {1}
    best = 0
    for hi in range(14, 4, -1):
        if all((hi - k) in rset for k in range(5)):
            return hi
    return best


def category(cards):
    """Category 0..8 of the best 5 of the cards: 0 high, 1 pair, 2 two pair, 3 trips,
    4 straight, 5 flush, 6 full house, 7 quads, 8 straight flush."""
    ranks = [RV[c[0]] for c in cards]
    suits = [c[1] for c in cards]
    cnt = {}
    for r in ranks:
        cnt[r] = cnt.get(r, 0) + 1
    flush_s = None
    for s in 'cdhs':
        if suits.count(s) >= 5:
            flush_s = s
    if flush_s:
        fr = {RV[c[0]] for c in cards if c[1] == flush_s}
        if _straight_high(fr):
            return 8
    vals = sorted(cnt.values(), reverse=True)
    if vals[0] >= 4:
        return 7
    if vals[0] == 3 and len(vals) > 1 and vals[1] >= 2:
        return 6
    if flush_s:
        return 5
    if _straight_high(set(ranks)):
        return 4
    if vals[0] == 3:
        return 3
    if vals[0] == 2 and len(vals) > 1 and vals[1] == 2:
        return 2
    if vals[0] == 2:
        return 1
    return 0


STRENGTH = ['air', 'weak pair', 'top pair/overpair', 'two pair', 'set/trips', 'straight+']


def strength(hole, board):
    """Coarse made-hand class of the hole cards on this board (index into STRENGTH)."""
    hr = [RV[c[0]] for c in hole]
    br = [RV[c[0]] for c in board]
    call = category(hole + board)
    cboard = category(board) if len(board) >= 5 else (1 if len(set(br)) < len(br) else 0)
    if call >= 4 and call > cboard:
        return 5
    bmax = max(br)
    if hr[0] == hr[1]:
        p = hr[0]
        if p in br:
            return 4
        return 2 if p > bmax else 1
    hits = [r for r in hr if r in br]
    if len(hits) == 2:
        return 3
    if len(hits) == 1:
        r = hits[0]
        if br.count(r) >= 2:
            return 4
        return 2 if r == bmax else 1
    return 0


def draws(hole, board):
    """(flush draw, straight draw kind 0 none/1 gutshot/2 open-ender) on flop or turn, using a hole card."""
    if len(board) >= 5:
        return (0, 0)
    cards = hole + board
    fd = 0
    for s in 'cdhs':
        if sum(1 for c in cards if c[1] == s) == 4 and any(c[1] == s for c in hole):
            fd = 1
    rs = {RV[c[0]] for c in cards}
    if _straight_high(rs):
        return (fd, 0)
    outs = 0
    for r in range(2, 15):
        if r in rs:
            continue
        hi = _straight_high(rs | {r})
        if hi:
            # must use a hole card
            used = {hi - k for k in range(5)} | ({14} if hi == 5 else set())
            if any(RV[c[0]] in used for c in hole):
                outs += 1
    return (fd, 2 if outs >= 2 else (1 if outs == 1 else 0))


def texture(flop):
    """Coarse flop buckets: (suit, high, paired, connected)."""
    rs = sorted((RV[c[0]] for c in flop), reverse=True)
    ss = {c[1] for c in flop}
    suit = 'monotone' if len(ss) == 1 else ('two-tone' if len(ss) == 2 else 'rainbow')
    paired = len(set(rs)) < 3
    hi = rs[0]
    high = 'A-high' if hi == 14 else ('K/Q-high' if hi >= 12 else ('J/T-high' if hi >= 10 else '9-high or lower'))
    u = sorted(set(rs))
    conn = (not paired) and (u[-1] - u[0] <= 4 or (14 in u and sorted([1 if x == 14 else x for x in u])[-1] - 1 <= 4))
    return suit, high, paired, conn


def texture_bucket(flop):
    suit, high, paired, conn = texture(flop)
    if paired:
        return 'paired'
    if suit == 'monotone':
        return 'monotone'
    return high + (' connected' if conn else '')


# ------------------------------------------------------------------- replay
class Dec:
    __slots__ = ('st', 'p', 'act', 'amt', 'to', 'pot', 'tocall', 'nr', 'spot', 'first', 'allin',
                 'checked', 'vs_cbet', 'ip', 'nact', 'raiser', 'face_to', 'prev_to', 'nlimp', 'ncall')

    def __repr__(self):
        return f'Dec({self.st},{self.p},{self.act},{self.to},{self.pot},{self.spot})'


class Hand:
    pass


def _refund(sbet, contrib, refunded):
    """Return the uncalled part of the biggest bet of a street (folded or all-in for less)."""
    if len(sbet) < 2:
        return
    order = sorted(range(len(sbet)), key=lambda k: -sbet[k])
    top, second = order[0], order[1]
    extra = sbet[top] - sbet[second]
    if extra > 1e-9:
        sbet[top] -= extra
        contrib[top] -= extra
        refunded[top] += extra


def replay(h):
    """Replay a parsed hand. Returns a Hand or None (unsupported). Amounts stay in the file's units."""
    acts = h.get('actions')
    blinds = h.get('blinds_or_straddles')
    if not acts or not blinds:
        return None
    n = len(blinds)
    H = Hand()
    H.n = n
    H.pos = positions(n)
    antes = h.get('antes') or [0] * n
    stacks = h.get('starting_stacks') or [float('inf')] * n
    H.stacks = stacks
    H.bb = blinds[1] if n >= 2 else 0
    H.extra_blinds = sum(1 for b in blinds[2:] if b) if n > 2 else 0
    H.hole = [None] * n
    H.shown = [None] * n
    H.board = []
    H.decs = []
    contrib = [antes[i] + blinds[i] for i in range(n)]
    sbet = list(blinds)
    refunded = [0.0] * n
    cur = max(blinds)
    folded = [False] * n
    allin = [False] * n
    st = 0
    nr = 0                       # bets/raises on this street (preflop: raises over the blind)
    acted = [False] * n          # acted on this street
    checked = [False] * n
    last_aggr = None             # last bettor/raiser this street
    prev_aggr = None             # last aggressor of the previous street
    pf_aggr = None
    H.street_start_active = {}
    # preflop history per player
    pf_role = [None] * n         # 'limp', 'open' (first raise), 'raise2' (later raise), 'call'
    first_pf = [True] * n
    cbet_this_street = False     # first bet on this street was a c-bet
    nlimp = 0
    ncall = 0                    # callers of the current raise (preflop)
    last_raise_to = cur
    face_by = {}
    H.saw = [0] * n              # highest street reached without folding (0 pre, 1 flop ...)
    H.vpip = [False] * n
    H.pfr = [False] * n
    H.pf_raises = 0
    H.limpers = 0
    H.opener = None
    H.threebettor = None
    H.ok = True
    order_pos = None
    for a in acts:
        parts = a.split()
        if not parts:
            continue
        if parts[0] == 'd':
            if parts[1] == 'dh':
                i = int(parts[2][1:]) - 1
                if 0 <= i < n:
                    H.hole[i] = parts[3] if '?' not in parts[3] else None
            elif parts[1] == 'db':
                cards = split_cards(parts[2])
                H.board += cards
                st += 1
                _refund(sbet, contrib, refunded)
                # new street
                sbet = [0] * n
                cur = 0
                prev_aggr = last_aggr
                if st == 1:
                    pf_aggr = last_aggr
                last_aggr = None
                nr = 0
                acted = [False] * n
                checked = [False] * n
                cbet_this_street = False
                last_raise_to = 0
                live = [i for i in range(n) if not folded[i]]
                H.street_start_active[st] = live
                for i in live:
                    H.saw[i] = st
            continue
        p = parts[0]
        if not p.startswith('p'):
            continue
        i = int(p[1:]) - 1
        if not (0 <= i < n):
            H.ok = False
            return H
        verb = parts[1]
        if verb == 'sm':
            if len(parts) > 2 and '?' not in parts[2]:
                H.shown[i] = parts[2]
            continue
        if verb not in ('f', 'cc', 'cbr'):
            continue
        d = Dec()
        d.st = st
        d.p = i
        d.pot = sum(contrib)
        d.tocall = cur - sbet[i]
        d.nr = nr
        d.first = not acted[i]
        d.checked = checked[i]
        d.vs_cbet = cbet_this_street
        d.raiser = last_aggr
        d.face_to = cur
        d.prev_to = last_raise_to
        d.nlimp = nlimp
        d.ncall = ncall
        live = [k for k in range(n) if not folded[k]]
        d.nact = len(live)
        d.allin = False
        # in position = acts last among live players postflop (highest index; BTN is last)
        d.ip = (i == max(live)) if st > 0 else None
        # spot
        if st == 0:
            if first_pf[i]:
                if nr == 0:
                    d.spot = 'vs_limp' if nlimp > 0 else 'rfi'
                elif nr == 1:
                    d.spot = 'vs_open'
                else:
                    d.spot = 'cold_vs_3bet'
            else:
                r = pf_role[i]
                if r == 'open':
                    d.spot = 'vs_3bet'
                elif r == 'raise2':
                    d.spot = 'vs_4bet'
                elif r == 'limp':
                    d.spot = 'limp_vs_raise'
                else:
                    d.spot = 'call_vs_raise'
        else:
            if nr == 0:
                if prev_aggr is not None and prev_aggr == i:
                    d.spot = 'cbet'
                elif prev_aggr is not None and not folded[prev_aggr] and not acted[prev_aggr] and i < prev_aggr:
                    d.spot = 'lead'
                else:
                    d.spot = 'stab'
            elif nr == 1:
                d.spot = 'vs_bet'
            else:
                d.spot = 'vs_raise'
        if verb == 'f':
            d.act = 'f'
            d.amt = 0
            d.to = sbet[i]
            folded[i] = True
        elif verb == 'cc':
            amt = cur - sbet[i]
            if amt <= 0:
                d.act = 'x'
                d.amt = 0
                checked[i] = True
            else:
                room = stacks[i] - contrib[i]
                if amt >= room:
                    amt = room
                    allin[i] = True
                    d.allin = True
                d.act = 'c'
                d.amt = amt
                contrib[i] += amt
                sbet[i] += amt
                if st == 0:
                    H.vpip[i] = True
                    if nr == 0:
                        nlimp += 1
                        H.limpers += 1
                        if pf_role[i] is None:
                            pf_role[i] = 'limp'
                    else:
                        ncall += 1
                        pf_role[i] = 'call'
            d.to = sbet[i]
        else:  # cbr
            to = float(parts[2])
            amt = to - sbet[i]
            room = stacks[i] - contrib[i]
            if amt >= room - 1e-9:
                allin[i] = True
                d.allin = True
            d.act = 'r' if (st == 0 or nr > 0) else 'b'
            d.amt = amt
            d.to = to
            contrib[i] += amt
            sbet[i] = to
            last_raise_to = cur
            cur = max(cur, to)
            if st > 0 and nr == 0:
                cbet_this_street = (d.spot == 'cbet')
            nr += 1
            last_aggr = i
            if st == 0:
                H.vpip[i] = True
                H.pfr[i] = True
                H.pf_raises += 1
                if nr == 1:
                    pf_role[i] = 'open'
                    H.opener = i
                else:
                    pf_role[i] = 'raise2'
                    if nr == 2:
                        H.threebettor = i
                ncall = 0
        acted[i] = True
        if st == 0:
            first_pf[i] = False
        H.decs.append(d)
    _refund(sbet, contrib, refunded)
    H.folded = folded
    H.refunded = refunded
    H.allin = allin
    H.contrib = contrib
    H.pf_aggr = pf_aggr if st >= 1 else last_aggr
    live = [k for k in range(n) if not folded[k]]
    H.showdown = len(live) >= 2
    H.live = live
    H.streets = st
    fs = h.get('finishing_stacks')
    win = h.get('winnings')
    H.profit = None
    H.won = None
    if fs and len(fs) == n and all(isinstance(x, float) for x in fs) and all(x != float('inf') for x in stacks):
        H.profit = [fs[k] - stacks[k] for k in range(n)]
        H.won = [H.profit[k] + contrib[k] > 0 for k in range(n)]
    elif win and len(win) == n and all(isinstance(x, float) for x in win):
        H.profit = [win[k] - contrib[k] for k in range(n)]
        H.won = [win[k] > 0 for k in range(n)]
    return H


def eval7(cards):
    """Comparable rank tuple of the best 5-card hand among the cards (5 to 7 cards)."""
    ranks = sorted((RV[c[0]] for c in cards), reverse=True)
    cnt = {}
    for r in ranks:
        cnt[r] = cnt.get(r, 0) + 1
    bys = {}
    for c in cards:
        bys.setdefault(c[1], []).append(RV[c[0]])
    flush = None
    for s, rs in bys.items():
        if len(rs) >= 5:
            flush = sorted(rs, reverse=True)
    if flush:
        sh = _straight_high(set(flush))
        if sh:
            return (8, sh)
    groups = sorted(cnt.items(), key=lambda kv: (kv[1], kv[0]), reverse=True)
    if groups[0][1] == 4:
        q = groups[0][0]
        return (7, q, max(r for r in ranks if r != q))
    if groups[0][1] == 3:
        t = groups[0][0]
        pairs = [r for r, c in groups[1:] if c >= 2]
        if pairs:
            return (6, t, max(pairs))
    if flush:
        return (5,) + tuple(flush[:5])
    sh = _straight_high(set(ranks))
    if sh:
        return (4, sh)
    if groups[0][1] == 3:
        t = groups[0][0]
        k = [r for r in ranks if r != t][:2]
        return (3, t) + tuple(k)
    pairs = [r for r, c in groups if c == 2]
    if len(pairs) >= 2:
        p1, p2 = pairs[0], pairs[1]
        k = max(r for r in ranks if r != p1 and r != p2)
        return (2, p1, p2, k)
    if len(pairs) == 1:
        p = pairs[0]
        return (1, p) + tuple([r for r in ranks if r != p][:3])
    return (0,) + tuple(ranks[:5])


DECK = [r + s for r in RANKS for s in 'cdhs']
