// fair.mjs OLD NEW [filter]: the same solved hand, solve_branch and line_stats by both programs, 6 seeds each.
import fs from 'node:fs'; import {nash,hand,line,at,S} from './lib.mjs';
const [A,B,only]=process.argv.slice(2), SEEDS=+(process.env.SEEDS??6), FROM=+(process.env.FROM??0);
const eq=(stacks,equity,tree,more={})=>({stacks,small_blind:50,big_blind:100,ante:12.5,ante_type:'regular',equity,tree,engine:'monte_carlo',iterations:200000,seed:1,threads:4,cache:false,device:'cpu',...more});
const chips={model:'chip_ev'},icm={model:'icm',payouts:[50,30,20]},pf={type:'push_fold'},sat=[4550,1000,1250,367,927,163,1255,740];
const base=hand([]); 
const spots={
 'heads-up, chips, BB against a jam':[eq([1000,1000],chips,pf),['R']],
 '3 players, chips, BB behind a jam and a call':[eq([1000,1200,900],chips,pf),['R','C']],
 '3 players, ICM, BB behind a jam and a call':[eq([1000,1200,900],{model:'icm',payouts:[60,40]},pf),['R','C']],
 '4 players, ICM, BB behind three all-in':[eq([1200,1000,900,800],icm,pf),['R','C','C']],
 '8 players, satellite, HJ behind U8 and LJ':[{...base,iterations:2000000},['R','C','F']],
 '6 players, chips, raises, BTN against an open':[eq([2000,2000,2000,2000,2000,2000],chips,{type:'simple',preflop_sizes:['2.5bb','7bb']},{iterations:500000}),['F','F','R']],
 'rare, ICM, five all-in':[hand(['AA, KK','AA, KK','AA, KK','AA, KK','KK, QQ:0.3']),['R','C','C','C','C']],
 'rare, chips, five all-in':[{...hand(['AA, KK','AA, KK','AA, KK','AA, KK','KK, QQ:0.3']),equity:chips},['R','C','C','C','C']],
 'rare, ICM, three all-in on AA with traces':[hand(['AA, KK:0.003, 76s:0.002','AA, KK:0.002, AKs:0.001','AA, QQ:0.002, T9s:0.001']),['R','C','C']],
 'rare, chips, three all-in on AA with traces':[{...hand(['AA, KK:0.003, 76s:0.002','AA, KK:0.002, AKs:0.001','AA, QQ:0.002, T9s:0.001']),equity:chips},['R','C','C']],
};
const find=(nodes,kinds)=>{let p=[];for(const k of kinds){const n=nodes.find(n=>n.type==='decision'&&String(n.path).replace(/[\[\] ]/g,'')===p.join(','));const a=n.actions.find(a=>a.action[0]===k);if(!a)throw `no ${k} in ${n.actions.map(a=>a.action)}`;p.push(a.action.replace(/[\[\] ]/g,''));}return p.join(', ');};
const mean=x=>x.reduce((a,b)=>a+b,0)/x.length, vr=x=>{const m=mean(x);return x.reduce((a,b)=>a+(b-m)**2,0)/(x.length-1)};
for(const [name,[args,kinds]] of Object.entries(spots)){ if(only&&!name.includes(only))continue;
 const file=`${S}/fair_${process.pid}.theta`; const s=nash('before',{...args,full:true,save:file}); if(s.r.error){console.log(name,'ERR',s.r.error);continue}
 const node=find(s.r.nodes,kinds), run=b=>{const out=[];let ms=0;for(let k=0;k<SEEDS;k++){const q=nash(b,{path:file,iterations:0,seed:100+FROM+k,threads:4,full:true,solve_branch:{node,iterations:200000}},'load');if(q.r.error)throw q.r.error;ms+=q.ms;const n=at(q.r,node);out.push(n.actions.map(a=>a.strategy))}return{out,ms:ms/SEEDS}};
 const a=run(A),b=run(B); let z2=0,n=0,big=0,gap=0,noise=0;
 for(let act=1;act<a.out[0].length;act++)for(let h=0;h<169;h++){const x=a.out.map(o=>o[act][h]),y=b.out.map(o=>o[act][h]);const se=Math.sqrt((vr(x)+vr(y))/SEEDS);gap+=Math.abs(mean(x)-mean(y));noise+=Math.abs(mean(x.slice(0,3))-mean(x.slice(3)))/Math.SQRT2;n++;if(se>1e-6){const z=(mean(x)-mean(y))/se;z2+=z*z;if(Math.abs(z)>4)big++;}}
 const ev=b=>{const L=[];let ms=0;for(let k=0;k<SEEDS;k++){const q=nash(b,{path:file,node,hands:200000,threads:4,seed:2000+FROM+k},'line_stats');if(q.r.error)throw q.r.error;ms+=q.ms;L.push(q.r)}return{L,ms:ms/SEEDS}};
 const ea=ev(A),eb=ev(B); if(process.env.SHOW)console.log(JSON.stringify(ea.L[0]).slice(0,1500));
 const evs=r=>r.results.map(p=>p.avg); const N=evs(ea.L[0]).length; const zs=[...Array(N).keys()].map(p=>{const x=ea.L.map(r=>evs(r)[p]),y=eb.L.map(r=>evs(r)[p]);return (mean(x)-mean(y))/Math.sqrt((vr(x)+vr(y))/SEEDS)});
 const same=JSON.stringify(a.out)===JSON.stringify(b.out)&&JSON.stringify(ea.L.map(evs))===JSON.stringify(eb.L.map(evs));
 console.log(`${name} | ${node} | strategy gap ${(100*gap/n).toFixed(3)} pts, by seeds alone ${(100*noise/n).toFixed(3)} | mean z² ${(z2/n).toFixed(2)}, |z|>4: ${big}/${n} | EV z ${zs.map(z=>z.toFixed(1)).join(' ')} | solve ${a.ms|0} -> ${b.ms|0} ms, stats ${ea.ms|0} -> ${eb.ms|0} ms${same?' | the same to the last bit':''}`);
 fs.unlinkSync(file);}
