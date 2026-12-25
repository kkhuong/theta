import fs from 'node:fs';
const out = process.argv[3]; const side = process.argv[2]; process.argv[3] = '';
const { flows } = await import('./flows.mjs');
fs.mkdirSync(out, { recursive: true });
const L = {}; const D = { dark: true }; const M = { width: 390, height: 844, scale: 2 };
const list = [['nodeal', L, 'light'], ['nodeal', D, 'dark'], ['nodeal', M, 'phone'], ['memory', L, 'light'], ['size', L, 'light'], ['lock16', L, 'light'], ['openNewer', L, 'light'], ['openNewer', M, 'phone'], ['preZeroPay', L, 'light'], ['icm', M, 'phone'], ['stop', L, 'light'], ['crash', L, 'light'], ['range', L, 'light'], ['openBroken', L, 'light'], ['report', M, 'phone']];
let i = 0;
await Promise.all([0, 1, 2].map(async () => { while (i < list.length) { const [k, o, n] = list[i++]; let x; try { x = await flows[k]({ scale: 2, ...o }); await x.page.screenshot({ path: `${out}/${k}_${n}_${side}.png` }); } catch (e) { console.log(k, n, String(e).slice(0, 150)); } finally { await x?.b.close(); } } }));
