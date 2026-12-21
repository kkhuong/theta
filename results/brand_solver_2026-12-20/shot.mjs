// node shot.mjs BASEURL OUTDIR PREFIX : top bar, About and Play at 390x844 and 1280x720 via Chrome DevTools Protocol.
import { spawn } from 'node:child_process';
import { writeFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
const [base, out, prefix] = process.argv.slice(2);
const port = 9333 + Math.floor(Math.random() * 500);
const prof = mkdtempSync(tmpdir() + '/cdp-');
const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', ['--headless=new', '--disable-gpu', `--remote-debugging-port=${port}`, `--user-data-dir=${prof}`, '--hide-scrollbars', 'about:blank'], { stdio: 'ignore' });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let targets;
for (let i = 0; i < 50; i++) { try { targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json(); break; } catch { await sleep(200); } }
const page = targets.find((t) => t.type === 'page');
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener('open', r));
let id = 0; const wait = new Map();
ws.addEventListener('message', (m) => { const d = JSON.parse(m.data); if (d.id && wait.has(d.id)) { wait.get(d.id)(d); wait.delete(d.id); } });
const send = (method, params = {}) => new Promise((r) => { const n = ++id; wait.set(n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const shot = async (name) => { const r = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(`${out}/${prefix}_${name}.png`, Buffer.from(r.result.data, 'base64')); };
for (const [w, hgt, mobile] of [[1280, 720, false], [390, 844, true]]) {
  await send('Emulation.setDeviceMetricsOverride', { width: w, height: hgt, deviceScaleFactor: 2, mobile });
  await send("Page.navigate", { url: "about:blank" }); await sleep(300);   await send('Page.navigate', { url: `${base}/app/#/` }); await sleep(2500);
  await shot(`home_${w}x${hgt}`);
  await send('Runtime.evaluate', { expression: `import('${base}/app/js/about.js').then((x) => x.openAbout())`, awaitPromise: false }); await sleep(1500);
  await shot(`about_${w}x${hgt}`);
  await send("Page.navigate", { url: "about:blank" }); await sleep(300);   await send('Page.navigate', { url: `${base}/app/#/play` }); await sleep(2500);
  await shot(`play_${w}x${hgt}`);
}
ws.close(); chrome.kill();
