// The update line at four sizes (results/update_line_2026-12-20/README.md): the Sims home and a Sims solve screen,
// with the update line in each state (available, available under the restart note, updating, failed) and, at
// 1568x773, the bug this pass fixed (the line stretched into the page's 1fr row when the restart note was hidden).
// The states are not real: the browser answers GET /api/update and GET /api/server itself (Playwright's page.route),
// so nothing in theta or its update path changes and no version file is read.
//
//   SMOKE_SERVER=http://127.0.0.1:PORT/ SHOTS=dir PREFIX=after [ENGINE=webkit] [ONLY=phone,tablet,laptop,desktop,bug] node shots.mjs
//
// Needs a running theta-website serving the web folder to shoot (THETA_WEB_DIR) and playwright-core (the smoke
// folder's node_modules, ../gui_merge_2026-12-16/smoke). Chromium is the installed Google Chrome.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const SERVER = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');
const SHOTS = process.env.SHOTS || here;
const PREFIX = process.env.PREFIX || 'after';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// waitForFunction evaluates a string, which the app's CSP refuses in WebKit: poll instead (as devices.mjs does)
async function until(page, fn, ms) {
  const end = Date.now() + ms;
  while (!(await page.evaluate(fn).catch(() => false))) {
    if (Date.now() > end) throw new Error(`timed out after ${ms} ms: ${String(fn).slice(0, 120)}`);
    await sleep(150);
  }
}
// The device check's audit (../gui_merge_2026-12-16/smoke/device_audit.js); only what it finds in the two notes is
// counted here: contrast, text over text, cut text, touch targets under 44px, and sideways scroll of the page.
const AUDIT = fs.readFileSync(path.join(here, '../gui_merge_2026-12-16/smoke/device_audit.js'), 'utf8').replace(/^\s*\/\/.*$/gm, '').trim();
const NOTE = /up-|restart-note|"(Update now|Try again|Hide|Dismiss|Version|Updat|The update|theta was)/;
const req = createRequire(path.join(here, '../gui_merge_2026-12-16/smoke/package.json'));
const pw = await import(pathToFileURL(req.resolve('playwright-core')).href).then((x) => (x.chromium ? x : x.default));

const base = { current: 7, latest: 8, behind: 3, title: 'Faster turn solves', at: '', why: null, published: true, built: 7, rebuild: false,
  manual: false, instructions: null, step: null, error: null, recover: null, checked: true, boot: 'b1', restarts: true, running: 0 };
const STATES = {
  available: { ...base, state: 'available' },
  restart: { ...base, state: 'available' }, // with the restart note
  updating: { ...base, state: 'updating', step: 'Building… theta-postflop v0.1.0' },
  failed: { ...base, state: 'failed', why: "Version 8 was downloaded, but it didn't build: cargo exited with status 101",
    recover: 'The program that is running stays the old one and keeps working. To finish the update, run cargo build --release in ~/theta and restart, or press Try again.' },
};
const SIZES = [['phone', 390, 844, true], ['tablet', 834, 1194, true], ['laptop', 1280, 720, false], ['desktop', 1920, 1080, false]];
const PFORM = { board: 'Kh7d2c', pot: 6.1, stack: 37.71, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 1, oop: 'AA,KK,77,22,AKs,KQs,QJs,JTs,T9s,98s', ip: 'AA,QQ,TT,AK,KQs,JTs,76s', maxIterations: 40, threads: 2, accuracy: 3, oopPos: 'BB', ipPos: 'BTN' };

const ENGINE = process.env.ENGINE || 'chromium'; // webkit: Playwright's WebKit (the desktop app's engine)
const browser = ENGINE === 'chromium' ? await pw.chromium.launch({ channel: 'chrome' }) : await pw[ENGINE].launch();
fs.mkdirSync(SHOTS, { recursive: true });
const report = [];

async function context(w, hgt, touch) {
  const ctx = await browser.newContext({ viewport: { width: w, height: hgt }, hasTouch: touch, isMobile: touch, bypassCSP: true });
  const st = { update: null, restart: false, touch };
  await ctx.route('**/api/update', (route) => (st.update && route.request().method() === 'GET'
    ? route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st.update) }) : route.continue()));
  await ctx.route('**/api/server', async (route) => {
    const r = await route.fetch();
    const j = await r.json();
    if (st.restart) j.binary_newer = true;
    await route.fulfill({ response: r, json: j });
  });
  await ctx.addInitScript((f) => {
    if (sessionStorage.getItem('shots.seeded')) return;
    sessionStorage.setItem('shots.seeded', '1');
    localStorage.clear();
    localStorage.setItem('theta.postflop.form', JSON.stringify(f));
    localStorage.setItem('theta.postflop.handle', 'null');
    localStorage.setItem('theta.postflop.simView', 'true');
  }, PFORM);
  return { ctx, st, page: await ctx.newPage() };
}

