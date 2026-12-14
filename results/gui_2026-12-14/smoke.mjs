// Loads the theta app's modules in jsdom (no browser) against a running theta-server and
// drives the pages: smoke tests for runtime errors and the main flows.
import { JSDOM } from 'jsdom';
const WEB = '/Users/kkhuong/Code/theta/crates/theta-server/web/';
const SERVER = 'http://localhost:8799/';
const realFetch = globalThis.fetch;
const dom = new JSDOM('<!doctype html><html><head></head><body></body></html>', { url: SERVER + 'app/', pretendToBeVisual: true });
const w = dom.window;
const errors = [];
w.addEventListener('error', (e) => errors.push(e.message));
for (const k of ['window', 'document', 'navigator', 'location', 'Node', 'HTMLElement', 'Event', 'CustomEvent', 'KeyboardEvent', 'MouseEvent', 'getComputedStyle', 'localStorage', 'sessionStorage', 'requestAnimationFrame', 'HTMLCanvasElement']) {
  try { globalThis[k] = w[k]; } catch { Object.defineProperty(globalThis, k, { value: w[k], configurable: true }); }
}
globalThis.ResizeObserver = class { constructor(fn) { this.fn = fn; } observe() { setTimeout(() => this.fn([]), 0); } disconnect() {} };
Object.defineProperty(w.HTMLElement.prototype, 'clientWidth', { get() { return 520; } });
w.HTMLElement.prototype.setPointerCapture = () => {};
w.HTMLElement.prototype.getBoundingClientRect = function () { return { left: 0, top: 0, width: 520, height: 520, right: 520, bottom: 520 }; };
const ctxCalls = { fillRect: 0, fillText: 0 };
w.HTMLCanvasElement.prototype.getContext = () => new Proxy({}, {
  get: (t, p) => (p in ctxCalls ? () => { ctxCalls[p]++; } : typeof p === 'string' && /^(set|begin|move|line|fill|stroke|measure)/.test(p) ? () => ({ width: 10 }) : t[p]),
  set: (t, p, v) => { t[p] = v; return true; },
});
w.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
w.HTMLDialogElement.prototype.close = function () { this.open = false; };
w.matchMedia = () => ({ matches: false, addEventListener() {} });
globalThis.matchMedia = w.matchMedia;
globalThis.fetch = (url, init) => {
  let u = typeof url === 'string' ? url : url.href;
  if (u.startsWith('file://')) u = SERVER + u.slice(('file://' + WEB).length);
  return realFetch(u, init);
};
w.fetch = globalThis.fetch;
process.on('unhandledRejection', (e) => errors.push('unhandled: ' + (e?.stack || e)));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const text = (s) => ($(s)?.textContent || '').replace(/\s+/g, ' ').trim();
const go = async (hash) => { location.hash = hash; await sleep(50); w.dispatchEvent(new w.HashChangeEvent('hashchange')); await sleep(400); };
async function until(fn, ms = 20000) { const t = Date.now(); while (Date.now() - t < ms) { const v = fn(); if (v) return v; await sleep(100); } return null; }

const which = process.argv[2] || 'all';
await import(WEB + 'app/js/main.js');
await sleep(500);
console.log('home:', text('.home h1'), '| nav:', $$('.nav a').map((a) => a.textContent).join(','));

if (which === 'all' || which === 'ranges') {
  await go('#/ranges?range=' + encodeURIComponent('22+,A2s+,KTs+,AsKd:0.5'));
  await until(() => /combos/.test(text('.rv-stats')) && !/^0 combos/.test(text('.rv-stats')));
  console.log('ranges stats:', text('.rv-stats'), '| text:', $('textarea').value.slice(0, 80));
  $$('.brush .seg button').find((b) => b.textContent === '50%').click();
  $$('.rules .preset').find((b) => b.textContent === 'Suited connectors').click();
  await sleep(600);
  console.log('after SC 50%:', text('.rv-stats'), '|', $('textarea').value.slice(0, 120));
  $$('button').find((b) => b.textContent === 'Undo').click(); await sleep(500);
  console.log('after undo:', text('.rv-stats'));
  $$('.suits button').find((b) => b.textContent.includes('no') && b.textContent.includes('♥')).click(); await sleep(500);
  console.log('no hearts:', text('.rv-stats'), '|', $('textarea').value.slice(0, 160));
  const slider = $('input[type=range]'); slider.value = 10; slider.dispatchEvent(new w.Event('input')); await sleep(900);
  console.log('top 10%:', text('.rv-stats'));
}

