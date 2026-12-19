# snake mkargs.py NAME '{"flops":8,...}'  -> NAME.args.json (Octopi 20bb tree from ../octopi20_2026-12-14)
import json, sys
base = json.load(open('../realize_2026-12-14/realize20.args.json'))
post = {"type": "realization"}
post.update(json.loads(sys.argv[2]))
base['postflop'] = post
if len(sys.argv) > 3:
    base['iterations'] = int(sys.argv[3])
json.dump(base, open(sys.argv[1] + '.args.json', 'w'), indent=1)
print(sys.argv[1], post)
