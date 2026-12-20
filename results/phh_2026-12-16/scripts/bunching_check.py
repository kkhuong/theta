"""Empirical card removal in the Pluribus hands (all cards known): after k players fold first-in, how often do the
players still to act hold an ace / a broadway card, against the random-deal rate?
snake -I bunching_check.py <pluribus dir>"""
import sys, os, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import phhlib as L
from collections import Counter
root = sys.argv[1]
C = Counter()
for dp, dn, fn in os.walk(root):
    for f in fn:
        h = L.parse(open(os.path.join(dp, f)).read()); H = L.replay(h)
        # count first-in folds before the first non-fold
        k = 0
        for d in H.decs:
            if d.st == 0 and d.act == 'f' and d.spot == 'rfi':
                k += 1
            else:
                break
        order = [2, 3, 4, 5, 0, 1]
        rest = order[k + 1:] if k < 5 else [1]    # players behind the first non-folder, who have not acted yet
        cards_rest = [c for i in rest for c in L.split_cards(H.hole[i])]
        folded_cards = [c for i in order[:k] for c in L.split_cards(H.hole[i])]
        C[('n', k)] += 1
        C[('aces_rest', k)] += sum(1 for c in cards_rest if c[0] == 'A')
        C[('cards_rest', k)] += len(cards_rest)
        C[('bw_rest', k)] += sum(1 for c in cards_rest if c[0] in 'AKQJT')
        C[('aces_folded', k)] += sum(1 for c in folded_cards if c[0] == 'A')
        C[('cards_folded', k)] += len(folded_cards)
        C[('bw_folded', k)] += sum(1 for c in folded_cards if c[0] in 'AKQJT')
print('first-in folds | hands | aces in folded hands (x random) | broadways in folded hands (x random) | aces left in the other cards (x random)')
for k in range(1, 6):
    n = C[('n', k)]
    cf = C[('cards_folded', k)]
    af = C[('aces_folded', k)] / cf
    bf = C[('bw_folded', k)] / cf
    left = (4 * n - C[('aces_folded', k)]) / ((52 - 2 * k) * n)
    se = math.sqrt(af * (1 - af) / cf)
    print(f'{k} | {n} | {100*af:.2f}% ({af/(4/52):.2f}x, se {100*se:.2f}) | {100*bf:.1f}% ({bf/(20/52):.2f}x) | {100*left:.2f}% ({left/(4/52):.3f}x)')
