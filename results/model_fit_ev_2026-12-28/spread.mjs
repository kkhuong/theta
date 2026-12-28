import fs from 'fs';
// node nt.mjs EV.txt TSV...   who is warned at each rule, and the EV that hangs on rare sizes (as built less all on one size, the larger of two solves)
const [evf,...tsv]=process.argv.slice(2);
const med=v=>{v=v.slice().sort((a,b)=>a-b);const n=v.length;return n?(n%2?v[(n-1)/2]:(v[n/2-1]+v[n/2])/2):NaN};
const ev=Object.fromEntries(fs.readFileSync(evf,'utf8').trim().split('\n').map(l=>{const p=l.split('\t');return [p[0],p.slice(1).map(x=>parseFloat(x))]}));
const rows=tsv.flatMap(f=>fs.readFileSync(f,'utf8').trim().split('\n').filter(Boolean).map(l=>{const [i,path,c,r,pct,a,b,fa,fb]=l.split('\t');return {i,path,c:+c,r:+r,pct:+pct,a:+a,b:+b,fa:+fa,fb:+fb}}));
const TOLD=.6;
const hang=i=>Math.max(Math.abs(ev[i][0]-ev[i][1]),Math.abs(ev[i][3]-ev[i][4]));
// chips put in with sizes under th at the flop decision, % of the pot (as from_noise: reach x fitted share x size, sizes scaled up)
const chips=(i,th)=>{let m=0;const by={};for(const r of rows)if(r.i===i&&r.c===3&&r.a<th&&r.fa*TOLD>r.a)by[r.path]=(by[r.path]||0)+r.r*r.fa*TOLD*r.pct;for(const k in by)m=Math.max(m,by[k]);return m};
const ids=Object.keys(ev);const f=v=>v.length?`${med(v).toFixed(2)}, ${Math.max(...v).toFixed(2)}`:'-';
console.log(ids.length,'spots; two solves apart as built: median, worst',f(ids.map(i=>Math.abs(ev[i][0]-ev[i][3]))),'over 1%:',ids.filter(i=>Math.abs(ev[i][0]-ev[i][3])>1).length,'| hangs on sizes: all',f(ids.map(hang)));
for(const [th,c] of [[.01,5],[.03,5],[.03,10],[.05,5],[.1,5]]){const w=ids.filter(i=>chips(i,th)>=c),o=ids.filter(i=>chips(i,th)<c);console.log(`under ${th*100}% , ${c}% of the pot: warned ${w.length}: ${f(w.map(hang))} | not: ${f(o.map(hang))} | missed over 2.4: ${o.filter(i=>hang(i)>2.4).join(' ')}`)}
if(rows.some(r=>r.c>3)){const q=(v,p)=>{v=v.slice().sort((a,b)=>a-b);return v[Math.min(v.length-1,Math.floor(p*v.length))]};const B=[0,1e-4,1e-3,.0025,.005,.01,.02,.03,.05,.075,.1,1];
 for(let k=0;k+1<B.length;k++){const v=rows.filter(r=>r.c===4&&r.a>=B[k]&&r.a<B[k+1]&&r.r>.05&&Math.max(r.fa,r.fb)*r.pct>=5).map(r=>Math.max(r.fa,r.fb)/Math.max(Math.min(r.fa,r.fb),1e-3));if(v.length>2)console.log(`turn ${B[k]*100}-${B[k+1]*100}%: ${v.length} sizes, median ${q(v,.5).toFixed(1)}, 75% ${q(v,.75).toFixed(1)}, over 2x ${(v.filter(x=>x>2).length/v.length*100).toFixed(0)}%`)}}
console.log('most hanging:',ids.sort((a,b)=>hang(b)-hang(a)).slice(0,9).map(i=>`${i} ${hang(i).toFixed(2)} (${chips(i,.03).toFixed(1)}%)`).join('; '));
