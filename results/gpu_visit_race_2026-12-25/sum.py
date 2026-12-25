# sum.py DIR: per kernel, what check.sh left: launches, share of the code and barriers reached, findings
import sys,os,re,collections
d=sys.argv[1]; K={}
for f in sorted(os.listdir(d)):
    if not f.endswith('.out') or f[4]!='.': continue
    k=f[5:-4]; t=open(d+'/'+f).read()
    m=re.search(r'(\d+) of (\d+) written words differ from the device\'s \(relative ([\d.e+-]+)',t)
    if not m: continue
    e=K.setdefault(k,dict(n=0,c=set(),tot=0,b=set(),ins=0,rel=0,dis=0,found=collections.Counter()))
    e['n']+=1; e['ins']+=int(re.search(r'(\d+) instructions',t)[1]); e['rel']=max(e['rel'],float(m[3])); e['dis']+='DISAGREE' in t
    e['c']|=set(re.search(r'COVER (.*)',t)[1].split(',')); x=re.search(r'TOTAL (\d+) ?(.*)',t); e['tot']=int(x[1]); e['b']=set(x[2].split(','))-{''}
    for l in t.split('\n'):
        if 'FOUND' in l: e['found'][re.sub(r'FOUND \d+x','',l).strip()[:230]]+=1
sh={}
for k in K:
    w=open(f'{d}/{k}.ll').read(); sh[k]=''
for k,e in K.items(): print(f"{k}: {e['n']} launches, {e['ins']/1e6:.0f}M instructions, {100*len(e['c'])/e['tot']:.0f}% of the code, barriers {len(e['b']&e['c'])}/{len(e['b'])}, device gap {e['rel']:.0e}{', ORDERS DISAGREE x'+str(e['dis']) if e['dis'] else ''}{', FOUND '+str(len(e['found'])) if e['found'] else ''}"); [print('    ',c,x) for x,c in e['found'].most_common(6)]
if os.path.exists(d+'/failed'): print('FAILED', open(d+'/failed').read()[:1500])
