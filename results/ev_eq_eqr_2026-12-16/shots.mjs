// Screenshots of the EV / EQ / EQR views: headless Chrome over the DevTools protocol (Node's own
// WebSocket), against a running theta-website.
//   node shots.mjs http://127.0.0.1:8812 OUT_DIR
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const server = (process.argv[2] || 'http://127.0.0.1:8812').replace(/\/$/, '');
const out = process.argv[3] || 'shots';
fs.mkdirSync(out, { recursive: true });
const port = 9333;
const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [
  '--headless=new', `--remote-debugging-port=${port}`, '--window-size=1440,1000', '--hide-scrollbars',
  `--user-data-dir=${path.resolve(out, '.profile')}`, 'about:blank',
], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ws;
for (let i = 0; i < 50; i++) {
  try {
    const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    const page = list.find((x) => x.type === 'page');
    if (page) { ws = new WebSocket(page.webSocketDebuggerUrl); break; }
  } catch { /* not up yet */ }
  await sleep(200);
}
await new Promise((r) => ws.addEventListener('open', r));
let id = 0;
const pending = new Map();
ws.addEventListener('message', (e) => { const m = JSON.parse(e.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const js = async (expr) => { const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true }); return r.result?.result?.value; };
const until = async (expr, ms = 120000) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { if (await js(expr)) return true; await sleep(300); } return false; };
const shot = async (name, clip) => {
  const r = await send('Page.captureScreenshot', { format: 'png', ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
  fs.writeFileSync(path.join(out, `${name}.png`), Buffer.from(r.result.data, 'base64'));
  console.log('wrote', name);
};
await send('Page.enable');
await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
await send('Page.navigate', { url: `${server}/app/` });
await sleep(1500);
const form = (o) => `localStorage.setItem('theta.postflop.form', ${JSON.stringify(JSON.stringify(o))}); localStorage.setItem('theta.postflop.handle', 'null'); true`;
const base = { board: 'Ks9d5c2h2d', pot: 20, stack: 40, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50,100', '100'] }, cap: 2, oop: 'AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s', ip: 'AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s', maxIterations: 300, threads: 4, accuracy: 0.3 };
const clickText = (re) => `(() => { const b = [...document.querySelectorAll('button')].find((x) => ${re}.test(x.textContent.trim())); b?.click(); return !!b; })()`;
async function solve(o) {
  await js(form(o));
  await js(`location.hash = '#/'; true`);
  await sleep(400);
  await js(`location.hash = '#/postflop'; true`);
  await sleep(1500);
  await js(clickText('/^Solve/'));
  await until(`document.querySelectorAll('.act-btn').length > 0`);
  await sleep(800);
}
// 1. River, chip EV: OOP checks; IP to act. Hand panel on 99 (pinned), grid in EQR display.
await solve(base);
await js(clickText('/^Check/'));
await until(`/IP/.test(document.querySelector('.line .current')?.textContent || '')`, 20000);
await sleep(800);
await js(`(() => { const c = document.querySelector('.center .rv-canvas'); c.focus(); for (const k of ['ArrowUp','ArrowUp','ArrowUp','ArrowUp','ArrowUp','ArrowUp','ArrowUp']) c.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); c.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); return true; })()`);
await sleep(500);
await shot('postflop_river_strategy_panel');
await js(`(() => { const s = document.querySelector('.center .rv-display'); s.value = 'eqr'; s.dispatchEvent(new Event('change')); return true; })()`);
await sleep(500);
await shot('postflop_river_eqr_display');
await js(`(() => { const s = document.querySelector('.center .rv-display'); s.value = 'strategy'; s.dispatchEvent(new Event('change')); const t = [...document.querySelectorAll('.center .tbl')].pop(); t.scrollIntoView(); return true; })()`);
await sleep(500);
await shot('postflop_river_combo_table');
// 2. The same spot under ICM: EV in $, EQR from chip EV.
await solve({ ...base, model: 'icm', payouts: '50,30,20', others: '30' });
await sleep(500);
await js(`(() => { const c = document.querySelector('.center .rv-canvas'); c.focus(); c.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); return true; })()`);
await sleep(500);
await shot('postflop_river_icm');
// 3. Preflop: heads-up 10bb push/fold chip EV (EQ / EQR in the node header and the hand panel).
await js(`localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament')); localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 2, stacks: [10, 10], sb: 0.5, ante: 0, anteMode: 'none', model: 'chip', engine: 'pushfold', preset: null, name: 'HU 10bb' })); localStorage.setItem('theta.preflop.tab', JSON.stringify('grid')); true`);
await js(`location.hash = '#/preflop'; true`);
await sleep(1500);
await js(clickText('/^Solve/'));
await until(`document.querySelectorAll('.act-btn').length > 0`, 60000);
await sleep(1000);
await js(`(() => { const c = document.querySelector('.center .rv-canvas'); c.focus(); for (const k of ['ArrowUp','ArrowUp','ArrowUp','ArrowUp','ArrowUp','ArrowUp']) c.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); c.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); return true; })()`);
await sleep(500);
await shot('preflop_hu_pushfold');
console.log(await js(`document.querySelector('.node-info')?.textContent`));
ws.close();
chrome.kill();
