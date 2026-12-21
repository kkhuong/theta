# Makes the argument file of one variance run: the Octopi 20bb benchmark (8-max, SB 0.5 / BB 1, ante 0.125 bb from
# every player on top of the stack, ChipEV, abstraction 1024/256/256) or the 6-max spot, with deals, seed, runouts.
import json, sys
spot, deals, seed, runouts, out = sys.argv[1], int(float(sys.argv[2])), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
if spot == 'octopi':
    a = json.load(open('../octopi20_2026-12-14/octopi20_theta.args.json'))
    a.pop('save', None)
else:
    a = json.load(open('sixmax_args.json'))
a.update({'iterations': deals, 'seed': seed, 'runouts': runouts, 'full': True, 'threads': 0,
          'nodes': {'open': ['[]'], 'depth': 7}, 'cache': False})
import os
if os.environ.get('ABSTRACTION'):
    a['abstraction'] = os.environ['ABSTRACTION']
if os.environ.get('THREADS'):
    a['threads'] = int(os.environ['THREADS'])
json.dump(a, open(out, 'w'))
