// Play vs theta GUI smoke test: loads the theta app's modules in jsdom (no browser) against a
// running theta-website (port 8797) and plays three hands through the Play tab, then opens the
// review, session and history panels. Harness from results/gui_2026-12-14/smoke.mjs.
// Run: node smoke_play.mjs, with jsdom installed next to it (npm install jsdom@24).
import { JSDOM } from 'jsdom';
const WEB = new URL('../../crates/theta-server/web/', import.meta.url).pathname;
const SERVER = 'http://localhost:8797/';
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
w.HTMLCanvasElement.prototype.getContext = () => new Proxy({}, {
  get: (t, p) => (typeof p === 'string' && /^(set|begin|move|line|fill|stroke|measure|clear|save|restore|scale|translate|arc|rect|close|clip)/.test(p) ? () => ({ width: 10 }) : t[p]),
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

localStorage.clear();
await import(WEB + 'app/js/main.js');
await sleep(500);
console.log('nav:', $$('.nav a').map((a) => a.textContent).join(','));
await go('#/play');
await until(() => $('.play-setup'));
console.log('setup:', text('.play-setup h1'), '| ante choices:', $$('.play-setup .seg button').slice(0, 4).map((b) => b.textContent).join(','));
$('.play-setup input[type=number]').value = 30;
$$('.play-setup .seg button').find((b) => b.textContent === 'Live (BB ante)').click();
$$('.play-setup .seg button').find((b) => b.textContent === '1 s').click();
$$('button').find((b) => b.textContent.trim() === 'Start').click();
await until(() => $('.play-board'), 60000);
console.log('table:', text('.play-middle'));
let hands = 0;
for (let step = 0; step < 120 && hands < 3; step++) {
  await until(() => !$('.play-thinking'), 30000);
  const next = $$('.play-actions button').find((b) => b.textContent.startsWith('Next hand'));
  if (next) {
    hands++;
    console.log(`hand ${hands}:`, text('.play-status'));
    await sleep(1500);
    console.log('  review:', text('.play-decisions').slice(0, 140), '| action rows:', $$('.play-act').length, '| grid:', !!$('.play-side canvas'));
    next.click();
    await sleep(300);
    continue;
  }
  const b = step % 4 === 1 ? $$('.play-presets button')[0] : $$('.play-actions button').find((x) => /^(Check|Call)/.test(x.textContent));
  (b || $$('.play-actions button')[0])?.click();
  await sleep(300);
}
$$('.play-side .seg button').find((b) => b.textContent === 'Session').click();
await sleep(500);
console.log('session:', text('.play-side .kv').slice(0, 220));
$$('.play-side .seg button').find((b) => b.textContent === 'History').click();
await sleep(1000);
console.log('history:', ($('.play-hh')?.textContent || '').split('\n').slice(0, 3).join(' / '));
// Tournament: a new match from the setup form (HU hyper, levels by hands), pause, resume.
$$('.play-side .seg button').find((b) => b.textContent === 'Session').click();
await sleep(400);
$$('button').find((b) => b.textContent.trim() === 'New session').click();
await until(() => $('.play-setup'), 20000);
$$('.play-setup .seg button').find((b) => b.textContent === 'Tournament').click();
$$('.play-setup .seg button').find((b) => b.textContent === 'HU hyper').click();
$$('.play-setup .seg button').find((b) => b.textContent === 'Hands').click();
$$('.play-setup input[type=number]').find((x) => x.getAttribute('aria-label') === 'Hands per level').value = 2;
console.log('levels table rows:', $$('.play-lv tbody tr').length);
$$('button').find((b) => b.textContent.trim() === 'Start').click();
await until(() => $('.play-tbar'), 60000);
console.log('tournament bar:', text('.play-tbar'));
$$('.play-tbar button').find((b) => b.textContent.startsWith('Pause')).click();
await until(() => /paused/.test(text('.play-tbar')), 20000);
console.log('paused:', text('.play-tbar'), '|', text('.play-actions').slice(0, 60));
$$('.play-actions button').find((b) => b.textContent.startsWith('Resume')).click();
await until(() => !/paused/.test(text('.play-tbar')), 20000);
let th = 0;
for (let step = 0; step < 120 && th < 3; step++) {
  await until(() => !$('.play-thinking'), 30000);
  if ($('.play-over')) { console.log('match over:', text('.play-over')); break; }
  const next = $$('.play-actions button').find((b) => b.textContent.startsWith('Next hand'));
  if (next) { th++; console.log(`tournament hand ${th}:`, text('.play-status'), '|', text('.play-tbar')); next.click(); await sleep(300); continue; }
  const b = $$('.play-actions button').find((x) => /^(Check|Call)/.test(x.textContent));
  (b || $$('.play-actions button')[0])?.click();
  await sleep(300);
}
$$('.play-side .seg button').find((b) => b.textContent === 'Session').click();
await sleep(800);
console.log('by level:', $$('.play-side .play-lv tbody tr').map((r) => r.textContent.replace(/\s+/g, ' ')).slice(0, 4).join(' | '));
console.log('errors:', errors.length ? errors : 'none');
process.exit(0);
