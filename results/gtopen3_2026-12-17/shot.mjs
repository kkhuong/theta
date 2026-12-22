// Screenshot of theta's My Hands with an opened hand (headless Chrome over CDP, Node's own WebSocket).
// node shot.mjs URL OUT.png HANDS.txt [STEPS]   (URL of a running theta-website, e.g. http://127.0.0.1:8823/)
// myhands_replay.png: node shot.mjs http://127.0.0.1:8823/ myhands_replay.png shot_hand.txt 99
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const [url, out, hhPath] = process.argv.slice(2);
const hh = fs.readFileSync(hhPath, 'utf8');
const port = 9333;
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'theta-shot-'));
const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, '--window-size=1500,1000', '--hide-scrollbars', 'about:blank'], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ws;
for (let i = 0; i < 50; i++) {
  try {
    const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    const page = list.find((t) => t.type === 'page');
    if (page) { ws = new WebSocket(page.webSocketDebuggerUrl); break; }
  } catch { /* not up yet */ }
  await sleep(200);
}
await new Promise((r) => ws.addEventListener('open', r));
let id = 0;
const waiting = new Map();
ws.addEventListener('message', (m) => { const d = JSON.parse(m.data); if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); } });
const send = (method, params = {}) => new Promise((r) => { const n = ++id; waiting.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const js = async (expr) => (await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result?.result?.value;
await send('Emulation.setDeviceMetricsOverride', { width: 1500, height: 1000, deviceScaleFactor: 1, mobile: false });
await send('Page.navigate', { url: `${url}app/` });
await sleep(1500);
await js(`localStorage.setItem('theta.myhands.settings', JSON.stringify({ payouts: '', maxPush: 15, postflop: true, maxPost: 2 })); true`);
await send('Page.navigate', { url: `${url}app/#/hands` });
await sleep(2000);
await js(`(() => { const t = document.querySelector('.pane-l textarea'); t.value = ${JSON.stringify(hh)}; t.dispatchEvent(new Event('input')); [...document.querySelectorAll('button')].find(b => b.textContent.trim() === 'Review').click(); return true; })()`);
for (let i = 0; i < 300; i++) {
  if (await js(`document.querySelectorAll('.center .tbl tbody tr').length`)) break;
  await sleep(1000);
}
await js(`(() => { const rows = [...document.querySelectorAll('.center .tbl tbody tr')]; const r = rows.find(x => /flop|turn|river/.test(x.children[1]?.textContent || '')) || rows[0]; r.click(); return true; })()`);
await sleep(300);
const steps = Number(process.argv[5] || 99);
for (let i = 0; i < steps; i++) await js(`[...document.querySelectorAll('.pane-r button')].find(b => b.textContent.trim() === '→').click()`);
await sleep(300);
const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
fs.writeFileSync(out, Buffer.from(shot.result.data, 'base64'));
console.log('wrote', out, await js(`document.querySelector('.pane-r')?.innerText.slice(0, 600)`));
chrome.kill();
process.exit(0);
