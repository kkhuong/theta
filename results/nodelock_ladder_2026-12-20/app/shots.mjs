// The Ladder view in the real app (results/nodelock_ladder_2026-12-20/README.md): a river spot solved through the API,
// the postflop page opened at OOP facing IP's 50 % bet, an overfold ladder (+5 +10 +20) run from the view, then the
// +20 column picked (its tree opened). Needs a running theta-website (SMOKE_SERVER) serving this checkout's web folder
// and playwright-core (../../gui_merge_2026-12-16/smoke/node_modules); Chromium is the installed Google Chrome.
//
//   SMOKE_SERVER=http://127.0.0.1:PORT/ node shots.mjs
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const SERVER = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');
const req = createRequire(process.env.SMOKE_PACKAGE || path.join(here, '../../gui_merge_2026-12-16/smoke/package.json'));
const pw = req('playwright-core');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(page, fn, ms) {
  const end = Date.now() + ms;
  while (!(await page.evaluate(fn).catch(() => false))) {
    if (Date.now() > end) throw new Error(`timed out: ${String(fn).slice(0, 120)}`);
    await sleep(150);
  }
}
const api = async (op, args) => {
  const r = await fetch(`${SERVER}api/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) });
  const j = await r.json();
  if (!r.ok) throw new Error(`${op}: ${JSON.stringify(j)}`);
  return j.result;
};
await api('postflop_solve', {
  board: 'Ks9d5c2h2d', pot: 20, stack: 40,
  oop_range: 'AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s', ip_range: 'AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s',
  bets: { river: { bet: '50,100', raise: '100' } }, accuracy: 0.2, max_iterations: 400, handle: 'pf-shot',
});
const browser = await pw.chromium.launch({ channel: 'chrome' });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.goto(SERVER);
await page.evaluate(() => {
  const set = (k, v) => localStorage.setItem(`theta.${k}`, JSON.stringify(v));
  set('postflop.handle', 'pf-shot');
  set('postflop.simView', false);
  set('postflop.view', 'ladder');
  set('postflop.solvedSpot', { oop: 'BB', ip: 'BTN', model: 'chip', pot: 20, stack: 40, board: 'Ks9d5c2h2d' });
  set('postflop.ladderSetup', { leak: 'overfold', steps: '+5 +10 +20', earlier: true });
});
await page.goto(`${SERVER}#/postflop`);
await until(page, () => document.querySelectorAll('.act-btn').length > 0, 30000);
const clickAct = async (re) => {
  const b = page.locator('.act-btn', { hasText: re }).first();
  await b.click();
  await sleep(600);
};
await clickAct(/^Check/);
await clickAct(/Bet 10/);
await until(page, () => !!document.querySelector('.ld-setup'), 15000);
await page.screenshot({ path: path.join(here, 'ladder_setup_1440x900.png') });
await page.locator('.ld-setup button', { hasText: 'Run ladder' }).click();
await until(page, () => document.querySelectorAll('.ld-col').length === 4, 120000);
await sleep(500);
await page.screenshot({ path: path.join(here, 'ladder_1440x900.png') });
await page.setViewportSize({ width: 1280, height: 720 });
await sleep(400);
await page.screenshot({ path: path.join(here, 'ladder_1280x720.png') });
await page.setViewportSize({ width: 1440, height: 900 });
await page.locator('.ld-col').nth(3).click();
await until(page, () => document.querySelector('.ld-col.pick')?.textContent.startsWith('+20'), 30000);
await sleep(600);
await page.screenshot({ path: path.join(here, 'ladder_step20_1440x900.png') });
const report = await page.evaluate(() => ({
  columns: [...document.querySelectorAll('.ld-col .ld-ct')].map((x) => x.textContent),
  locks: [...document.querySelectorAll('.lk-chip')].map((x) => x.textContent),
  overflowX: document.documentElement.scrollWidth > window.innerWidth,
}));
console.log(JSON.stringify(report));
await browser.close();
