// Two builds of theta in turn: rounds and seconds until nobody can gain 0.3 % and 0.1 % of the pot, with a check every 10 rounds.
//   BASE=old/theta NEW=new/theta node until.mjs "SPOT SPOT" [most rounds] [runs] [targets] [threads]
import {readFileSync as R} from 'node:fs'; import {execFileSync as X} from 'node:child_process';
const [,,names,cap='400',runs='1',targets='0.3,0.1',threads='4']=process.argv;
for(const s of names.split(' ')) for(const t of targets.split(',')){ const row=[]; for(let k=0;k<+runs;k++) for(const b of ['base','new']){ const a={...JSON.parse(R(new URL(`./spots/${s}.json`,import.meta.url),'utf8')),threads:+threads,iterations:+cap,check_every:10,target_exploitability:+t,device:'cpu',bunching:'none',cache:false};
 const x=JSON.parse(X(process.env[b.toUpperCase()],['--json','call','postflop_solve_multiway',JSON.stringify(a)],{encoding:'utf8',maxBuffer:1<<30,stdio:['ignore','pipe','ignore'],env:{...process.env,THETA_CACHE:'off'}})); row.push(`${b} ${x.iterations} r ${(+x.seconds).toFixed(2)} s worst ${Math.max(...x.players.map(p=>p.best_response_gain_pct_pot??NaN)).toFixed(3)}% mem ${x.memory_mb.toFixed(1)}`);} console.log(s,t+'%',row.join(' | ')); }
