// The device and platform check of the Sims pages (results/sims_polish_2026-12-19): every Sims page state at every
// device size, in every browser engine that is installed, through Playwright. Per engine, two browser contexts (mouse;
// touch: phones and tablets with `pointer: coarse` and, in Chromium and WebKit, mobile emulation) walk the states once
// (two small solves each) and at each state resize through their sizes and run device_audit.js:
//   home        the Sims home
//   tournament  the tournament setup (the smoke page simspre's final table, BB ante from the stack, blind first)
//   preflop     its push / fold solve on the Sims screen (ICM, BTN to act after the folds)
//   postflop    Kh7d2c, pot 6.1bb, 37.71bb behind (a stack with a fraction of a chip: the all-in that once read b607), BB vs BTN, flop b50 or all-in, turn b75 or all-in (40 iterations)
//   turn        the same spot after BB's flop bet, BTN calls and the 4s: BB's all-in is labelled All-in, never bNNN
//   report      the flop report under the strip (before any flop report is run)
// Each state x size fails on: the page scrolling sideways; text over text; text cut by its box; contrast under WCAG
// AA; on touch, a control under 44px (but the strip's compact rows: README, "the compact strip exception"); the
// range grid not square, outside the window or scrolled to; an all-in labelled as a bet size; runtime errors.
// Also, once per engine: keyboard focus is visible on the first 30 Tab stops of the Sims screen, and the grid
// does not move while the panels fill in after a solve (layout shift).
//
//   node devices.mjs                         every engine installed, every size (a few minutes)
//   DEVICES_QUICK=1 node devices.mjs         the gate's set: Chromium at 390x844 touch, 834x1194 touch,
//                                            1280x720, 1920x1080, 1280x720 at 200% zoom; WebKit at 390x844
//                                            touch; Firefox at 1440x900 (an engine not installed is skipped)
//   DEVICES_ENGINES=chromium,webkit DEVICES_SHOTS=dir DEVICES_JSON=out.json node devices.mjs
//   DEVICES_WIDE_FONT=1                      the page's font replaced by Verdana (as wide as Linux's DejaVu Sans:
//                                            WebKitGTK and a Linux browser fall back to it when Helvetica / Arial
//                                            are missing)
// Needs a running theta-website (SMOKE_SERVER, default http://127.0.0.1:8799/) serving this checkout's web folder,
// and the npm package `playwright` or `playwright-core` (in this folder's node_modules, or PLAYWRIGHT_MODULE=path).
// Chromium falls back to the installed Google Chrome when Playwright's own Chromium is not downloaded.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const SERVER = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');
const QUICK = !!process.env.DEVICES_QUICK;
const SHOTS = process.env.DEVICES_SHOTS || '';
const WIDE = !!process.env.DEVICES_WIDE_FONT;
const AUDIT = fs.readFileSync(path.join(here, 'device_audit.js'), 'utf8').replace(/^\s*\/\/.*$/gm, '').trim();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function loadPlaywright() {
  const req = createRequire(path.join(here, 'package.json'));
  for (const m of [process.env.PLAYWRIGHT_MODULE, 'playwright', 'playwright-core'].filter(Boolean)) {
    try { const x = await import(pathToFileURL(req.resolve(m)).href); const pw = x.chromium ? x : x.default; if (pw?.chromium) return pw; } catch { /* next */ }
  }
  return null;
}

