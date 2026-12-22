import os, json, subprocess, sys
spot, iters, every = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
for algo in sys.argv[4:]:
    d=json.load(open(spot)); d['iterations']=iters; d['check_every']=every; d['target_exploitability']=0.0; d['detail_depth']=0; d['algorithm']=algo
    d.pop('lines',None)
    json.dump(d,open('sched_tmp.json','w'))
    out=json.loads(subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../target-engine2/release/examples/solve'),'sched_tmp.json'],capture_output=True,text=True).stdout)
    print(algo, out['seconds'], [ (c['iteration'], {k:v for k,v in c.items() if k not in ('iteration','cpu_seconds','seconds')}) for c in out['convergence']][:8])
