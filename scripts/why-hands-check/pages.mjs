// The WHY words in a real browser (Playwright's Chromium), at phone, tablet and desktop width: the Insights lines of the
// Postflop page, a cell's Insights on the Sims screen, and a My Hands replay. Fails when two panes of a page are drawn over
// each other, the page is wider than the screen, a WHY line cannot be read where it is, or a script fails.
//
//   node pages.mjs --bin PATH/theta-website [--web DIR] [--shots DIR]     (PLAYWRIGHT_MODULE: where playwright is, if not global)
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { start } from './server.mjs';
import { RANGES } from './spots.mjs';

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '../..');
const opt = { web: path.join(root, 'crates/theta-server/web') };
for (let i = 2; i < process.argv.length; i += 2) opt[process.argv[i].replace(/^--/, '')] = process.argv[i + 1];
process.env.THETA_WEB_DIR = opt.web;
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || 'playwright');
const { call, stop, url } = await start(opt.bin);
let bad = 0;
const check = (ok, what) => { if (!ok) bad++; console.log(`${ok ? 'ok   ' : 'WRONG'} ${what}`); };
const browser = await chromium.launch();
try {
  // A straight on the board: 44 bets big to fold out other hands that play the board, and a small bet splits the pot.
  const board = '9h8d7c6s5h';
  await call('postflop_solve', { handle: 'pages', board, pot: 5.9, stack: 16.8, oop_range: RANGES.wide.oop, ip_range: RANGES.wide.ip, bets: { river: { bet: '33,100', raise: '100' } }, accuracy: 0.2, max_iterations: 400, device: 'cpu', threads: 2 });
  const hands = fs.readFileSync(path.join(root, 'crates/theta-api/tests/data/my_hands.txt'), 'utf8').replace('[Kh Qd]', '[Qh Jd]'); // a flop call that is a mistake
  for (const [name, view] of Object.entries({ phone: { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }, tablet: { viewport: { width: 900, height: 1000 } }, desktop: { viewport: { width: 1440, height: 900 }, colorScheme: 'dark' } })) {
    const context = await browser.newContext(view);
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => { if (m.type() === 'error' && !/status of 400/.test(m.text())) errors.push(m.text()); }); // 400: the form asks what fits in memory
    const shot = async (what) => { if (opt.shots) await page.screenshot({ path: path.join(opt.shots, `${name}_${what}.png`) }); };
    const panes = async (what) => {
      const r = await page.evaluate(() => {
        const box = [...document.querySelectorAll('.study > *')].map((el) => { const b = el.getBoundingClientRect(); return { x: b.left, r: b.right, y: b.top, b: getComputedStyle(el).overflowY === 'visible' ? b.top + el.scrollHeight : b.bottom }; }).filter((b) => b.r > b.x);
        return { over: box.some((a, i) => box.slice(i + 1).some((c) => Math.min(a.r, c.r) - Math.max(a.x, c.x) > 1 && Math.min(a.b, c.b) - Math.max(a.y, c.y) > 1)), wide: document.documentElement.scrollWidth - innerWidth };
      });
      check(!r.over, `${name}, ${what}: no pane over another`);
      check(r.wide <= 0, `${name}, ${what}: no wider than the screen`);
    };
    /** Whether the element is what a finger would hit at its middle. */
    const readable = (loc) => loc.evaluate((el) => { el.scrollIntoView({ block: 'center' }); const b = el.getBoundingClientRect(); const top = document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2); return el.contains(top) || (top?.contains(el) ?? false); });
    const open = async (sims) => {
      await page.goto(url);
      await page.evaluate(([s, b]) => { for (const [k, v] of Object.entries({ handle: 'pages', simView: s, simPath: 'r:0', view: 'why', solvedSpot: { oop: 'BB', ip: 'BTN', model: 'chip', pot: 5.9, stack: 16.8, board: b } })) for (const kept of [localStorage, sessionStorage]) kept.setItem(`theta.postflop.${k}`, JSON.stringify(v)); }, [sims, board]);
      await page.goto(`${url}#/postflop`);
      await page.reload();
    };
    await open(false);
    await page.waitForSelector('.why-line', { timeout: 60000 });
    check(await readable(page.locator('.why-line', { hasText: /^Weak pair/ })), `${name}, Insights: a line can be read and tapped`);
    const tip = await page.locator('.why-line', { hasText: /^Weak pair/ }).getAttribute('title');
    check(/Mostly folds out worse or same .*from the same hand/.test(tip), `${name}, Insights: ${tip}`);
    await shot('insights');
    await panes('Insights');
    await open(true);
    await page.locator('.sm-cell', { hasText: /^44/ }).first().click();
    if (name === 'phone') await page.locator('.sm-tabs button, .sm-tabs [role=tab]', { hasText: 'Insights' }).first().click();
    await page.waitForSelector('.sm-why-t', { state: 'visible', timeout: 30000 });
    const heading = await page.locator('.sm-why-t').first().textContent();
    check(heading === '44, weak pair, b102 folds out the same hand, b34 splits the pot', `${name}, Sims: ${heading}`);
    await page.locator('.sm-why').first().scrollIntoViewIfNeeded();
    await shot('sims');
    await page.goto(`${url}#/hands`);
    await page.locator('.pane-l textarea').first().fill(hands);
    await page.locator('button', { hasText: /^Review$/ }).click();
    const row = page.locator('tr[data-hand="300000000001"]').first();
    await row.waitFor({ timeout: 400000 });
    const free = await readable(row);
    check(free, `${name}, My Hands: the mistake can be tapped`);
    if (free) {
      await row.click();
      check(await readable(page.locator('.mh-why-row .num').first()), `${name}, My Hands: the WHY rows can be read`);
      // The mistake: a call where the solve folds. "Best" stands by the fold.
      const heads = await page.$$eval('.mh-why summary', (l) => l.map((x) => x.textContent).filter((t) => /over (Best)?\s*Fold/.test(t)));
      check(heads.some((t) => /^Why Call .*\(yours\) over Best\s*Fold/.test(t)), `${name}, My Hands: ${heads[0]}`);
      await shot('myhands');
    }
    await panes('My Hands');
    check(!errors.length, `${name}: no script error${errors.length ? `: ${errors.join(' | ')}` : ''}`);
    await context.close();
  }
} finally { await browser.close(); stop(); }
console.log(bad ? `${bad} wrong` : 'all right');
process.exitCode = bad ? 1 : 0;
