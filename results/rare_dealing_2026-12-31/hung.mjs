import {nash,hand,LINE,line,at} from './lib.mjs';
for(const b of process.argv.slice(2)){const {r,ms}=nash(b,hand(LINE.map(x=>x[1]),{solve_branch:{node:line(6),iterations:100000}}));
 if(r.error){console.log(b,ms|0,String(r.error).slice(0,200));continue}
 const n=at(r,line(6));const s=n.actions[1].strategy;console.log(b,(ms|0)+' ms','visits',n.visits,'in',n.actions[1].frequency,'at .5:',s.map((x,i)=>x===0.5?i:-1).filter(i=>i>=0),'range',n.actions[1].range?.slice(0,100), 'keys',Object.keys(n).join());}