// ---------- the devices ----------
// [label, width, height, { touch, scale }]; scale 2 at half the size is the browser's 200% zoom of the full size.
const ALL = {
  mouse: [['laptop 1280x720', 1280, 720], ['laptop 1440x900', 1440, 900], ['desktop 1920x1080', 1920, 1080], ['wide 2560x1440', 2560, 1440],
    ['zoom 200% of 1280x720', 640, 360, { scale: 2 }], ['zoom 200% of 1440x900', 720, 450, { scale: 2 }], ['window 834x1194', 834, 1194]],
  touch: [['phone 360x780', 360, 780], ['phone 390x844', 390, 844], ['large phone 430x932', 430, 932], ['phone landscape 844x390', 844, 390],
    ['tablet 834x1194', 834, 1194], ['tablet 1194x834', 1194, 834], ['tablet 1024x1366', 1024, 1366], ['tablet 1366x1024', 1366, 1024]],
};
const QUICK_SET = {
  chromium: { mouse: ['laptop 1280x720', 'desktop 1920x1080', 'zoom 200% of 1280x720'], touch: ['phone 390x844', 'tablet 834x1194'] },
  webkit: { mouse: [], touch: ['phone 390x844'] },
  firefox: { mouse: ['laptop 1440x900'], touch: [] },
};
const sizesFor = (engine, kind) => (QUICK ? ALL[kind].filter((s) => QUICK_SET[engine][kind].includes(s[0])) : ALL[kind]);

// ---------- the spots ----------
const QFORM = {
  name: 'Smoke FT', source: '', entries: 300, left: 6, prizePool: 30000, wsop: false, flight: false, paidShare: 12.5,
  payoutMode: 'pasted', ladderText: '1\t9000\n2\t6000\n3\t4500\n4\t3500\n5\t2700\n6\t2000\n7-9\t800', payouts: [9000, 6000, 4500, 3500, 2700, 2000, 800, 800, 800],
  fieldMode: 'average', avg: 30000, fieldText: '', unit: 'chips', players: 6, stacks: [24000, 60000, 18000, 36000, 30000, 12000],
  names: ['Ann', 'Bo', 'Cy', 'Di', 'Ed', 'Flo'], sb: 500, bb: 1000, anteKind: 'bb', ante: 1000, bbOrder: 'blind_first',
};
const PFORM = { bunching: 'none', anteType: 'none', model: 'chip', board: 'Kh7d2c', pot: 6.1, stack: 37.71, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 1, oop: 'AA,KK,77,22,AKs,KQs,QJs,JTs,T9s,98s', ip: 'AA,QQ,TT,AK,KQs,JTs,76s', maxIterations: 40, threads: 2, accuracy: 3, oopPos: 'BB', ipPos: 'BTN' };
const SIZES_OK = /^(b\d{1,2}\b|r\d+|All-in|Check|Call|Fold)/; // this tree's sizes are 50 and 75: a bNNN is an all-in written as a bet


async function main() {
  const pw = await loadPlaywright();
  if (!pw) { console.log('SKIP devices: no playwright / playwright-core module (npm install in this folder)'); console.log('devices: skipped'); return; }
  const engines = (process.env.DEVICES_ENGINES || 'chromium,webkit,firefox').split(',');
  const results = [];
  const fails = [];
  const notes = [];
  for (const engine of engines) {
    const bt = pw[engine];
    let browser = null;
    try { browser = await bt.launch(); } catch (e) {
      if (engine === 'chromium') { try { browser = await bt.launch({ channel: 'chrome' }); notes.push('chromium: Playwright\'s own Chromium is not installed; used Google Chrome'); } catch { /* none */ } }
      if (!browser) { notes.push(`${engine}: not installed (${String(e.message).split('\n')[0].slice(0, 120)})`); continue; }
    }
    const version = browser.version();
    for (const kind of ['touch', 'mouse']) {
      const sizes = sizesFor(engine, kind);
      if (!sizes.length) continue;
      const t0 = Date.now();
      let r;
      try { r = await walk(browser, engine, kind, sizes, notes); } catch (e) { r = [{ state: 'walk', size: kind, kind, audit: {}, fails: [`stopped: ${String(e.message).split('\n')[0].slice(0, 200)}`] }]; }
      for (const x of r) { x.engine = `${engine} ${version}`; results.push(x); fails.push(...x.fails.map((f) => `${engine} ${x.size} ${x.state}: ${f}`)); }
      console.log(`${r.every((x) => !x.fails.length) ? 'PASS' : 'FAIL'} ${engine.padEnd(8)} ${kind.padEnd(5)} ${sizes.length} sizes x ${new Set(r.map((x) => x.state)).size} states, ${Math.round((Date.now() - t0) / 1000)} s`);
    }
    await browser.close();
  }
  for (const n of notes) console.log(`   note: ${n}`);
  const known = [...new Set(results.filter((r) => r.audit?.known).map((r) => `${r.engine.split(' ')[0]} ${r.size}: ${r.audit.known.replace(/\d+px under/, 'N px under')}`))];
  for (const k of known) console.log(`   known limit: ${k}`);
  for (const f of fails.slice(0, 80)) console.log(`   x ${f}`);
  if (fails.length > 80) console.log(`   … ${fails.length - 80} more`);
  if (process.env.DEVICES_JSON) fs.writeFileSync(process.env.DEVICES_JSON, JSON.stringify({ notes, results }, null, 1));
  console.log(fails.length ? `devices: ${fails.length} failure(s)` : `devices: pass (${results.length} page states)`);
  process.exitCode = fails.length ? 1 : 0;
}

