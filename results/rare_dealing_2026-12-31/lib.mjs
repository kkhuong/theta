// Shared: nash(NAME, ARGS) runs the program theta-NAME in $WORK; hand() is the satellite with its line locked.
import {spawnSync} from 'node:child_process'; import fs from 'node:fs';
import os from 'node:os';
// The programs compared, named theta-NAME, and the scratch files.
export const S=process.env.WORK??os.tmpdir();
let id=0;
export function nash(bin,args,op='nash'){const f=`${S}/call_${process.pid}_${id++}.json`;fs.writeFileSync(f,JSON.stringify(args));const t=performance.now();
 const q=spawnSync(`${S}/theta-${bin}`,['--no-tune','--json','call',op,`@${f}`],{encoding:'utf8',maxBuffer:1<<30,timeout:args.__t??60000});const ms=performance.now()-t;fs.unlinkSync(f);
 if(q.error)return{ms,r:{error:String(q.error.code)}};let r;try{r=JSON.parse(q.stdout)}catch{r={error:(q.stdout+q.stderr).slice(-300)}}return{r,ms};}
export const LINE=[["R1242.5","22+, A2s+, K9s+, A7o+, KTo+"],["C987.5","QQ+"],["C1237.5","AA, AKs:0.00001"],["C354.5","AA, 65s:0.00001"],["C914.5","AA, ATs:0.5, A8o:0.1"],["C150.5","AA, 94s:0.00001"]];
export const hand=(ranges,more={})=>({stacks:[4550,1000,1250,367,927,163,1255,740],small_blind:50,big_blind:100,ante:12.5,ante_type:'regular',equity:{model:'icm',payouts:[250,250,250,250]},tree:{type:'push_fold'},engine:'monte_carlo',iterations:1000,seed:1,threads:4,cache:false,device:'cpu',full:true,
 locks:ranges.map((range,i)=>({node:i?LINE.slice(0,i).map(x=>x[0]).join(', '):0,action:1,range})),...more});
export const line=n=>LINE.slice(0,n).map(x=>x[0]).join(', ');
export const at=(r,p)=>r.nodes.find(n=>n.type==='decision'&&String(n.path).replace(/[\[\] ]/g,'')===p.replace(/ /g,''));
