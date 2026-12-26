#!/usr/bin/env python3
"""Several builds (or environments) of theta-postflop's example `cpu_speed` against the first, in rotated order.

    rotate.py ROUNDS OUT.jsonl CASE ... -- NAME=BINARY[,ENV=VALUE] ...     CASE = kind:board:storage:iterations:checks
    TH=threads (default 4)

Every round runs each arm once, a fresh process each; the starting arm rotates and the direction alternates. Appends every
run to OUT.jsonl (tables.py makes the README's tables from it) and prints the medians of the paired ratios."""
import json,os,statistics as st,subprocess,sys
R=int(sys.argv[1]); out=sys.argv[2]; i=sys.argv.index("--"); cases=sys.argv[3:i]; arms=[]
for a in sys.argv[i+1:]:
    n,b=a.split("=",1); b,*e=b.split(","); arms.append((n,b,dict(x.split("=",1) for x in e)))
th=os.environ.get("TH","4")
for c in cases:
    k,bd,sto,it,ck=c.split(":"); T={n:[] for n,_,_ in arms}
    for r in range(R):
        s=r%len(arms); order=arms[s:]+arms[:s]
        if (r//len(arms))%2: order=order[::-1]
        for n,b,e in order:
            t=json.loads(subprocess.run([b,k,bd,sto,it,ck],env=dict(os.environ,RAYON_NUM_THREADS=th,**e),capture_output=True,text=True,check=True).stdout)
            t.update(arm=n,round=r,threads=int(th),rest_s=t["iterate_s"]-t["first_s"]); T[n].append(t); open(out,"a").write(json.dumps(t)+"\n")
    b0=T[arms[0][0]]; bits={x["bits"] for v in T.values() for x in v}
    line=f"{k} {bd} {sto}: {arms[0][0]} {st.median(x['first_s'] for x in b0):.3f}+{st.median(x['rest_s'] for x in b0):.3f}/{st.median(x['check_s'] for x in b0):.3f}s"
    for n,_,_ in arms[1:]:
        for key,l in (("first_s","1st"),("rest_s","rest"),("check_s","ck")):
            q=sorted(y[key]/x[key] for x,y in zip(b0,T[n]) if x[key]>0)
            if q: line+=f" | {n} {l} {st.median(q):.3f} [{q[len(q)//4]:.2f}-{q[-1-len(q)//4]:.2f}]"
    print(line+" | bits "+("same" if len(bits)==1 else "DIFFER"),flush=True)
