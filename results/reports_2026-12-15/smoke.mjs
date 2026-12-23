// Loads the theta app's modules in jsdom (no browser) against a running theta-website and
// drives the pages: smoke tests for runtime errors and the main flows.
import { JSDOM } from 'jsdom';
const WEB = new URL('../../crates/theta-server/web/', import.meta.url).pathname;
const SERVER = 'http://localhost:8813/';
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

const which = process.argv[2] || 'report';
await import(WEB + 'app/js/main.js');
await sleep(500);

if (which === 'report') {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c', pot: 10, stack: 12, preset: 'simple', bets: { flop: ['50', ''], turn: ['', ''], river: ['', ''] }, cap: 1, oop: 'AA-TT,AK,AQ,KQs', ip: 'AA-99,AK,AQs,KQs,QJs', maxIterations: 60, threads: 2, accuracy: 3 }));
  localStorage.setItem('theta.report.settings', JSON.stringify({ flops: 'quick', standard: false, accuracy: 3, iterations: 40 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(500);
  $$('button').find((b) => b.textContent.startsWith('Flop report')).click();
  await sleep(800);
  const takes = () => $$('dialog p').map((p) => p.textContent).find((t) => t.startsWith('New report')) || '';
  console.log('takes before:', JSON.stringify(takes()));
  const runBtn = () => $$('dialog button').find((b) => /Run report|Add to queue/.test(b.textContent));
  runBtn().click();
  await until(() => runBtn().textContent === 'Add to queue', 10000);
  console.log('while running, button:', runBtn().textContent);
  const acc = $$('dialog input[type=number]')[0];
  acc.value = '2'; acc.dispatchEvent(new w.Event('input'));
  runBtn().click(); await sleep(400);
  acc.value = '2.5'; acc.dispatchEvent(new w.Event('input'));
  runBtn().click();
  await until(() => $$('dialog .rp-wait li').length >= 2, 10000);
  console.log('waiting:', $$('dialog .rp-wait li').map((l) => l.textContent).join(' / '));
  $$('dialog .rp-wait button').pop().click();
  await until(() => $$('dialog .rp-wait li').length === 1, 5000);
  console.log('after x:', $$('dialog .rp-wait li').length);
  $$('dialog button').find((b) => b.textContent === 'STOP').click();
  await until(() => runBtn().textContent === 'Run report' && $$('dialog .rp-wait li').length === 0, 240000);
  await until(() => /In short/.test(text('dialog .rp-results')), 20000);
  await sleep(2500);
  console.log('in short:', text('dialog .rp-short').slice(0, 700));
  console.log('takes after:', takes());
}
if (which === 'turn') {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: '9h8h4c', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', ''], turn: ['75', ''], river: ['75', ''] }, cap: 1, oop: 'AA,KK,99,88,44,AhKh,QhJh,T7s,65s', ip: 'AA,QQ,TT,AK,JTs,76s', maxIterations: 30, threads: 2, accuracy: 5 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(500);
  $$('button').find((b) => /^Solve/.test(b.textContent)).click();
  await until(() => $$('.act-btn').length > 0, 120000);
  $$('.act-btn')[0].click(); await sleep(1000);
  $$('.act-btn')[0].click(); await sleep(1500);
  console.log('at chance:', $$('h2').map((x) => x.textContent).join(' / '));
  $$('button').find((b) => b.textContent === 'Turn cards…').click();
  await until(() => $$('dialog .rp-tbl tbody tr').length > 0, 60000);
  console.log('groups:', $$('dialog .rp-tbl tbody tr').map((r) => r.textContent.replace(/\s+/g, ' ').slice(0, 70)).join(' | '));
  $$('dialog .rp-tbl tbody tr')[0].click(); await sleep(200);
  console.log('cards of first group:', $$('dialog .rp-tbl')[1]?.querySelectorAll('tbody tr').length);
}
if (which === 'preflop') {
  await go('#/preflop');
  await sleep(3000);
  console.log('memory line:', text('.pf-mem'), '|', $('.pf-mem')?.title);
}
console.log('ERRORS:', errors.length ? errors.join('\n') : 'none');
process.exit(0);