if (which === 'all' || which === 'preflop') {
  await go('#/preflop');
  const btn = await until(() => $$('button').find((b) => b.textContent.startsWith('Solve')));
  $$('.preset').find((b) => b.textContent === 'Final table')?.click(); await sleep(100);
  btn.click();
  const ok = await until(() => $$('.act-btn').length > 0, 60000);
  console.log('pre err:', text('.solve-bar .err'));
  console.log('preflop actions:', $$('.act-btn').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '));
  console.log('line:', text('.line'));
  console.log('legend:', $$('.rv-act').map((r) => r.textContent.replace(/\s+/g, ' ')).slice(0, 4).join(' / '));
  if (ok) {
    $$('.act-btn')[$$('.act-btn').length - 1].click();
    await sleep(1500);
    console.log('after fold line:', text('.line'));
    console.log('side ranges:', $$('.ranges-row .rv-title').map((x) => x.textContent).join(','));
    $$('button').find((b) => b.textContent.startsWith('Set a frequency'))?.click();
    await sleep(300);
    const dlg = $('dialog');
    dlg.querySelector('input[type=number]').value = '20';
    [...dlg.querySelectorAll('footer button')].find((b) => b.textContent.startsWith('Lock'))?.click();
    const locked = await until(() => /lock/.test(text('.pane-r .tbl thead')), 30000);
    console.log('pre lock:', locked ? 'ok' : 'NO', '| acts:', $$('.act-btn').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '), '| ev table:', ($$('.pane-r .tbl')[1]?.textContent || $$('.pane-r .tbl')[0]?.textContent || '').replace(/\s+/g, ' ').slice(0, 200));
    console.log('line after lock:', text('.line'));
  }
}

if (which === 'all' || which === 'postflop') {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 200, threads: 2, accuracy: 0.5 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(1500);
  console.log('postflop mem:', text('.solve-bar .small'));
  const btn = $$('button').find((b) => b.textContent.startsWith('Solve'));
  btn.click();
  const ok = await until(() => $$('.act-btn').length > 0, 60000);
  console.log('pf err:', text('.solve-bar .err'));
  console.log('pf actions:', $$('.act-btn').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '));
  console.log('pf table rows:', $$('.tbl tbody tr').length, '| side:', text('.pane-r .kv'));
  if (ok) {
    $$('.act-btn')[0].click(); await sleep(1500);
    console.log('pf line:', text('.line'), '| acts:', $$('.act-btn').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '));
    document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
    await sleep(1200);
    $$('button').find((b) => b.textContent.startsWith('Lock as is'))?.click();
    await until(() => /Before/.test(text('.pane-r')), 30000);
    console.log('lock compare:', $$('.pane-r .tbl').map((t) => t.textContent.replace(/\s+/g, ' ').slice(0, 300)).join(' || '));
  }
}
if (which === 'cash') {
  localStorage.setItem('theta.preflop.kind', JSON.stringify('cash'));
  localStorage.setItem('theta.preflop.cForm', JSON.stringify({ players: 2, stacks: [300, 300] }));
  await go('#/preflop');
  await sleep(300);
  $$('button').find((b) => b.textContent.startsWith('Solve')).click();
  const ok = await until(() => $$('.act-btn').length > 0, 90000);
  console.log('cash err:', text('.solve-bar .err'), '| acts:', $$('.act-btn').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '));
  // follow the open raise, then look for the flop button at BB
  const raise = $$('.act-btn').find((b) => /Raise/.test(b.textContent));
  raise?.click(); await sleep(1500);
  console.log('line:', text('.line'), '| buttons:', $$('.acts button').map((b) => b.textContent.replace(/\s+/g, ' ')).join(' | '));
  const flop = $$('.acts button').find((b) => b.textContent.startsWith('Flop after'));
  if (flop) {
    flop.click(); await sleep(1500);
    console.log('postflop form after handoff:', JSON.stringify(JSON.parse(localStorage.getItem('theta.postflop.form'))).slice(0, 300));
  }
}
if (which === 'turn') {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c5s', pot: 10, stack: 20, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2, oop: 'AA-99,AKs-ATs', ip: 'QQ-88,AQs-ATs', maxIterations: 100, threads: 2, accuracy: 1 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(800);
  $$('button').find((b) => b.textContent.startsWith('Solve')).click();
  await until(() => $$('.act-btn').length > 0, 60000);
  const check = () => $$('.act-btn').find((b) => b.textContent.startsWith('Check'));
  check().click(); await until(() => /IP/.test(text('.line .current')), 10000);
  check().click(); await until(() => /next card/.test(text('.line')), 10000);
  console.log('chance line:', text('.line'), '| enabled cards:', $$('.deck button:not([disabled])').length);
  $$('.center .deck button:not([disabled])')[0].click();
  await until(() => $$('.act-btn').length > 0, 10000);
  console.log('river line:', text('.line'));
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  await sleep(1500);
  console.log('after → :', text('.line'));
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Backspace', bubbles: true }));
  await sleep(1000);
  console.log('after ⌫ :', text('.line'));
}
console.log('canvas calls', JSON.stringify(ctxCalls));
console.log('ERRORS:', errors.length ? errors.join('\n') : 'none');
process.exit(0);
