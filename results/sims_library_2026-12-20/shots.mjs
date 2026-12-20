// Screenshots and the device audit of the real app's Sims Library (layout A) at 1440x900, 1280x720 and 390x844, on
// a theta folder made here: theta's library folder (the starter set of ./library, Theta's own solves) and a
// reference folder of SYNTHETIC packs in the Range Library and kk/1 formats (made-up numbers from a hand-strength
// formula: no GTO Wizard, Octopi or Range Library data is used or written).
//
//   nice -n 20 node results/sims_library_2026-12-20/shots.mjs THETA_WEBSITE_BINARY [PORT]
//
// Writes png/<screen>_<w>x<h>.png and prints the device audit of each (../gui_merge_2026-12-16/smoke/device_audit.js:
// sideways overflow, controls under 44px on touch, text over text, cut text, contrast). playwright-core comes from
// the smoke folder's node_modules (SMOKE_DIR, else ../gui_merge_2026-12-16/smoke, else ~/Code/theta/...).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const [bin, portArg] = process.argv.slice(2);
if (!bin) { console.error('usage: shots.mjs THETA_WEBSITE_BINARY [PORT]'); process.exit(2); }
const port = Number(portArg || 8817);
const smoke = [process.env.SMOKE_DIR, path.join(here, '../gui_merge_2026-12-16/smoke'), path.join(os.homedir(), 'Code/theta/results/gui_merge_2026-12-16/smoke')]
  .filter(Boolean).find((d) => fs.existsSync(path.join(d, 'node_modules/playwright-core')));
const req = createRequire(path.join(smoke, 'package.json'));
const pw = await import(pathToFileURL(req.resolve('playwright-core')).href).then((x) => (x.chromium ? x : x.default));
const AUDIT = fs.readFileSync(path.join(smoke, 'device_audit.js'), 'utf8').replace(/^\s*\/\/.*$/gm, '').trim();

// ---------- the theta folder ----------
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'theta-libshots-'));
const refs = path.join(root, 'reference');
fs.mkdirSync(path.join(refs, 'range-library'), { recursive: true });
fs.mkdirSync(path.join(refs, 'gtow'), { recursive: true });
if (fs.existsSync(path.join(here, 'library'))) fs.cpSync(path.join(here, 'library'), path.join(root, 'library'), { recursive: true });

