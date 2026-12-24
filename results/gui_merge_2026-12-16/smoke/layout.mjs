// Layout check of the theta app in a real browser: headless Google Chrome driven over the DevTools protocol (no npm
// package; Node's own WebSocket). jsdom (run.mjs) has no layout, so what it cannot see is checked here, at the desktop
// app's window sizes (the owner, 2026-12-16):
//   - every range grid fits the window: the main grid of each view (and, in the range editor, the brush, the tool
//     tabs and each tab's panel; in the editor dialog its header and footer) is inside the window and inside every
//     box that clips it, with every pane scrolled to the top: nothing to scroll to see or edit a range;
//   - every other grid on the page is square, drawn at the size it shows (its canvas buffer square and of that size)
//     and never taller than what shows of the pane it is in;
//   - dialogs, with real mouse events: a click on the backdrop closes the range editor; a drag from its grid to
//     outside paints and keeps it open; then a click outside asks "Discard changes?", and Discard closes it;
//   - the document itself never scrolls (vertically or sideways);
//   - one light theme: with the system in dark mode (emulated) the page stays light, the root says `color-scheme:
//     only light`, no stylesheet rule depends on `prefers-color-scheme` or `data-theme`, and no theme switch exists.
//
//   node layout.mjs                      every view at 1280x720, 1280x800, 1440x900 and 1920x1080
//   node layout.mjs ranges preflop       only these views
//   LAYOUT_SIZES=1280x720,1440x900 node layout.mjs
//   LAYOUT_SHOTS=dir node layout.mjs     also a PNG of each view at each size (dir/<view>_<w>x<h>.png)
//
// Needs a running theta-website (SMOKE_SERVER, default http://127.0.0.1:8799/, started as run.mjs says) and Chrome
// (CHROME, default the macOS application). Prints one line per view and size: PASS / FAIL and what failed.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const SERVER = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');
const CHROME = process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const SIZES = (process.env.LAYOUT_SIZES || '1280x720,1280x800,1440x900,1920x1080').split(',').map((s) => s.split('x').map(Number));
const SHOTS = process.env.LAYOUT_SHOTS || '';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- the browser ----------