async function walk(browser, engine, kind, sizes, notes) {
  const touch = kind === 'touch';
  const [, w0, h0, o0 = {}] = sizes[0];
  const ctxOpts = { viewport: { width: w0, height: h0 }, deviceScaleFactor: o0.scale || 1, hasTouch: touch, bypassCSP: true }; // the app's CSP has no 'unsafe-eval': the audit is evaluated as text
  if (touch && engine !== 'firefox') ctxOpts.isMobile = true;
  let ctx;
  try { ctx = await browser.newContext(ctxOpts); } catch (e) { delete ctxOpts.isMobile; ctx = await browser.newContext(ctxOpts); notes.push(`${engine} ${kind}: ${String(e.message).split('\n')[0].slice(0, 100)}`); }
  await ctx.addInitScript(({ q }) => {
    if (sessionStorage.getItem('devices.seeded')) return;
    sessionStorage.setItem('devices.seeded', '1');
    localStorage.clear();
    localStorage.setItem('theta.preflop.kind', '"quick"');
    localStorage.setItem('theta.preflop.show', '"setup"');
    localStorage.setItem('theta.preflop.qForm', JSON.stringify(q));
  }, { q: QFORM });
  if (WIDE) await ctx.addInitScript(() => { const s = document.createElement('style'); s.textContent = '*, *::before, *::after { font-family: Verdana, "DejaVu Sans", sans-serif !important; }'; const put = () => document.head.append(s); if (document.head) put(); else document.addEventListener('DOMContentLoaded', put); });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e.message).split('\n')[0]));
  page.on('console', (m) => { if (m.type() === 'error' && !/memory_mb|400 \(Bad Request\)/.test(m.text())) errors.push(m.text().slice(0, 200)); });
  const $$text = (sel) => page.$$eval(sel, (els) => els.map((e) => e.textContent.replace(/\s+/g, ' ').trim()));
  const out = [];
  const audit = async (state, extra = () => []) => {
    for (const [label, w, hgt, o = {}] of sizes) {
      if (o.scale && o.scale !== (ctxOpts.deviceScaleFactor || 1)) continue; // a scale needs its own context (below)
      await page.setViewportSize({ width: w, height: hgt });
      await sleep(350);
      await page.evaluate(() => { scrollTo(0, 0); for (const e of document.querySelectorAll('.sm-page, .ts-host, .page')) e.scrollTop = 0; });
      await sleep(50);
      const a = await page.evaluate(`(${AUDIT})(${JSON.stringify({ touch })})`);
      const fails = [];
      if (a.over > 0) fails.push(`scrolls sideways by ${a.over}px`);
      const small = a.small; // the strip's compact rows are counted apart (stripSmall: README of sims_redesign_2026-12-19, the 52px bottom bar repeats them)
      if (small.length) fails.push(`${small.length} touch target(s) under 44px: ${small.slice(0, 6).join(', ')}`);
      if (a.overlap.length) fails.push(`text over text: ${a.overlap.slice(0, 4).join('; ')}`);
      if (a.clipped.length) fails.push(`cut text: ${a.clipped.slice(0, 4).join('; ')}`);
      if (a.contrast.length) fails.push(`contrast: ${a.contrast.slice(0, 4).join('; ')}`);
      // The one known limit: a phone-width window under 400px tall (a 1280x720 laptop at 200%: 640x360) has the phone
      // layout, whose grid (240px at least) and bottom bar cannot both fit; the grid is reached by a short scroll.
      const shortPhone = w <= 640 && hgt < 400 && a.grid && a.grid.square && !a.grid.scrolled;
      if (shortPhone && !a.grid.inside) a.known = `grid ${a.grid.w}px under a ${hgt}px window (the phone layout)`;
      else if (a.grid && (!a.grid.square || !a.grid.inside || a.grid.scrolled)) fails.push(`range grid ${a.grid.w}x${a.grid.h} square ${a.grid.square} inside ${a.grid.inside} scrolled ${a.grid.scrolled}`);
      if (touch && engine !== 'firefox' && !a.coarse) fails.push('pointer: coarse does not match on a touch context');
      fails.push(...(await extra()));
      if (errors.length) fails.push(`runtime errors: ${errors.splice(0).join(' | ')}`);
      if (SHOTS) { fs.mkdirSync(SHOTS, { recursive: true }); await page.screenshot({ path: path.join(SHOTS, `${engine}_${state}_${label.replace(/[^\w]+/g, '_')}.png`) }); }
      out.push({ state, size: label, kind, audit: a, fails });
    }
  };
  const go = async (hash) => { await page.goto(`${SERVER}app/${hash}`); await page.waitForSelector('.bar .nav a', { state: 'attached' }); await sleep(400); };
  const sizeLabels = async (sel) => (await $$text(sel)).filter((x) => !SIZES_OK.test(x)).map((x) => `size label "${x}" in ${sel}`);

  // home
  await go('#/');
  await page.waitForSelector('.sh-page');
  await audit('home');
  // the tournament setup
  await go('#/preflop');
  await page.waitForSelector('.ts-page .ts-eqrow', { timeout: 15000 });
  await audit('tournament');
  // its solve on the Sims screen
  await page.locator('.ts-bar button', { hasText: /^Solve/ }).first().click();
  await until(page, solved, 240000);
  await sleep(800);
  await audit('preflop');
  if (kind === 'mouse') out.push(...(await focusCheck(page, engine, 'preflop', errors)));
  // postflop
  // (A tab keeps its own spot, and this one is open already: ui.js OF_THE_TAB.)
  await page.evaluate((f) => { for (const [key, value] of Object.entries({ form: f, handle: null, simView: true })) sessionStorage.setItem(`theta.postflop.${key}`, JSON.stringify(value)); }, PFORM);
  await go('#/postflop');
  await sleep(800);
  await page.locator('button', { hasText: /^Solve/ }).first().click();
  await until(page, solved, 240000);
  const shift = await layoutShift(page);
  await audit('postflop', () => sizeLabels('.sm-strip .sm-act-t'));
  // the turn after b50 and a call: the all-in
  const act = async (re) => { await page.locator('.sm-strip .sm-cur .sm-act', { hasText: re }).first().click({ force: true }); await sleep(300); };
  await act(/^b\d/);
  await until(page, () => /^BTN/.test(document.querySelector('.sm-cur .sm-card-h')?.textContent || ''), 15000);
  await act(/^Call/);
  await until(page, () => document.querySelector('.sm-deckpick') && !document.querySelector('.sm-deckpick').hidden, 15000);
  await page.locator('.sm-deck-c:not([disabled])', { hasText: '4♠' }).first().click({ force: true });
  await until(page, () => /^BB/.test(document.querySelector('.sm-cur .sm-card-h')?.textContent || '') && document.querySelectorAll('.sm-cell').length === 169, 15000);
  await sleep(500);
  await audit('turn', async () => {
    const f = [...(await sizeLabels('.sm-strip .sm-act-t')), ...(await sizeLabels('.sm-legend > span')), ...(await sizeLabels('.sm-actbar .sm-ab-t > :first-child'))];
    const cur = await $$text('.sm-strip .sm-cur .sm-act-t');
    if (!cur.some((x) => /^All-in \d/.test(x))) f.push(`no "All-in NNbb" on BB's turn card: ${cur.join(' | ')}`);
    return f;
  });
  // the flop report under the strip
  await page.locator('.sm-strip .sm-card.sm-street', { hasText: 'FLOP' }).locator('.sm-tool').first().click({ force: true });
  await page.waitForSelector('.sm-page .sr-page', { timeout: 10000 });
  await sleep(400);
  await audit('report');
  if (kind === 'touch') out.push({ state: 'postflop', size: 'after the solve', kind, audit: { shift }, fails: shift.moved > 1 ? [`the grid moved ${shift.moved}px while the panels filled in`] : [] });
  await ctx.close();
  // 200% zoom: a context of its own (the device scale factor is fixed per context)
  for (const s of sizes.filter((x) => x[3]?.scale && x[3].scale !== (ctxOpts.deviceScaleFactor || 1))) out.push(...(await walk(browser, engine, kind, [s], notes)));
  return out;
}

