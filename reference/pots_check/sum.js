// Largest differences per kind of spot in a log of run.sh: node sum.js out/log.txt
const m={};for(const l of require("fs").readFileSync(process.argv[2],"utf8").split("\n")){const w=l.split(" ");if(!/^(river|turn|side|pre)$/.test(w[0]))continue;
const k=w[0]+" "+(w[3]||"").split("+")[w[0]=="pre"?1:0]+(w[0]=="pre"?" "+w[3].split("+")[0]:"");const n=x=>{const a=l.match(new RegExp(" "+x+"=(?:[-0-9.]+\\.\\.)?([-0-9.]+)"));return a?+a[1]:NaN};
const sc=n("scale")||1;for(const key of [k,w[0]+" TOTAL"]){const o=m[key]??={spots:0,bad:0,p3:0,p4:0,dEV:0,dEVpct:0,dGain:0,dGainPct:0,gain:0};
o.spots++;if(w[2]!="ok")o.bad++;if(/players=3/.test(l))o.p3++;if(/players=4/.test(l))o.p4++;const u=(f,v)=>{if(v>o[f])o[f]=v};
u("dEV",n("dEV"));u("dEVpct",100*n("dEV")/sc);u("dGain",n("dGain"));u("dGainPct",100*n("dGain")/sc);u("gain",n("gain"))}}
console.table(m);
