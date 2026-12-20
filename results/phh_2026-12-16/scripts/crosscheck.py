"""Cross-check the fast PHH reader against Python's own TOML parser (tomllib), and read the small folders.

snake -I crosscheck.py <unzipped data dir>
- every Pluribus and WSOP hand and the five single-hand files: parsed with tomllib (all of them)
- HandHQ: the first file of every folder, every hand in it, parsed both ways and compared field by field
- ONG (finishing stacks given): a folding player's loss must equal what the replay says he put in
"""
import sys, os, tomllib
from collections import Counter
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import phhlib as L

root = sys.argv[1]
Q = Counter()


def cmp(fast, tom):
    for k in ('actions', 'players', 'blinds_or_straddles', 'starting_stacks', 'antes'):
        a, b = fast.get(k), tom.get(k)
        if b is None:
            continue
        if k in ('actions', 'players'):
            if a != list(b):
                return k
        else:
            if len(a) != len(b) or any(abs(float(x) - float(y)) > 1e-9 for x, y in zip(a, b)
                                       if not (x == float('inf') and y == float('inf'))):
                return k
    return None


# single-hand folders
for sub in ('pluribus', 'wsop'):
    for dp, dn, fn in os.walk(os.path.join(root, sub)):
        for f in fn:
            if not f.endswith('.phh'):
                continue
            txt = open(os.path.join(dp, f)).read()
            t = tomllib.loads(txt)
            Q[sub + ' hands'] += 1
            Q[sub + ' variant ' + t['variant']] += 1
            bad = cmp(L.parse(txt), t)
            if bad:
                Q[sub + ' mismatch ' + bad] += 1
            if sub == 'wsop':
                Q['wsop players ' + str(len(t['players']))] += 1
                Q['wsop antes ' + str([a for a in t['antes'] if a][:1])] += 1
for f in sorted(os.listdir(root)):
    if f.endswith('.phh'):
        t = tomllib.loads(open(os.path.join(root, f)).read())
        Q['single file %s: %s, %s' % (f, t['variant'], t.get('event', ''))] += 1

# HandHQ: first file of each folder
hq = os.path.join(root, 'handhq')
for folder in sorted(os.listdir(hq)):
    files = []
    for dp, dn, fn in os.walk(os.path.join(hq, folder)):
        files += [os.path.join(dp, x) for x in fn if x.endswith('.phhs')]
    files.sort()
    if not files:
        continue
    txt = open(files[0], encoding='utf-8', errors='replace').read()
    for b in L.iter_blocks(txt, True):
        Q['handhq hands compared'] += 1
        try:
            t = tomllib.loads(b)
        except Exception as e:
            Q['handhq tomllib error: ' + type(e).__name__] += 1
            continue
        fast = L.parse(b)
        bad = cmp(fast, t)
        if bad:
            Q['handhq mismatch ' + bad] += 1
        if 'finishing_stacks' in t and len(t['blinds_or_straddles']) > 2 and not any(t['blinds_or_straddles'][2:]):
            H = L.replay(fast)
            if H and H.ok:
                fs = t['finishing_stacks']
                for i in range(H.n):
                    if H.folded[i]:
                        Q['ONG folder checks'] += 1
                        if abs((fs[i] - t['starting_stacks'][i]) + H.contrib[i]) > 1e-6:
                            Q['ONG folder loss != contribution'] += 1
for k, v in sorted(Q.items()):
    print(f'{v:>8}  {k}')