const R = 'AKQJT98765432';
const AL = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';
// A made-up hand strength 0..1 for chart cell (i, j): high cards, pairs and suitedness.
function strength(i, j) {
  const hi = 12 - Math.min(i, j);
  const lo = 12 - Math.max(i, j);
  let s = (hi * 1.15 + lo * 0.85) / 24;
  if (i === j) s = 0.45 + hi / 22;
  else if (i < j) s += 0.06 + (hi - lo <= 2 ? 0.04 : 0);
  return Math.min(1, s);
}
const sig = (x) => 1 / (1 + Math.exp(-x));
const cells = [];
for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) cells.push(strength(i, j));
const q = (x) => Math.round(Math.max(0, Math.min(1, x)) * 50);
// Per action the shares (0..1) of each cell: actions from the strongest down, each a band of the strength.
function bands(cuts, soft = 0.035) {
  return cells.map((s) => {
    const out = [];
    let left = 1;
    for (const c of cuts) { const take = Math.min(left, sig((s - c) / soft) * left); out.push(take); left -= take; }
    out.push(left);
    return out;
  });
}
function rlNode(line, seat, acts, cuts) {
  const b = bands(cuts);
  const enc = acts.map((_, a) => (a === acts.length - 1 ? '' : b.map((x) => AL[q(x[a])]).join('')));
  const freq = acts.map((_, a) => Math.round((b.reduce((t, x) => t + x[a], 0) / 169) * 1000) / 10);
  return [line, seat, acts.map((a, k) => [a[0], freq[k], a[1] ? 1 : 0, a[2]]), enc, ''];
}
const SEAT_CUT = [0.74, 0.72, 0.69, 0.66, 0.6, 0.5, 0.5];
for (const depth of [15, 20, 25, 30, 40, 50]) {
  const jam = depth <= 20;
  const nodes = [];
  for (let k = 0; k < 7; k++) {
    const line = Array(k).fill('F').join('-');
    nodes.push(jam ? rlNode(line, k, [[`R${depth}`, 1, depth], ['R2', 0, 2], ['F', 0, 0]], [SEAT_CUT[k] + 0.12, SEAT_CUT[k]])
      : rlNode(line, k, [['R2', 0, 2], ['F', 0, 0]], [SEAT_CUT[k]]));
  }
  const three = depth >= 40 ? 6.5 : 6;
  nodes.push(rlNode('F-F-F-F-F-R2', 6, [[`R${depth}`, 1, depth], [`R${three + 1}`, 0, three + 1], ['C', 0, 2], ['F', 0, 0]], [0.86, 0.74, 0.62]));
  nodes.push(rlNode('F-F-F-F-F-R2-F', 7, [[`R${depth - 1}`, 1, depth - 1], [`R${three + 1}`, 0, three + 1], ['C', 0, 2], ['F', 0, 0]], [0.88, 0.76, 0.36]));
  nodes.push(rlNode(`F-F-F-F-F-R2-F-R${three + 1}`, 5, [[`R${depth}`, 1, depth], ['C', 0, three + 1], ['F', 0, 0]], [0.8, 0.6]));
  fs.writeFileSync(path.join(refs, 'range-library', `synthetic_chipev_8max_${depth}bb.json`), JSON.stringify({
    src: 'GTOW', depth, model: 'chip EV', ante: '1bb BB ante, from the stack', anteEach: 0, anteBB: 1, note: 'synthetic', nodes,
  }));
}
// kk/1 trees: an Octopi-style 8-max 25bb (0.125 each on top) and a GTOW-style ICM 6-max 20bb.
function kk1(source, n, depth, icm, ante) {
  const names = ['UTG', 'UTG+1', 'UTG+2', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'].slice(9 - n);
  const nodes = {};
  const chartPct = (b, a) => b.map((x) => Math.round(x[a] * 1000) / 10);
  for (let k = 0; k < n - 1; k++) {
    const line = Array(k).fill('F').join('-');
    const b = bands([SEAT_CUT[k + 8 - n] + (icm ? 0.04 : 0)]);
    nodes[`${names[k]} @ ${line}`] = { line, actor: names[k], actions: [{ code: 'R2', size: 2, allin: false, freq: 0 }, { code: 'F', size: 0, allin: false, freq: 0 }], f: [chartPct(b, 0), null] };
  }
  const b = bands([0.9, 0.78, 0.4]);
  const vs = `${Array(n - 3).fill('F').join('-')}-R2-F`;
  nodes[`BB @ ${vs}`] = { line: vs, actor: 'BB', actions: [{ code: `R${depth}`, size: depth, allin: true, freq: 0 }, { code: 'R7', size: 7, allin: false, freq: 0 }, { code: 'C', size: 2, allin: false, freq: 0 }, { code: 'F', size: 0, allin: false, freq: 0 }], f: [chartPct(b, 0), chartPct(b, 1), chartPct(b, 2), null] };
  for (const node of Object.values(nodes)) node.actions.forEach((a, i) => { a.freq = node.f[i] ? Math.round((node.f[i].reduce((s, x) => s + x, 0) / 169) * 10) / 10 : 0; });
  for (const node of Object.values(nodes)) { const rest = 100 - node.actions.reduce((s, a, i) => s + (node.f[i] ? a.freq : 0), 0); node.actions.forEach((a, i) => { if (!node.f[i]) a.freq = Math.round(rest * 10) / 10; }); }
  const order = [];
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) order.push(i === j ? R[i] + R[j] : i < j ? `${R[i]}${R[j]}s` : `${R[j]}${R[i]}o`);
  return { meta: { source, n, stacks: Array(n).fill(depth), ...ante, icm, model: icm ? 'icm' : 'chipev', date: '2026-12-01', format: 'kk/1', order }, nodes };
}
fs.writeFileSync(path.join(refs, 'gtow', 'synthetic_octopi_8max_25bb.json'), JSON.stringify(kk1('octopi', 8, 25, false, { ante: 0.125, anteType: 'REGULAR', bbAnte: 0 })));
fs.writeFileSync(path.join(refs, 'gtow', 'synthetic_gtow_icm_6max_20bb.json'), JSON.stringify(kk1('gtow', 6, 20, true, { bbAnte: 1, ante: 0, anteType: 'bb' })));