// The sizes of the shell's rows, for the README: the update line's height and where the page starts.
const measure = (page) => page.evaluate(() => {
  const r = (sel) => { const e = document.querySelector(sel); if (!e || e.hidden || getComputedStyle(e).display === 'none') return null; const b = e.getBoundingClientRect(); return { top: Math.round(b.top), h: Math.round(b.height) }; };
  const up = r('.up-line'); const note = r('.restart-note'); const main = r('.main');
  const overlap = up && note ? Math.max(0, Math.min(note.top + note.h, up.top + up.h) - Math.max(note.top, up.top)) : 0;
  return { bar: r('.bar'), note, up, main, overlap, over: document.documentElement.scrollWidth - innerWidth, text: document.querySelector('.up-line')?.innerText.replace(/\s+/g, ' ').trim() || '' };
});

async function shoot(page, st, name, state, view) {
  st.update = STATES[state];
  st.restart = state === 'restart';
  await page.reload();
  await page.waitForSelector('.bar .nav a', { state: 'attached' });
  if (view === 'solve') await until(page, () => document.querySelectorAll('.sm-cell').length === 169, 60000);
  await until(page, () => document.querySelector('.up-line') && !document.querySelector('.up-line').hidden, 15000);
  if (st.restart) await until(page, () => !document.querySelector('.restart-note').hidden, 15000);
  await sleep(500);
  const m = await measure(page);
  const a = await page.evaluate(`(${AUDIT})(${JSON.stringify({ touch: st.touch })})`);
  m.fails = [...(a.over > 0 ? [`scrolls sideways by ${a.over}px`] : []),
    ...[...a.small, ...a.overlap, ...a.clipped.filter((x) => !/up-text/.test(x)), ...a.contrast].filter((x) => NOTE.test(x))];
  if (m.overlap) m.fails.push(`the notes overlap by ${m.overlap}px`);
  report.push({ name, ...m });
  await page.screenshot({ path: path.join(SHOTS, `${PREFIX}_${name}.png`) });
  console.log(`${name}: up ${JSON.stringify(m.up)} note ${JSON.stringify(m.note)} main ${JSON.stringify(m.main)} overlap ${m.overlap} over ${m.over} | ${m.text}${m.fails.length ? `\n   FAIL ${m.fails.join(' | ')}` : ''}`);
}

const only = process.env.ONLY ? process.env.ONLY.split(',') : null;
for (const [label, w, hgt, touch] of SIZES) {
  if (only && !only.includes(label)) continue;
  const { ctx, st, page } = await context(w, hgt, touch);
  await page.goto(`${SERVER}app/#/`);
  await page.waitForSelector('.sh-page');
  for (const state of Object.keys(STATES)) await shoot(page, st, `home_${state}_${label}_${w}x${hgt}`, state, 'home');
  // a Sims solve screen: the small postflop spot of the device check
  st.update = null;
  await page.goto(`${SERVER}app/#/postflop`);
  await sleep(800);
  await page.locator('button', { hasText: /^Solve/ }).first().click();
  await until(page, () => document.querySelectorAll('.sm-cell').length === 169, 240000);
  await sleep(1500);
  for (const state of Object.keys(STATES)) await shoot(page, st, `solve_${state}_${label}_${w}x${hgt}`, state, 'solve');
  await ctx.close();
}
// the bug as the owner saw it: 1568x773, the update line without the restart note, on the Sims home
if (!only || only.includes('bug')) {
  const { ctx, st, page } = await context(1568, 773, false);
  await page.goto(`${SERVER}app/#/`);
  await page.waitForSelector('.sh-page');
  await shoot(page, st, 'home_available_1568x773', 'available', 'home');
  await ctx.close();
}
fs.writeFileSync(path.join(SHOTS, `${PREFIX}_measures.json`), JSON.stringify(report, null, 1));
const failed = report.filter((r) => r.fails.length);
console.log(failed.length ? `update line: ${failed.length} state(s) with findings` : `update line: pass (${report.length} states)`);
await browser.close();
