import { gtopen } from './both.mjs'; import { run } from './river.mjs'; import { readFileSync } from 'node:fs';
const src = readFileSync('rivers.mjs', 'utf8').split('\n'); const body = src.slice(1, src.findIndex(l => l.startsWith('for (const [n'))).join('\n'); const spots = new Function(body + '; return spots;')();
for (const [n, g] of Object.entries(spots)) { if (process.argv[2] && !n.startsWith(process.argv[2] + ' ')) continue; try { const given = await gtopen(g); run(n + ' [GTOpen]', g, { given }); } catch (e) { console.log(n + ' [GTOpen] ' + e.message.slice(0, 260)); } }
