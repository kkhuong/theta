// ordinary.mjs: medians of alternating runs on spots that fit often, and the answers bit for bit; whole hand too.
import fs from 'node:fs'; import {nash,hand,S} from './lib.mjs';
const med=x=>x.sort((a,b)=>a-b)[x.length>>1]; const strip=r=>JSON.stringify(r.nodes??r.results??r);
const pf={type:'push_fold'},one=(stacks,tree,equity)=>({stacks,small_blind:50,big_blind:100,ante:12.5,ante_type:'regular',equity,tree,engine:'monte_carlo',seed:1,threads:1,cache:false,device:'cpu',full:true});
const three=one([1000,1200,900],pf,{model:'chip_ev'}), six=one(Array(6).fill(2000),{type:'simple',preflop_sizes:['2.5bb','7bb']},{model:'icm',payouts:[50,30,20]});
const cases={'whole hand, 3 players':[{...three,iterations:1000000}],'whole hand, 6 players with raises':[{...six,iterations:300000}],
 'below a decision, 3 players':[{...three,iterations:20000,solve_branch:{node:'R987.5',iterations:1000000}}],
 'below a decision, 3 players, 4 threads':[{...three,threads:4,iterations:20000,solve_branch:{node:'R987.5',iterations:3000000}}],
 'below a decision, 6 players with raises':[{...six,iterations:20000,solve_branch:{node:'F, F, F, R250',iterations:300000}}]};
for(const [n,[a]] of Object.entries(cases)){const t={before:[],after:[]},r={};let err;for(let k=0;k<7;k++)for(const b of k%2?['after','before']:['before','after']){const q=nash(b,a);if(q.r.error){err=q.r.error;break}t[b].push(q.ms);r[b]=strip(q.r)}
 console.log(n,err??`${med(t.before)|0} -> ${med(t.after)|0} ms`,a.threads===1?`the same to the last bit: ${r.before===r.after}`:'');}
