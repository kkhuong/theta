import { createRequire } from 'node:module';
import fs from 'node:fs';
const require = createRequire('/usr/lib/node_modules/x.js');
let pw; try { pw = require('playwright'); } catch { pw = createRequire(process.execPath.replace(/bin\/node$/, 'lib/node_modules/x.js'))('playwright'); }
const URL0 = process.env.APP || 'http://127.0.0.1:8801/app/';
export const FORM = { board: 'Kh7d2c5s9h', pot: 6, stack: 97, preset: 'srp', oop: 'AK,QQ,88', ip: 'KQ,JJ,99', maxIterations: 100, accuracyV: 2, threads: 2 };
export async function open(route, stores = {}, { width = 1280, height = 800, dark = false, scale = 1, app = URL0 } = {}) {
  const b = await pw.chromium.launch();
  const ctx = await b.newContext({ viewport: { width, height }, colorScheme: dark ? 'dark' : 'light', deviceScaleFactor: scale, isMobile: width < 600, hasTouch: width < 600 });
  await ctx.addInitScript((s) => { if (sessionStorage.seeded) return; sessionStorage.seeded = 1; for (const [k, v] of Object.entries(s)) localStorage.setItem(`theta.${k}`, JSON.stringify(v)); }, stores);
  const page = await ctx.newPage();
  const log = [];
  page.on('pageerror', (e) => log.push('PAGEERROR ' + e.message));
  page.on('console', (m) => { if (m.type() === 'error') log.push('console ' + m.text()); });
  await page.goto(app + route);
  await page.waitForTimeout(700);
  return { b, page, log };
}
export const seen = (page) => page.evaluate(() => {
  const vis = (e) => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden';
  return [...document.querySelectorAll('.err, .toast, [role=alert], .bad, [aria-invalid=true]')].filter(vis).map((e) => `${e.tagName}.${e.className}${e.getAttribute('aria-invalid') ? '[invalid]' : ''}: ${(e.innerText || e.value || '').slice(0, 400)}`);
});
