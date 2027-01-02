import {readFileSync} from 'fs';
const r=process.argv.slice(2).flatMap(f=>[...readFileSync(f,'utf8').matchAll(/LC (.*)/g)].map(m=>JSON.parse(m[1]))).filter(x=>x.fit);
const g={'folds usual':['folds more','folds less'],'folds rare':['folds 45 to a rare bet','folds 75 to a rare bet'],'calls rare':['calls 55 of a rare bet'],'calls usual':['calls the usual bet more'],'raise':['raise to 30','rare raise to 30'],'bet':['bet to 50'],'rare bet':['rare bet to 50']};
for(const [n,w] of Object.entries(g))for(const fit of ['ev','rule']){const x=r.filter(y=>w.includes(y.what)&&y.fit===fit);if(!x.length)continue;const c=y=>y.what.startsWith('folds')?Math.min(y.cost,y.cost_call):y.cost;
console.log(n,fit,x.length,'| wrong',x.filter(y=>c(y)>1).length,Math.max(...x.map(c)).toFixed(1),'| by call',x.filter(y=>y.cost_call>1).length,Math.max(...x.map(y=>y.cost_call)).toFixed(1),'| apart',x.filter(y=>y.apart>1).length,Math.max(...x.map(y=>y.apart)).toFixed(1))}
