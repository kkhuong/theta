# How far off is the page's average EV of a preflop action with 3+ players? Weights of a class: reach x combos (the page), x the product of
# how many combos each other player who has acted (folded or in) leaves it, and the count over the deals (exact for two such players,
# dealt at random for more). Players still to act hold any two cards: the same number of ways for every hand.
#   python3 measure.py THETA_PROGRAM        needs numpy; about 25 minutes on one core
import itertools,json,os,subprocess,sys
import numpy as np
R='23456789TJQKA'; C=np.array(list(itertools.combinations(range(52),2)))
def cl(x,y):
    a,b=x//4,y//4; hi,lo=max(a,b),min(a,b); return 14*hi if hi==lo else (13*hi+lo if x%4==y%4 else 13*lo+hi)
K=np.array([cl(x,y) for x,y in C]); name=lambda k:(R[k//13]*2 if k//13==k%13 else R[k//13]+R[k%13]+'s' if k//13>k%13 else R[k%13]+R[k//13]+'o'); NI={name(k):k for k in range(169)}
REP=np.array([np.where(K==k)[0][0] for k in range(169)]); N=np.bincount(K,minlength=169)
share=lambda a,b:((C[a][:,None,:,None]==C[b][None,:,None,:]).any((2,3)))
FREE=~share(np.arange(1326),np.arange(1326))
def call(op,a):
    p=subprocess.run([sys.argv[1],'--json','call',op,json.dumps(a)],capture_output=True,text=True,env={**os.environ,'THETA_CACHE':'off','THETA_NO_UPDATE_CHECK':'1'})
    if p.returncode: sys.exit(p.stdout[-600:]+p.stderr[-600:])
    r=json.loads(p.stdout); return r.get('result',r)
def rng(t):
    w=np.zeros(169)
    for e in filter(None,(x.strip() for x in t.split(','))):
        s,_,f=e.partition(':'); f=float(f or 1); lo=None
        if s.endswith('+'): s=s[:-1]; lo='+'
        elif '-' in s: s,lo=s.split('-')
        h,l=R.index(s[0]),R.index(s[1]); kinds=[s[2]] if len(s)>2 else (['s','o'] if h!=l else [''])
        if h==l:
            to=12 if lo=='+' else R.index(lo[0]) if lo else h
            for r in range(min(h,to),max(h,to)+1): w[14*r]=f
        else:
            to=h-1 if lo=='+' else R.index(lo[1]) if lo else l
            for q in range(min(l,to),max(l,to)+1):
                for k in kinds: w[NI[R[h]+R[q]+k]]=f
    return w
def exact(ws,rs):
    ws=[w[K] for w in ws]
    if not ws: return np.ones(169)
    if len(ws)==1: return (FREE[REP]*ws[0]).sum(1)
    if len(ws)==2:
        out=np.zeros(169)
        for k,h in enumerate(REP):
            f=FREE[h]; u=ws[0]*f; v=ws[1]*f; out[k]=u@(FREE@v)
        return out
    out=np.zeros(169); n=300000 if len(ws)==3 else 60000
    for k,h in enumerate(REP):
        used=np.zeros((n,52),bool); used[:,C[h]]=True; w=np.ones(n)
        for q in ws:                                   # each player's hand from his own range free of h, thrown out where it meets another
            p=q*FREE[h]; t=p.sum(); d=rs.choice(1326,n,p=p/t); a,b=C[d].T; i=np.arange(n)
            w*=~(used[i,a]|used[i,b]); used[i,a]=True; used[i,b]=True; out[k]+=np.log(t)
        out[k]=np.exp(out[k])*w.mean()
    return out
def spot(title,args,minfreq=.005):
    r=call('nash',{**args,'detail':['evs','reach'],'nodes':{'open':['[]'],'depth':12},'display':'table_equity'} ); by={n['path']:n for n in r['nodes'] if n.get('type')=='decision'}; rs=np.random.default_rng(1); rows=[]
    def walk(p,rg,pr):
        n=by.get(p)
        if not n: return
        me=n['player']; others=[w for i,w in rg.items() if i!=me]
        ex=pp=None
        for a in n['actions']:
            m=rg.get(me,np.ones(169))*rng(a['range']); ev=np.array([np.nan if x is None else x for x in a.get('ev',[None]*169)],float); ok=(m>1e-6)&~np.isnan(ev)
            if a['action'][0]!='F' and ok.any() and pr*a['frequency']>minfreq and others:
                if ex is None: ex=exact(others,rs); pp=np.prod([(FREE[REP]*w[K]).sum(1) for w in others],0)
                av=lambda W:(np.where(ok,m*N*W*np.nan_to_num(ev),0).sum()/np.where(ok,m*N*W,0).sum())
                rows.append((abs(av(1)-av(ex)),p,n.get('seat'),a['action'],av(1),av(pp),av(ex),len(others)))
            q=dict(rg); q[me]=m
            walk('['+(p[1:-1]+', ' if len(p)>2 else '')+a['action']+']',q,pr*a['frequency'])
    walk('[]',{},1.); rows.sort(key=lambda x:-x[0]); u=r.get('unit',{}).get('symbol')
    print(f"\n{title}: {len(rows)} actions after somebody acted, unit {u}; worst by reach {rows[0][0]:.4f}, mean {np.mean([x[0] for x in rows]):.4f}; worst by product {max(abs(x[5]-x[6]) for x in rows):.4f}")
    for x in rows[:4]: print(f"  {x[1]:<34} {x[2]} {x[3]:<7} by reach {x[4]:8.4f}  product {x[5]:8.4f}  over the deals {x[6]:8.4f}  ({x[7]} acted)")
    sys.stdout.flush()
if __name__=='__main__':
    S=dict(big_blind=100,small_blind=50,ante=12,iterations=300)
    spot('A 3 players, 10 bb, jam or fold',{**S,'stacks':[1000]*3})
    spot('B 3 players, 20 bb, raise 2.5 bb or jam',{**S,'stacks':[2000]*3,'tree':{'type':'simple','preflop_sizes':['2.5bb, all-in','all-in'],'allowed_flats_per_raise':[0,0,1,1,1]}})
    spot('C 3 players, 10 bb, ICM 50/30/20',{**S,'stacks':[1000]*3,'equity':{'model':'icm','payouts':[50,30,20]}})
    spot('D 4 players, 10 bb, jam or fold',{**S,'stacks':[1000]*4})
    spot('E 6 players, 10 bb, jam or fold',{**S,'stacks':[1000]*6},.002)
