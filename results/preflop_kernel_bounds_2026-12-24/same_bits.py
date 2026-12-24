# Same bits before and after, both preflop kernels on software Vulkan (gpu_only), over players, payoffs, antes, depths.
import json,subprocess,sys,os,time
from concurrent.futures import ThreadPoolExecutor
W=os.path.dirname(os.path.abspath(__file__)); A,B=sys.argv[1:3]
SKIP=("elapsed","_ms","seconds","time","session","speed","est_","memory","rss","footprint","allocated")
EXACT={"build_s","solve_s","total_s","save_s","load_s","id","ms","created","updated","handle","ram_bytes","rate","device_s"}
def strip(v):
    if isinstance(v,dict): return {k:strip(x) for k,x in v.items() if k not in EXACT and not any(s in k for s in SKIP)}
    if isinstance(v,list): return [strip(x) for x in v]
    return v
stacks=[20,14,30,9,25,18,12,40,16]
bubble=[50,30,20]
antes={"none":dict(ante=0,ante_type="regular"),"each":dict(ante=0.125,ante_type="regular"),"bb_ante_first":dict(ante=1,ante_type="bb_ante_first"),"bb_blind_first":dict(ante=1,ante_type="bb_blind_first")}
def eq(kind,n):
    pay=[50,30,20,12,8,6,5,4,3][:max(2,n-1)] if n>2 else [60,40]
    if kind=="chipev": return None
    if kind=="icm": return dict(model="icm",payouts=pay)
    if kind=="satellite": return dict(model="icm",payouts=[10]*max(1,n-1))
    if kind=="knockout": return dict(model="icm",payouts=pay,bounty=dict(type="knockout",amount=5)) 
    if kind=="pko": return dict(model="icm",payouts=pay,bounty=dict(type="progressive",bounties=[3+i for i in range(n)],factor=0.5))
cases=[]
an=list(antes)
i=0
for n in range(2,10):
    for kind in ("chipev","icm","satellite","knockout","pko"):
        a=an[i%4]; i+=1
        tree="simple" if n in(3,4,5) and kind in("icm","chipev") else None
        c=dict(stacks=stacks[:n],big_blind=1,small_blind=0.5,**antes[a],engine="monte_carlo",iterations=6000,threads=1,seed=7+n,device="gpu_only",runouts=[1,8,16][i%3],sampling=["plain","explore","pruned"][i%3])
        if tree: c["tree"]=dict(type="general",sizes_open_others="2bb",sizes_open_bu="2bb",sizes_open_sb="3bb",allowed_flats_per_raise=[0,1])
        e=eq(kind,n)
        if e: c["equity"]=e
        cases.append((f"mc {n}p {kind} {a} runouts {c['runouts']} {c['sampling']}"+(" raises" if tree else ""),c))
i=0
for n in range(2,10):
    for depth in ({2:(1,3,5,7),3:(1,3,4),4:(1,2,3),5:(1,2),6:(1,2),7:(1,2),8:(1,),9:(1,)}[n]):
        for kind in ("icm","satellite","knockout","pko"):
            if n>=6 and depth==2 and kind!=("icm","pko","satellite")[n%3]: continue
            a=an[(i+i//4)%4]; i+=1
            e=eq(kind,n); e["model"]="fgs"; e["depth"]=depth
            c=dict(stacks=stacks[:n],big_blind=1,small_blind=0.5,**antes[a],equity=e,iterations=20,device="gpu",max_active=3)
            cases.append((f"fgs {n}p depth {depth} {kind} {a}",c))
def run(exe,c,env):
    r=subprocess.run([exe,"call","nash",json.dumps(c),"--json"],capture_output=True,text=True,env={**os.environ,"THETA_CACHE":"off","THETA_TUNE":"off","THETA_THREADS":"1","THETA_X86_LEVEL":"baseline",**env})
    try: return json.loads(r.stdout)
    except ValueError: return {"error":(r.stdout+r.stderr)[-400:]}
def one(x):
    name,c=x; a=run(A,c,{}); b=run(B,c,{})
    ra=(b.get("run") or {}); used=ra.get("fgs",{}) if name.startswith("fgs") else ra
    err=a.get("error") or b.get("error")
    same=json.dumps(strip(a),sort_keys=True)==json.dumps(strip(b),sort_keys=True)
    return name,same,err,used
if __name__=="__main__":
    if len(sys.argv)>3: cases=cases[int(sys.argv[3])::int(sys.argv[4])]
    t=time.time(); bad=0
    with ThreadPoolExecutor(3) as ex:
        for name,same,err,used in ex.map(one,cases):
            bad+=(not same) or bool(err)
            print("SAME" if same and not err else "DIFF",name,"|",used.get("device"),used.get("gpu_kernel"),used.get("gpu_hands",""),used.get("cpu_small_batch_hands",""),str(err or "")[:300],str(used.get("device_note") or used.get("gpu_failure") or "")[:160],flush=True)
    print(len(cases),"cases,",bad,"bad,",round(time.time()-t),"s")
