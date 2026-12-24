import csv,sys,collections as C
def cases(f):
    d=C.OrderedDict()
    for r in csv.reader(open(f),delimiter='\t'):
        if r[0]=='case' : continue
        d.setdefault(r[0],{}).setdefault(r[2],{})[r[1]]=r[3:]
    return d
if sys.argv[1]=='cases':
  for f in sys.argv[2:]:
    for c,t in cases(f).items():
        print(c)
        for tg,v in t.items():
            if len(v)<3: continue
            print('  %5s it %s | expl %s | value %s | handEV %s | strat %s'%(tg,' '.join(v[k][0] for k in v),' '.join('%.4f'%float(v[k][1]) if len(v[k])>1 else '-' for k in v),
              *[' '.join('%.3g/%.3g'%(float(v[k][i]),float(v[k][i+1])) if len(v[k])>1 else '-' for k in v) for i in (2,4,6)]))
else:
  T=['1','.5','.3','.1','.05','.02','.01']
  rows=C.OrderedDict()
  for f in sys.argv[2:]:
    for r in csv.reader(open(f),delimiter='\t'):
        if r[0]!='spot' and len(r)==9: rows.setdefault(r[0],{})[r[1]]=[int(x) for x in r[2:]]
  rows={k:v for k,v in rows.items() if len(v)==3}
  import statistics as S
  for name,sel in (('river',lambda k:len(k.split(':')[1].split()[0])==10),('turn',lambda k:len(k.split(':')[1].split()[0])==8)):
    rs=[(k,v) for k,v in rows.items() if sel(k)]
    print(name,len(rs))
    for g in ('dcfr-g3','dcfr-g4'):
      for i,t in enumerate(T):
        x=[(k,v['dcfr'][i],v[g][i]) for k,v in rs if v['dcfr'][i] and v[g][i]]
        miss=[(k,v['dcfr'][i],v[g][i]) for k,v in rs if (v['dcfr'][i]==0)!=(v[g][i]==0)]
        if not x: continue
        w=[(100*(1-b/a),k,a,b) for k,a,b in x]; worse=[z for z in w if z[0]<0]
        print(f'  {g} {t:>4}: n {len(x)} median saving {S.median(z[0] for z in w):.1f} %, total its {sum(a for _,a,b in x)}->{sum(b for _,a,b in x)}, worse {len(worse)}',' ; '.join(f'{k.split(" ")[0]} {a}->{b}' for _,k,a,b in sorted(worse)[:4]), 'one-sided' if miss else '', [(k.split(' ')[0],a,b) for k,a,b in miss][:4] or '')