async function launch() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'theta-layout-'));
  const p = spawn(CHROME, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${dir}`, '--no-first-run', '--no-default-browser-check',
    '--disable-extensions', '--hide-scrollbars', '--force-color-profile=srgb', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const url = await new Promise((resolve, reject) => {
    let err = '';
    p.stderr.on('data', (d) => { err += d; const m = err.match(/DevTools listening on (ws:\/\/\S+)/); if (m) resolve(m[1]); });
    p.on('exit', () => reject(new Error(`Chrome exited: ${err.slice(-400)}`)));
    setTimeout(() => reject(new Error('Chrome did not start')), 20000);
  });
  const ws = new WebSocket(url);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const waiting = new Map();
  const listeners = [];
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    if (msg.id && waiting.has(msg.id)) { const { resolve, reject } = waiting.get(msg.id); waiting.delete(msg.id); if (msg.error) reject(new Error(msg.error.message)); else resolve(msg.result); }
    else for (const l of listeners) l(msg);
  };
  const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => { const n = ++id; waiting.set(n, { resolve, reject }); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
  const close = () => { try { ws.close(); } catch { /* gone */ } p.kill('SIGKILL'); setTimeout(() => fs.rmSync(dir, { recursive: true, force: true }), 500); };
  return { send, listeners, close };
}

async function newPage(b) {
  // A context of its own per view: fresh storage (a choice one view leaves, e.g. side by side, never reaches the next).
  const { browserContextId } = await b.send('Target.createBrowserContext', { disposeOnDetach: true });
  const { targetId } = await b.send('Target.createTarget', { url: 'about:blank', browserContextId });
  const { sessionId } = await b.send('Target.attachToTarget', { targetId, flatten: true });
  const send = (m, p) => b.send(m, p, sessionId);
  const errors = [];
  b.listeners.push((msg) => {
    if (msg.sessionId !== sessionId) return;
    if (msg.method === 'Runtime.exceptionThrown') errors.push(msg.params.exceptionDetails.exception?.description || msg.params.exceptionDetails.text);
    if (msg.method === 'Runtime.consoleAPICalled' && msg.params.type === 'error') errors.push(msg.params.args.map((a) => a.value ?? a.description).join(' '));
  });
  await send('Runtime.enable');
  await send('Page.enable');
  const evaluate = async (expr) => {
    const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true, userGesture: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  };
  const size = async (w, hgt) => { await send('Emulation.setDeviceMetricsOverride', { width: w, height: hgt, deviceScaleFactor: 1, mobile: false }); };
  const go = async (hash) => { await send('Page.navigate', { url: `${SERVER}app/${hash}` }); await sleep(300); await evaluate(`new Promise((r) => { const t = () => document.querySelector('.bar .nav a') ? r() : setTimeout(t, 50); t(); })`); await sleep(400); };
  const shot = async (file) => { const { data } = await send('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(file, Buffer.from(data, 'base64')); };
  return { send, evaluate, size, go, shot, errors, close: async () => { await b.send('Target.closeTarget', { targetId }); await b.send('Target.disposeBrowserContext', { browserContextId }).catch(() => {}); } };
}

// ---------- in the page ----------

// Helpers put into the page before each view: waiting, clicking by text, and the measures.
const PAGE_HELPERS = `
window.__t = {
  sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
  async until(fn, ms = 20000) { const end = Date.now() + ms; while (Date.now() < end) { try { const v = fn(); if (v) return v; } catch {} await this.sleep(100); } return null; },
  $: (s, r = document) => r.querySelector(s),
  $$: (s, r = document) => [...r.querySelectorAll(s)],
  button(re, root = document) { return [...root.querySelectorAll('button, a')].find((b) => (typeof re === 'string' ? b.textContent.trim().startsWith(re) : re.test(b.textContent.trim()))); },
  click(re, root) { const b = typeof re === 'object' && re && re.nodeType ? re : this.button(re, root); if (!b) throw new Error('no button ' + re); b.click(); return b; },
  key(k, o = {}) { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, ...o })); },
  input(el, v) { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); },
  top() { for (const e of document.querySelectorAll('*')) if (e.scrollTop) e.scrollTop = 0; window.scrollTo(0, 0); },
  clips(el) { const cs = getComputedStyle(el); return cs.overflowX !== 'visible' || cs.overflowY !== 'visible'; },
  // Fully visible without scrolling: inside the window and every box that clips it.
  inView(el) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) return { shown: false };
    const bad = [];
    if (r.top < -0.5 || r.left < -0.5 || r.bottom > innerHeight + 0.5 || r.right > innerWidth + 0.5) bad.push('window');
    for (let p = el.parentElement; p && p !== document.documentElement; p = p.parentElement) {
      if (!this.clips(p)) continue;
      const q = p.getBoundingClientRect();
      if (r.top < q.top - 0.5 || r.bottom > q.bottom + 0.5 || r.left < q.left - 0.5 || r.right > q.right + 0.5) { bad.push(p.className || p.tagName); break; }
    }
    return { shown: true, ok: !bad.length, bad: bad.join(','), top: Math.round(r.top), bottom: Math.round(r.bottom), w: Math.round(r.width), h: Math.round(r.height) };
  },
  // The height that shows of the nearest scrolling box (or the window).
  room(el) {
    for (let p = el.parentElement; p && p !== document.documentElement; p = p.parentElement) {
      const o = getComputedStyle(p).overflowY;
      if (o === 'auto' || o === 'scroll') return Math.min(p.clientHeight, innerHeight);
    }
    return innerHeight;
  },
  measure(main) {
    this.top();
    const out = { checks: [] };
    const check = (label, ok, detail) => out.checks.push({ label, ok: !!ok, detail });
    const se = document.scrollingElement;
    check('the document does not scroll', se.scrollHeight <= innerHeight + 1 && se.scrollWidth <= innerWidth + 1, se.scrollWidth + 'x' + se.scrollHeight);
    for (const [label, sel, all] of main) {
      const els = this.$$(sel).filter((e) => e.getBoundingClientRect().width > 0);
      if (!els.length) { check(label + ': on the page', false, sel); continue; }
      for (const e of all ? els : els.slice(0, 1)) { const v = this.inView(e); check(label + ' in view', v.ok, JSON.stringify(v)); }
    }
    const grids = this.$$('canvas.rv-canvas, .re-grid canvas').filter((e) => e.getBoundingClientRect().width > 0);
    out.grids = grids.map((g) => { const r = g.getBoundingClientRect(); const wrap = g.parentElement.getBoundingClientRect(); return { w: Math.round(r.width), h: Math.round(r.height), top: Math.round(r.top), room: this.room(g), bw: g.width, bh: g.height, wrapH: Math.round(wrap.height) }; });
    grids.forEach((g, i) => {
      const x = out.grids[i];
      const dpr = devicePixelRatio || 1;
      check('grid ' + i + ' square', Math.abs(x.w - x.h) <= 1, x.w + 'x' + x.h);
      // What is drawn matches what shows: a square buffer of the shown size, not cut by its box.
      check('grid ' + i + ' drawn at its shown size', x.bw === x.bh && Math.abs(x.bw / dpr - x.w) <= 2 && x.h <= x.wrapH + 1, 'buffer ' + x.bw + 'x' + x.bh + ', shown ' + x.w + 'x' + x.h + ', box ' + x.wrapH);
      check('grid ' + i + ' no taller than what shows', x.h <= x.room, x.h + ' of ' + x.room);
      check('grid ' + i + ' cells readable (>= 15 px)', (x.w - 12) / 13 >= 15, ((x.w - 12) / 13).toFixed(1));
    });
    return out;
  },
};`;

// ---------- the views ----------
// Each: setup(page) puts the app in the state; main: [label, selector, all?] that must be in view; tabs: the editor's tool
// tabs are each opened and their panel checked.
const FORM = { bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 200, threads: 2, accuracy: 0.5 };
const EDITOR_MAIN = (pre) => [['editor grid', `${pre} .re-grid canvas`], ['undo / redo / clear', `${pre} .re .rv-head .rv-tools`], ['brush', `${pre} .re-brush`], ['tool tabs', `${pre} .re-tabs`]];
const preflopSolve = async (p) => {
  await p.go('#/preflop');
  await p.evaluate(`(async () => { const t = __t; await t.until(() => t.button('Solve')); t.click('Final table', t.$('.presets')); await t.sleep(300); t.click('Solve'); if (!await t.until(() => t.$$('.act-btn').length > 0, 120000)) throw new Error('preflop solve: no actions'); await t.sleep(800); })()`);
};
const postflopSolve = async (p) => {
  await p.go('#/');
  await p.evaluate(`localStorage.setItem('theta.postflop.form', ${JSON.stringify(JSON.stringify(FORM))}); localStorage.setItem('theta.postflop.handle', 'null'); 1`);
  await p.go('#/postflop');
  await p.evaluate(`(async () => { const t = __t; await t.until(() => /Tree ≈/.test(t.$('.solve-bar')?.textContent || ''), 20000); t.click(/^Solve/); if (!await t.until(() => t.$$('.act-btn').length > 0, 120000)) throw new Error('postflop solve: no actions'); await t.sleep(800); })()`);
};
// The quick tournament form (Quick MTT) filled from a GTOW ICM spot file, then solved (MTT ICM over the field).
const quickSolve = async (p) => {
  const { formFromSpotFile } = await import(new URL('../../../crates/theta-server/web/app/js/tourney.js', import.meta.url).href);
  const spot = JSON.parse(fs.readFileSync(new URL('../../../fixtures/gtow/icm/a1_ladder_24.json', import.meta.url), 'utf8'));
  const form = formFromSpotFile(spot);
  await p.go('#/');
  await p.evaluate(`localStorage.setItem('theta.preflop.kind', '"quick"'); localStorage.setItem('theta.preflop.qForm', ${JSON.stringify(JSON.stringify(form))}); 1`);
  await p.go('#/preflop');
  await p.evaluate(`(async () => { const t = __t; if (!await t.until(() => t.$('.qt-banner'), 20000)) throw new Error('no quick form'); t.click('Solve'); if (!await t.until(() => t.$$('.act-btn').length > 0, 120000)) throw new Error('quick solve: no actions'); await t.sleep(800); })()`);
};
const sideBySide = (p) => p.evaluate(`(async () => { const t = __t; const b = t.$$('.center .rv-tools button').find((x) => x.textContent === 'Side by side'); if (!b) throw new Error('no Side by side'); if (b.getAttribute('aria-pressed') !== 'true') b.click(); await t.sleep(800); })()`);

const VIEWS = {
  ranges: {
    what: 'Ranges page (range editor)',
    setup: (p) => p.go('#/ranges'),
    main: EDITOR_MAIN('.page'),
    tabs: '.page',
  },
  'editor-dialog': {
    what: 'range editor dialog (every range input: Postflop ranges, Preflop lock "Edit a range", node menu Edit range, Tools)',
    setup: async (p) => { await p.go('#/'); await p.evaluate(`import('./js/editor.js').then((m) => { m.openRangeEditor({ title: 'Edit range', initial: null }); return new Promise((r) => setTimeout(r, 600)); })`); },
    main: [...EDITOR_MAIN('.dlg'), ['dialog header', '.dlg header'], ['Use this range', '.dlg footer .primary']],
    tabs: '.dlg',
  },
  'editor-dialog-ev': {
    what: 'range editor dialog with EVs (Preflop "Edit a range" of an action)',
    setup: async (p) => { await p.go('#/'); await p.evaluate(`import('./js/editor.js').then((m) => { m.openRangeEditor({ title: 'Edit range', initial: null, ev: Array.from({ length: 169 }, (_, k) => (k % 7) - 3), unit: { symbol: 'bb', factor: 1 } }); return new Promise((r) => setTimeout(r, 600)); })`); },
    main: [...EDITOR_MAIN('.dlg'), ['dialog header', '.dlg header'], ['Use this range', '.dlg footer .primary']],
    tabs: '.dlg',
  },
  preflop: {
    what: 'Preflop strategy grid after a final-table solve',
    setup: preflopSolve,
    main: [['strategy grid', '.center .rv-canvas'], ['actions', '.center .act-btn', true], ['line', '.line']],
  },
  'preflop-quick': {
    what: 'Preflop, Quick MTT form (a1_ladder_24: 24 left, MTT ICM) after its solve',
    setup: quickSolve,
    main: [['players left / paid', '.qt-banner'], ['strategy grid', '.center .rv-canvas'], ['actions', '.center .act-btn', true]],
  },
  'preflop-sbs': {
    what: 'Preflop side by side (strategy and another player\'s range)',
    setup: async (p) => { await preflopSolve(p); await sideBySide(p); },
    main: [['both grids', '.center .rv-canvas', true], ['actions', '.center .act-btn', true]],
  },
  'preflop-lock-editor': {
    what: 'Preflop node lock "Edit a range" (the editor dialog with EVs over a solve)',
    setup: async (p) => { await preflopSolve(p); await p.evaluate(`(async () => { const t = __t; const b = t.button('Edit a range'); if (!b) throw new Error('no Edit a range'); b.click(); const d = await t.until(() => t.$('dialog[open]'), 5000); const pick = [...d.querySelectorAll('footer button, .dlg-body button')].find((x) => !/Cancel/.test(x.textContent)); if (!pick) throw new Error('no action to pick'); pick.click(); if (!await t.until(() => t.$('.dlg .re-grid'), 5000)) throw new Error('no editor'); await t.sleep(600); })()`); },
    main: [...EDITOR_MAIN('.dlg'), ['dialog header', '.dlg header'], ['dialog footer', '.dlg footer .primary']],
    tabs: '.dlg',
  },
  postflop: {
    what: 'Postflop strategy grid after a river solve',
    setup: postflopSolve,
    main: [['strategy grid', '.center .rv-canvas'], ['actions', '.center .act-btn', true], ['line', '.line']],
  },
  'postflop-sbs': {
    what: 'Postflop side by side',
    setup: async (p) => { await postflopSolve(p); await sideBySide(p); },
    main: [['both grids', '.center .rv-canvas', true], ['actions', '.center .act-btn', true]],
  },
  'postflop-range-editor': {
    what: 'Postflop builder: Edit on the OOP range (the editor dialog)',
    setup: async (p) => { await p.go('#/'); await p.evaluate(`localStorage.setItem('theta.postflop.form', ${JSON.stringify(JSON.stringify(FORM))}); localStorage.setItem('theta.postflop.handle', 'null'); 1`); await p.go('#/postflop'); await p.evaluate(`(async () => { const t = __t; await t.sleep(800); const c = t.$('.rin canvas'); if (!c) throw new Error('no range input'); c.click(); await t.until(() => t.$('.dlg .re-grid'), 5000); await t.sleep(600); })()`); },
    main: [...EDITOR_MAIN('.dlg'), ['dialog header', '.dlg header'], ['dialog footer', '.dlg footer .primary']],
    tabs: '.dlg',
  },
  'tools-equity': {
    what: 'Tools, range equity (two compact range grids)',
    setup: async (p) => { await p.go('#/tools?tool=equity'); await p.evaluate(`(async () => { const t = __t; await t.until(() => t.$$('.rv-canvas').length >= 2, 10000); await t.sleep(600); })()`); },
    main: [['range grids', '.rv-canvas', true]],
  },
  'play-review': {
    what: 'Play vs theta, Review: theta\'s strategy grid for your decision (compact, side panel)',
    setup: async (p) => {
      await p.go('#/play');
      await p.evaluate(`(async () => { const t = __t; await t.until(() => t.$('.play-setup'), 20000); t.$$('.play-setup .seg button').find((b) => b.textContent === '1 s')?.click(); t.click(/^Start$/); await t.until(() => t.$('.play-board'), 90000);
        for (let i = 0; i < 60; i++) { await t.until(() => !t.$('.play-thinking'), 30000); if (t.$$('.play-actions button').some((b) => b.textContent.startsWith('Next hand'))) break; const b = t.$$('.play-actions button').find((x) => /^(Check|Call)/.test(x.textContent)); (b || t.$$('.play-actions button')[0])?.click(); await t.sleep(400); }
        t.$$('.play-side .seg button').find((b) => b.textContent === 'Review')?.click();
        if (!await t.until(() => t.$('.play-side .rv-canvas'), 20000)) throw new Error('no review grid'); await t.sleep(600); })()`);
    },
    main: [['review grid', '.play-side .rv-canvas']],
  },
  'import-nash': {
    what: 'Import, Quick analyze: the Nash range grid of a hand (side panel); run.mjs puts my_hands.txt in the theta folder',
    setup: async (p) => {
      await p.go('#/import');
      await p.evaluate(`(async () => { const t = __t; const info = await (await fetch('../api/fs/info')).json(); const hh = await (await fetch('../api/fs/download?path=' + encodeURIComponent(info.workspace + '/my_hands.txt'))).text();
        t.input(await t.until(() => t.$('textarea[aria-label="Pasted hand histories"]')), hh); t.click('Import the pasted text');
        await t.until(() => t.$$('.im-hand').length > 0, 30000);
        t.key('a', { altKey: true }); const qa = await t.until(() => t.$('dialog[open]'), 5000);
        t.input(qa.querySelector('input[aria-label="Max effective BB"]'), 25); t.click(/^Analyze$/, qa.querySelector('footer'));
        await t.until(() => !t.$('dialog[open]'), 60000); await t.sleep(500);
        const res = t.$('.im-filters select[aria-label="Result"]'); res.value = 'flagged'; res.dispatchEvent(new Event('change', { bubbles: true })); await t.sleep(300);
        t.$$('.im-hand')[0]?.click();
        if (!await t.until(() => t.$('.pane-r .rv-canvas'), 30000)) throw new Error('no Nash grid'); await t.sleep(600); })()`);
    },
    main: [['Nash grid', '.pane-r .rv-canvas']],
  },
};

// ---------- run ----------

const names = process.argv.slice(2).length ? process.argv.slice(2) : Object.keys(VIEWS);
const b = await launch();
let failures = 0;
let lines = 0;
const theme = { checks: [] };
try {
  for (const name of names) {
    const v = VIEWS[name];
    if (!v) { console.log(`no view ${name}`); failures++; continue; }
    const p = await newPage(b);
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: `${PAGE_HELPERS}` });
    await p.size(SIZES[0][0], SIZES[0][1]);
    try { await v.setup(p); } catch (e) { console.log(`FAIL ${name.padEnd(22)} setup: ${e.message.split('\n')[0]}`); failures++; await p.close(); continue; }
    for (const [w, hgt] of SIZES) {
      await p.size(w, hgt);
      await sleep(700);
      let r;
      try { r = await p.evaluate(`__t.measure(${JSON.stringify(v.main)})`); } catch (e) { r = { checks: [{ label: 'measure', ok: false, detail: e.message }] }; }
      if (v.tabs) {
        // Every tool tab of the editor: its panel shows whole beside the grid.
        const tabs = await p.evaluate(`(async () => { const t = __t; const out = []; const seg = t.$('${v.tabs} .re-tabs'); if (!seg) return [{ label: 'tool tabs', ok: false }]; const first = seg.querySelector('[aria-checked="true"]'); for (const b of seg.querySelectorAll('button')) { b.click(); await t.sleep(250); t.top(); const panel = t.$$('${v.tabs} .re-panel').find((x) => !x.hidden); const v = panel ? t.inView(panel) : { ok: false }; out.push({ label: 'tab ' + b.textContent + ': panel in view', ok: !!v.ok, detail: JSON.stringify(v) }); } first?.click(); await t.sleep(200); return out; })()`);
        r.checks.push(...tabs);
      }
      if (SHOTS) { fs.mkdirSync(SHOTS, { recursive: true }); await p.evaluate('__t.top(), 1'); await p.shot(path.join(SHOTS, `${name}_${w}x${hgt}.png`)); }
      const bad = r.checks.filter((c) => !c.ok);
      if (p.errors.length) bad.push({ label: 'runtime errors', detail: p.errors.slice(0, 3).join(' | ') });
      lines++;
      if (bad.length) failures++;
      const g = (r.grids || []).map((x) => `${x.w}`).join('/');
      console.log(`${bad.length ? 'FAIL' : 'PASS'} ${name.padEnd(22)} ${`${w}x${hgt}`.padEnd(10)} ${r.checks.length - bad.length}/${r.checks.length} checks, grids ${g || '-'} px`);
      for (const c of bad) console.log(`     x ${c.label}${c.detail ? `: ${String(c.detail).slice(0, 220)}` : ''}`);
    }
    await p.close();
  }

  // A click outside a dialog, with real mouse events (2026-12-17): it closes the dialog; a drag that starts on the
  // range grid and ends outside paints and keeps it open; then a click outside asks "Discard changes?".
  {
    const p = await newPage(b);
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: PAGE_HELPERS });
    await p.size(1280, 800);
    await p.go('#/');
    const mouse = async (type, x, y) => p.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
    const clickAt = async (x, y) => { await mouse('mousePressed', x, y); await mouse('mouseReleased', x, y); await sleep(250); };
    const open = () => p.evaluate(`import('./js/editor.js').then((m) => { window.__res = 'open'; m.openRangeEditor({ title: 'Edit range', initial: null }).then((r) => { window.__res = r; }); return new Promise((r) => setTimeout(r, 600)); })`);
    const state = () => p.evaluate(`({ open: [...document.querySelectorAll('dialog[open]')].map((d) => d.querySelector('header h2')?.textContent), res: window.__res, stats: document.querySelector('dialog[open] .rv-stats')?.textContent })`);
    const checks = [];
    const chk = (label, ok, detail) => checks.push({ label, ok: !!ok, detail });
    await open();
    await clickAt(30, 400);
    let s = await state();
    chk('a click on the backdrop closes the untouched editor', !s.open.length && s.res === null, JSON.stringify(s));
    await open();
    const g = await p.evaluate(`(() => { const r = document.querySelector('dialog[open] .re-grid canvas').getBoundingClientRect(); return { x: r.left + 10, y: r.top + 10 }; })()`);
    await mouse('mousePressed', g.x, g.y);
    await mouse('mouseMoved', g.x + 30, g.y + 2);
    await mouse('mouseMoved', 30, 400);
    await mouse('mouseReleased', 30, 400);
    await sleep(300);
    s = await state();
    chk('a drag from the grid to outside paints and keeps the editor open', s.open.includes('Edit range') && /[1-9]/.test(s.stats || ''), JSON.stringify(s));
    await clickAt(30, 400);
    s = await state();
    chk('then a click outside asks Discard changes?', s.open.includes('Discard changes?') && s.res === 'open', JSON.stringify(s));
    await p.evaluate(`[...document.querySelectorAll('dialog[open] footer button')].find((b) => b.textContent === 'Discard changes').click(), 1`);
    await sleep(300);
    s = await state();
    chk('Discard changes closes it', !s.open.length && s.res === null, JSON.stringify(s));
    if (p.errors.length) chk('runtime errors', false, p.errors.slice(0, 3).join(' | '));
    const bad = checks.filter((c) => !c.ok);
    if (bad.length) failures++;
    lines++;
    console.log(`${bad.length ? 'FAIL' : 'PASS'} ${'dialogs'.padEnd(22)} ${'1280x800'.padEnd(10)} ${checks.length - bad.length}/${checks.length} checks (real mouse)`);
    for (const c of bad) console.log(`     x ${c.label}${c.detail ? `: ${String(c.detail).slice(0, 220)}` : ''}`);
    await p.close();
  }

  // One light theme, with the system in dark mode.
  const p = await newPage(b);
  await p.send('Page.addScriptToEvaluateOnNewDocument', { source: PAGE_HELPERS });
  await p.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
  await p.size(1280, 800);
  await p.go('#/ranges');
  const t = await p.evaluate(`(async () => {
    const rules = [];
    let unreadable = 0;
    for (const s of document.styleSheets) { let list; try { list = s.cssRules; } catch { unreadable++; continue; } const walk = (rs) => { for (const r of rs) { const tx = r.cssText; if (/prefers-color-scheme|data-theme/.test(tx)) rules.push(tx.slice(0, 80)); if (r.cssRules) walk(r.cssRules); } }; walk(list); }
    const bg = getComputedStyle(document.body).backgroundColor;
    const before = document.documentElement.outerHTML.length;
    __t.key('t');
    await __t.sleep(200);
    return { rules, unreadable, bg, scheme: getComputedStyle(document.documentElement).colorScheme, meta: document.querySelector('meta[name="color-scheme"]')?.content, dataTheme: document.documentElement.dataset.theme ?? null, switches: __t.$$('[aria-label="Theme"], [title^="Theme"]').length, stored: localStorage.getItem('pie.pref.theme'), dark: matchMedia('(prefers-color-scheme: dark)').matches };
  })()`);
  const chk = (label, ok, detail) => theme.checks.push({ label, ok: !!ok, detail });
  chk('the system is in dark mode (emulated)', t.dark);
  chk('no stylesheet rule on prefers-color-scheme or data-theme', !t.rules.length && !t.unreadable, t.rules.join(' | '));
  chk('the page stays light', t.bg === 'rgb(246, 246, 244)', t.bg);
  chk('color-scheme only light', /only/.test(t.scheme) && /light/.test(t.scheme) && !/dark/.test(t.scheme) && t.meta === 'only light', `${t.scheme} / meta ${t.meta}`);
  chk('no theme switch, T does nothing', !t.switches && t.dataTheme === null && t.stored === null, `${t.switches} ${t.dataTheme} ${t.stored}`);
  // A theme stored by an older version is forgotten and does not change the page.
  await p.evaluate(`localStorage.setItem('pie.pref.theme', '"dark"'), 1`);
  await p.send('Page.reload');
  await sleep(300);
  await p.evaluate(`new Promise((r) => { const t = () => document.querySelector('.bar .nav a') ? r() : setTimeout(t, 50); t(); })`);
  const s = await p.evaluate(`({ bg: getComputedStyle(document.body).backgroundColor, stored: localStorage.getItem('pie.pref.theme'), dataTheme: document.documentElement.dataset.theme ?? null })`);
  chk('a stored dark theme is ignored and forgotten', s.bg === 'rgb(246, 246, 244)' && s.stored === null && s.dataTheme === null, JSON.stringify(s));
  if (SHOTS) await p.shot(path.join(SHOTS, 'theme_dark_system_1280x800.png'));
  if (p.errors.length) chk('runtime errors', false, p.errors.slice(0, 3).join(' | '));
  const bad = theme.checks.filter((c) => !c.ok);
  if (bad.length) failures++;
  lines++;
  console.log(`${bad.length ? 'FAIL' : 'PASS'} ${'theme'.padEnd(22)} ${'1280x800'.padEnd(10)} ${theme.checks.length - bad.length}/${theme.checks.length} checks (system dark)`);
  for (const c of bad) console.log(`     x ${c.label}${c.detail ? `: ${String(c.detail).slice(0, 220)}` : ''}`);
  await p.close();
} finally {
  b.close();
}
console.log(failures ? `${failures} of ${lines} view/size lines failed` : `all ${lines} view/size lines passed`);
process.exit(failures ? 1 : 0);
