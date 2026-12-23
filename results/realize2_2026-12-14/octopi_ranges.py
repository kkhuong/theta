# snake octopi_ranges.py LINE CODE -> range text of the actor taking CODE at LINE in Octopi's 20bb library
import os, json, sys
d = json.load(open(os.path.expanduser('~/Code/poker-coach/reports/charts/octopi/octopi_cev_8max_20bb.json')))
R = 'AKQJT98765432'
def rng(line, code, reach=None):
    for k, n in d['nodes'].items():
        if n['line'] == line:
            i = [a['code'] for a in n['actions']].index(code)
            f = n['f'][i]
            out = []
            for a in range(13):
                for b in range(13):
                    w = f[a * 13 + b] / 100
                    name = R[a] + R[b] if a == b else (R[a] + R[b] + 's' if a < b else R[b] + R[a] + 'o')
                    if w > 0.001: out.append(f'{name}:{w:.3f}')
            return ','.join(out), n['actor']
    raise SystemExit('no line ' + line)
if __name__ == '__main__':
    print(rng(sys.argv[1], sys.argv[2])[0])