/** A solve opened the Sims screen; on a busy machine the memory check may ask first: Solve anyway. */
const solved = () => {
  const ask = [...document.querySelectorAll('dialog[open] button')].find((b) => /^Solve anyway/.test(b.textContent));
  if (ask) ask.click();
  return document.querySelectorAll('.sm-cell').length === 169 && !!document.querySelector('.sm-strip .sm-cur');
};

/** Polls fn in the page (page.evaluate, not waitForFunction: WebKit refuses its string eval under the app's CSP). */
async function until(page, fn, ms) {
  const end = Date.now() + ms;
  for (;;) {
    if (await page.evaluate(fn).catch(() => false)) return;
    if (Date.now() > end) throw new Error(`timed out after ${ms} ms: ${String(fn).slice(0, 120)}`);
    await sleep(150);
  }
}

/** Tab through the first 30 stops: each focused control shows a ring (outline or box-shadow). */
async function focusCheck(page, engine, state) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => { document.activeElement?.blur(); window.focus(); });
  const missing = [];
  let stops = 0;
  for (let i = 0; i < 30; i++) {
    await page.keyboard.press(engine === 'webkit' ? 'Alt+Tab' : 'Tab');
    const f = await page.evaluate(() => {
      const e = document.activeElement;
      if (!e || e === document.body) return null;
      const s = getComputedStyle(e);
      const ring = (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0) || (s.boxShadow && s.boxShadow !== 'none');
      return { ring, what: `${e.tagName.toLowerCase()}.${String(e.className).split(' ')[0]}:${(e.textContent || e.getAttribute('aria-label') || '').trim().slice(0, 16)}` };
    });
    if (!f) continue;
    stops++;
    if (!f.ring) missing.push(f.what);
  }
  const fails = [];
  if (stops < 5) fails.push(`only ${stops} Tab stops`);
  if (missing.length) fails.push(`focus not visible on ${missing.length}: ${[...new Set(missing)].slice(0, 6).join(', ')}`);
  return [{ state, size: 'keyboard focus', kind: 'mouse', audit: { stops, missing }, fails }];
}

/** How far the grid and the strip move in the 3 s after a solve opens the Sims screen (the panels filling in). */
async function layoutShift(page) {
  return page.evaluate(async () => {
    const pos = () => { const g = document.querySelector('.sm-grid')?.getBoundingClientRect(); const s = document.querySelector('.sm-strip')?.getBoundingClientRect(); return [g?.left, g?.top, g?.width, s?.top, s?.height]; };
    const a = pos();
    let moved = 0;
    for (let i = 0; i < 15; i++) { await new Promise((r) => setTimeout(r, 200)); const b = pos(); moved = Math.max(moved, ...b.map((v, k) => Math.abs((v ?? 0) - (a[k] ?? 0)))); }
    return { moved: Math.round(moved) };
  });
}

await main();
