# SPIR-V (device gpu_only) against the CPU: same iterations, through postflop_solve.
import json,subprocess,os,itertools,sys
B=os.environ.get('THETA','target/fast-test/theta')
env=dict(os.environ,THETA_CACHE='off',THETA_TUNE='off',THETA_TUNING_FILE='none.json')
O="22+,A2s+,K7s+,Q9s+,JTs,T9s,98s,ATo+,KJo+"; I="66-22,TT+,A5s+,KTs+,QJs,J9s+,87s,AJo+,KQo"
tex={'rainbow':'Kh7d2c5s9h','two-tone':'Qs8s4d2h7c','monotone':'9h6h3hKd2s','paired':'8d8c3sJhAd'}
tex2={'rainbow':'Ah9d5c2s','two-tone':'Tc7c2dKs','monotone':'Js7s4sQd','paired':'5h5dKcTs'}
BB=100
cases=[]
def base(b,st,pot=550):
    s={'river':{'bet':'50,a','raise':'a'}}
    if len(b)==8: s['turn']={'bet':'66','raise':'a'}
    return dict(board=b,pot=pot,stack=st*BB,oop_range=O,ip_range=I,bets=s,cap=2,accuracy=0,max_iterations=100,check_every=100,cache=False,threads=2,storage='f32')
for t,b in tex.items():
    for st in (10,25,50,100): cases.append((f'river {t} {st}bb chipEV',base(b,st)))
for (t,b),st in zip(tex2.items(),(100,12,40,20)): cases.append((f'turn {t} {st}bb chipEV',base(b,st)))
icm=[('river rainbow','Kh7d2c5s9h',[(12,40),30,8]),('river monotone','9h6h3hKd2s',[(60,25),15]),('river paired','8d8c3sJhAd',[(35,100),50,20]),('turn two-tone','Tc7c2dKs',[(18,45),30])]
for n,b,s in icm:
    (o,i),*r=s
    a=base(b,min(o,i)); a['equity']={'model':'icm','payouts':[50,30,20]}
    st=[int(x*BB+275) for x in(o,i)]+[x*BB for x in r]
    a['table']={'stacks':[x*BB for x in(o,i)],'other_stacks':[x*BB for x in r]}
    cases.append((f'{n} ICM {o}/{i}bb behind, others {r}',a))
fold=[{'seat':'U7','range':'22-55,A2o-A8o,K2o-KTo,Q2o-QTo,72o,83o,94o'},{'seat':'LJ','range':'22-44,A2o-A7o,K2o-K9o,J2o-J9o'}]
for t in ('rainbow','two-tone','monotone','paired'):
    a=base(tex[t],25); a['bunching']={'folded':fold,'method':'exact'}; cases.append((f'river {t} 25bb exact bunching',a))
a=base(tex2['paired'],20); a['bunching']={'folded':fold,'method':'exact'}; cases.append(('turn paired 20bb exact bunching',a))
a=base(tex2['monotone'],20); a['low_memory']=True; cases.append(('turn monotone 20bb low_memory',a))
a=base(tex2['two-tone'],30); a['storage']='16bit'; cases.append(('turn two-tone 30bb 16bit',a))
a=base(tex2['rainbow'],30); a['storage']='compact'; cases.append(('turn rainbow 30bb compact',a))
a=base(tex2['monotone'],50); a['isomorphic']=False; cases.append(('turn monotone 50bb full tree',a))
if len(sys.argv)>1 and sys.argv[1]=='2':
    keep=[]
    for n,a in cases:
        if 'ICM' in n or n in('river rainbow 100bb chipEV','river two-tone 100bb chipEV','river paired 100bb chipEV','river two-tone 50bb chipEV'):
            if 'ICM' not in n: a['max_iterations']=a['check_every']=1500; n+=' 1500 it'
            keep.append((n,a))
    cases=keep
if __name__=='__main__':
    for n,a in cases:
        r={}
        for d in('cpu','gpu_only'):
            p=subprocess.run([B,'--json','call','postflop_solve',json.dumps(dict(a,device=d))],capture_output=True,text=True,env=env,timeout=300)
            try: r[d]=json.loads(p.stdout)
            except Exception: r[d]={'error':(p.stdout+p.stderr)[-200:]}
        c,g=r['cpu'],r['gpu_only']
        if 'error' in c or 'error' in g: print('ERR',n,c.get('error','')[:300],g.get('error','')[:300],flush=True); continue
        P=a['pot'] if 'equity' not in a else 1
        dv=[abs(c['game_value'][p]-g['game_value'][p]) for p in('oop','ip')]
        print(f"{n:48} expl% {c['exploitability_pct']:.5f} {g['exploitability_pct']:.5f}  EV gap {max(dv)/P*(100 if P!=1 else 1):.2e}{'% pot' if P!=1 else ' $'} (OOP {c['game_value']['oop']:.5f})  {g['run'].get('device')}/{g['run'].get('gpu_kernel')} {g['run'].get('storage') or ''}",flush=True)
