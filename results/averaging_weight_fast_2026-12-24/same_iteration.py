# t^2 against t^4 at the same iteration, from the traces of the late-jump study (branch theta-late-jumps):
#   python3 same_iteration.py ../late_jumps_2026-12-24/raw/turns1200.jsonl ../late_jumps_2026-12-24/raw/new.jsonl
import json,sys,statistics as st
d={}
for f in sys.argv[1:]:
    for l in open(f):
        r=json.loads(l)
        if r['mode'] in('avg','g4') and r['extra']=='none': d.setdefault((r['board'],r['behind']),{})[r['mode']]=dict(map(tuple,r['checks']))
d={k:v for k,v in d.items() if len(v)==2}; print('turns',len(d),'reach 1200:',{m:sum(max(v[m])>=1200 for v in d.values()) for m in('avg','g4')},'end earlier, g4 first/same/avg first:',sum(max(v['g4'])<max(v['avg']) for v in d.values()),sum(max(v['g4'])==max(v['avg']) for v in d.values()),sum(max(v['g4'])>max(v['avg']) for v in d.values()))
print('last value max',max(min(v[m].values()) for v in d.values() for m in v), 'ended before 1200 but above .02:',sum(max(v[m])<1200 and v[m][max(v[m])]>.02 for v in d.values() for m in v))
for n in(60,100,150,200,300,400,600,800,1000,1200):
    q=[(v['g4'][n],v['avg'][n]) for v in d.values() if n in v['g4'] and n in v['avg']]
    if not q: continue
    r=[a/b for a,b in q]
    print(n,'both run',len(q),'g4 lower',sum(a<b for a,b in q),'equal',sum(a==b for a,b in q),'median ratio %.2f'%st.median(r),'worst %.2f best %.2f'%(max(r),min(r)),'mean pct t2 %.4f t4 %.4f'%(st.mean(b for a,b in q),st.mean(a for a,b in q)),'max t2 %.3f t4 %.3f'%(max(b for a,b in q),max(a for a,b in q)),'| only one still running: g4',sum(n in v['g4'] and n not in v['avg'] for v in d.values()),'avg',sum(n in v['avg'] and n not in v['g4'] for v in d.values()))
N=w4=w2=0;s4=set();s2=set()
for k,v in d.items():
    for n in v['g4']:
        if n>=100 and n in v['avg']:
            a,b=v['g4'][n],v['avg'][n];N+=1
            if a>=1.25*b and a-b>=.02:w4+=1;s4.add(k)
            if b>=1.25*a and b-a>=.02:w2+=1;s2.add(k)
print('common stops',N,'g4 clearly worse',w4,'on',len(s4),'; t2 clearly worse',w2,'on',len(s2))