// ---------- the server ----------
const server = spawn(bin, ['http', '--addr', `127.0.0.1:${port}`, '--root', root], { stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, THETA_CACHE: 'off' } });
const base = `http://127.0.0.1:${port}/`;
for (let i = 0; i < 100; i++) {
  try { if ((await fetch(`${base}api/server`)).ok) break; } catch { /* not yet */ }
  await new Promise((r) => setTimeout(r, 150));
}

// Two favourites, as a user would star them.
for (const [depth, line] of [[25, 'F-F-F-F-F-R2-F'], [20, 'F-F-F-F-F']]) {
  const id = `ref:${path.join(refs, 'range-library', `synthetic_chipev_8max_${depth}bb.json`)}#${line}`;
  await fetch(`${base}api/library_mark`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ library: path.join(root, 'library'), id, favourite: true }) });
}

// ---------- the shots ----------
const SIZES = [{ w: 1440, h: 900 }, { w: 1280, h: 720 }, { w: 390, h: 844, phone: true }];
const refId = (depth, line) => `ref:${path.join(refs, 'range-library', `synthetic_chipev_8max_${depth}bb.json`)}#${line}`;
const SCREENS = [
  { name: 'home', hash: '#/' },
  { name: 'browser', hash: '#/library', state: { path: ['chipev', '8', '25'], selected: refId(25, 'F-F-F-F-F-R2-F') } },
  { name: 'search', hash: '#/library', query: 'BTN vs BB 35bb', desk: true },
  { name: 'spot', hash: `#/library?spot=${encodeURIComponent(refId(25, 'F-F-F-F-F-R2-F'))}` },
];
fs.mkdirSync(path.join(here, 'png'), { recursive: true });
const browser = await pw.chromium.launch({ channel: 'chrome', headless: true });
let bad = 0;
for (const sc of SCREENS.filter((x) => !process.env.ONLY || process.env.ONLY.split(',').includes(x.name))) {
  for (const s of SIZES) {
    if (s.phone && sc.desk) continue;
    const ctx = await browser.newContext({ viewport: { width: s.w, height: s.h }, deviceScaleFactor: s.phone ? 2 : 1, isMobile: !!s.phone, hasTouch: !!s.phone });
    const init = { 'theta.settings.libraryReference': [refs], 'theta.settings.redesign': true, 'theta.library.state': sc.state || {}, 'theta.library.query': sc.query || '' };
    await ctx.addInitScript((kv) => { for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, JSON.stringify(v)); }, init);
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(base + sc.hash);
    await page.waitForTimeout(1500);
    const out = `png/${sc.name}_${s.w}x${s.h}.png`;
    await page.screenshot({ path: path.join(here, out) });
    const a = await page.evaluate(`(${AUDIT})(${JSON.stringify({ touch: !!s.phone })})`);
    const n = (k) => (Array.isArray(a[k]) ? a[k].length : a[k] ? 1 : 0);
    const line = `${out}  over ${a.over}  small ${n('small')}  overlap ${n('overlap')}  clipped ${n('clipped')}  contrast ${n('contrast')}${errors.length ? `  errors ${errors.join(' | ')}` : ''}`;
    console.log(line);
    if (a.over || errors.length) bad++;
    if (process.env.DETAIL) console.log(JSON.stringify({ small: a.small, overlap: a.overlap, clipped: a.clipped, contrast: a.contrast }, null, 1).slice(0, 3000));
    await ctx.close();
  }
}
await browser.close();
server.kill();
fs.rmSync(root, { recursive: true, force: true });
process.exit(bad ? 1 : 0);
