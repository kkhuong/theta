import {readFileSync} from 'fs';
const r=process.argv.slice(2).flatMap(f=>[...readFileSync(f,'utf8').matchAll(/LN (.*)/g)].map(m=>JSON.parse(m[1])));
const C=['rare before, usual bet faced','rare before, rare bet faced','usual before, rare bet faced'],R=['the solve\'s EVs','only the bet faced','the whole line'];
for(const c of [0,1,2])for(const k of [0,1,2]){const x=r.filter(y=>y.class===c&&y.rule===k);if(!x.length)continue;const m=f=>Math.max(...x.map(f)).toFixed(1);console.log(C[c],'|',R[k],'|',x.length,'| wrong',x.filter(y=>y.cost>1).length,m(y=>y.cost),'| apart',x.filter(y=>y.apart>1).length,m(y=>y.apart),'| moved',x.filter(y=>y.moved>1).length,m(y=>y.moved))}
