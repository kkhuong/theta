// Loads the theta app's modules in jsdom (no browser) against a running theta-website and
// drives the pages: smoke tests for runtime errors and the main flows.
import { JSDOM } from 'jsdom';
const WEB = new URL('../../crates/theta-server/web/', import.meta.url).pathname;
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
if (which === 'exploit') {
  // The exploit tools (js/exploit.js): best response and WHY views, lock chips with undo / redo,
  // lock without solving and the older-solve banner, Re-solve, trust the read with a sweep.
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Ks9d5c2h2d', pot: 20, stack: 40, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50,100', '100'] }, cap: 2, oop: 'AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s', ip: 'AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s', maxIterations: 300, threads: 2, accuracy: 0.3 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  localStorage.setItem('theta.postflop.view', JSON.stringify('solved'));
  localStorage.setItem('theta.postflop.lockOpts', JSON.stringify({ solve: true, freeze: false }));
  await go('#/postflop');
  await sleep(800);
  $$('button').find((b) => b.textContent.startsWith('Solve')).click();
  await until(() => $$('.act-btn').length > 0, 60000);
  const seg = (label) => $$('.acts .seg button').find((b) => b.textContent === label);
  seg('Best response').click();
  await until(() => /Best response EV/.test(text('.center')), 20000);
  console.log('best response:', text('.center .kv'), '| title:', text('.rv-title'), '| legend:', $$('.rv-act').map((r) => r.textContent.replace(/\s+/g, ' ')).slice(1, 4).join(' / '));
  seg('Why').click();
  await until(() => $$('.why-line').length > 0, 30000);
  console.log('why lines:', $$('.why-line').length, '| first:', $$('.why-line')[0].textContent.replace(/\s+/g, ' '), '| head:', text('.why .sec-t'));
  $$('.why-line')[0].dispatchEvent(new w.MouseEvent('mouseenter')); await sleep(200);
  console.log('why preview title:', text('.rv-title'));
  $$('.why-line')[0].click(); await sleep(400);
  console.log('why pinned:', $$('.why-line.on').length, '| legend:', $$('.rv-act').map((r) => r.textContent.replace(/\s+/g, ' ')).slice(1, 5).join(' / '));
  seg('Solved').click(); await sleep(300);
  // IP after a check: lock as is, without solving.
  $$('.act-btn').find((b) => b.textContent.startsWith('Check')).click();
  await until(() => /IP/.test(text('.line .current')), 10000);
  const solveBox = $$('.chk').find((l) => /Solve after locking/.test(l.textContent)).querySelector('input');
  solveBox.checked = false; solveBox.dispatchEvent(new w.Event('change'));
  $$('button').find((b) => b.textContent.startsWith('Lock as is')).click();
  await until(() => $$('.lk-chip').length > 0, 20000);
  console.log('chips:', $$('.lk-chip').map((c) => c.textContent.replace(/\s+/g, ' ')).join(' | '), '| stale banner:', !$('.lk-stale').hidden);
  $$('.lk-bar button').find((b) => b.textContent === 'Undo').click();
  await until(() => $$('.lk-chip').length === 0, 10000);
  console.log('after undo chips:', $$('.lk-chip').length);
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'z', ctrlKey: true, shiftKey: true, bubbles: true }));
  await until(() => $$('.lk-chip').length > 0, 10000);
  console.log('after ctrl+shift+z chips:', $$('.lk-chip').length);
  $$('.lk-stale button').find((b) => b.textContent === 'Re-solve').click();
  await until(() => $('.lk-stale').hidden, 60000);
  console.log('after re-solve banner hidden:', $('.lk-stale').hidden);
  // Back to the root: OOP trusts the read.
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
  await until(() => $('.trust'), 10000);
  console.log('trust panel:', text('.trust .sec-t'));
  $$('.trust button').find((b) => b.textContent === 'Sweep').click();
  await until(() => $$('.trust-chart circle').length > 0, 120000);
  console.log('sweep points:', $$('.trust-chart circle').length, '| chips:', $$('.lk-chips .pill').map((x) => x.textContent).join(','));
  $$('.lk-chip .lk-go')[0].click(); await sleep(1500);
  console.log('chip go line:', text('.line'));
  $$('.lk-x')[0].click();
  await until(() => $$('.lk-chip').length === 0, 10000);
  console.log('after x chips:', $$('.lk-chip').length, '| banner:', !$('.lk-stale').hidden);
  // Grid filters and blockers (study.js), height modes (rangeviewer.js).
  $$('.st .seg button').find((b) => b.textContent === 'Blockers').click(); await sleep(300);
  console.log('blocker cells:', $$('.st-blk-c').length, '| first:', $$('.st-blk-c')[0]?.title.slice(0, 90));
  $$('.st .seg button').find((b) => b.textContent === 'Hand categories').click();
  await until(() => $$('.st-row').length > 0, 10000);
  const rows = $$('.st-row').filter((r) => !r.classList.contains('zero'));
  rows[0].dispatchEvent(new w.MouseEvent('mouseenter')); await sleep(300);
  console.log('preview title:', text('.rv-title'));
  rows[0].dispatchEvent(new w.MouseEvent('mouseleave')); await sleep(200);
  rows[0].click(); await sleep(300);
  $$('.st-row').filter((r) => !r.classList.contains('zero'))[1].dispatchEvent(new w.MouseEvent('click', { shiftKey: true, bubbles: true })); await sleep(300);
  $$('.st .btn.s-h')[0].click(); await sleep(300);
  console.log('filter pills:', $$('.st-filter .pill').map((p) => p.textContent).join(' | '), '| title:', text('.rv-title'));
  $$('.st-filter .pill').find((p) => p.textContent === 'Clear')?.click(); await sleep(300);
  console.log('after clear:', $$('.st-filter .pill').length);
  const hb = $$('.rv-tools button').find((b) => /Weight|Normalized|Full/.test(b.textContent));
  const seen = [hb.textContent]; hb.click(); seen.push(hb.textContent); hb.click(); seen.push(hb.textContent); hb.click(); seen.push(hb.textContent);
  console.log('height modes:', seen.join(' > '));
}
if (which === 'hands') {
  // My hands (js/myhands.js): paste histories, review, mistakes worst first, leaks, stats, trend, replay.
  const fs = await import('node:fs');
  const hh = fs.readFileSync(new URL('../../crates/theta-api/tests/data/my_hands.txt', import.meta.url), 'utf8');
  localStorage.setItem('theta.myhands.settings', JSON.stringify({ payouts: '', maxPush: 15, postflop: true, maxPost: 2 }));
  await go('#/hands');
  await sleep(300);
  const ta = $('textarea'); ta.value = hh; ta.dispatchEvent(new w.Event('input'));
  $$('button').find((b) => b.textContent === 'Review').click();
  await until(() => $$('.center .tbl tbody tr').length > 0 || text('.err'), 240000);
  console.log('hands err:', text('.err'), '| head:', text('.mh-head .kv'));
  console.log('mistakes:', $$('.center .tbl tbody tr').map((r) => r.textContent.replace(/\s+/g, ' ')).slice(0, 3).join(' || '));
  $$('.center .tbl tbody tr')[0]?.click(); await sleep(300);
  console.log('replay:', text('.pane-r .sec-t'), '| acts:', $$('.mh-acts li').length, '| grades:', $$('.mh-grade').length);
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); await sleep(100);
  console.log('after →:', $$('.mh-acts li.mh-now').length);
  for (const t of ['Leaks', 'You vs the solve', 'Trend']) {
    $$('.mh-head .seg button').find((b) => b.textContent === t).click(); await sleep(200);
    console.log(`${t}:`, ($('.center .tbl') || $('.mh-trend'))?.textContent.replace(/\s+/g, ' ').slice(0, 160));
  }
  const open = $$('.mh-grade button').find((b) => b.textContent === 'Open in Postflop');
  console.log('open in postflop button:', !!open);
}
if (which === 'report') {
  // The flop report dialog (js/report.js): run, group by hand class, compare two reports, best size.
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c', pot: 10, stack: 12, preset: 'simple', bets: { flop: ['50', ''], turn: ['', ''], river: ['', ''] }, cap: 1, oop: 'AA-TT,AK,AQ,KQs', ip: 'AA-99,AK,AQs,KQs,QJs', maxIterations: 60, threads: 2, accuracy: 3 }));
  localStorage.setItem('theta.report.settings', JSON.stringify({ flops: 'quick', tree: 'form', accuracy: 3, iterations: 40 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(500);
  $$('button').find((b) => b.textContent.startsWith('Flop report')).click();
  await sleep(300);
  const runBtn = () => $$('dialog button').find((b) => b.textContent === 'Run report');
  runBtn().click();
  await until(() => /By texture/.test(text('dialog .rp-results')) && !runBtn().disabled, 240000);
  console.log('report 1:', text('dialog .rp-results h3'));
  // A second report (other accuracy) for Compare.
  const acc = $$('dialog input[type=number]')[0]; acc.value = '2'; acc.dispatchEvent(new w.Event('input'));
  runBtn().click();
  await until(() => $$('dialog .rp-results select').length > 0 && !runBtn().disabled, 240000);
  $$('dialog .seg button').find((b) => b.textContent === 'By hand class').click(); await sleep(200);
  console.log('by class:', $$('dialog .rp-tbl')[0]?.textContent.replace(/\s+/g, ' ').slice(0, 200));
  const sel = $$('dialog .rp-results select')[0]; sel.value = '0'; sel.dispatchEvent(new w.Event('change')); await sleep(200);
  console.log('compare:', $$('dialog h3').map((x) => x.textContent).find((t) => /Compared/.test(t)));
  $$('dialog button').find((b) => b.textContent === 'Best size…').click();
  await until(() => /Best size of/.test(text('dialog .rp-results')), 400000);
  console.log('best size:', text('dialog .rp-results .kv'), '|', $$('dialog .rp-tbl tbody tr').length, 'flops');
}
console.log('canvas calls', JSON.stringify(ctxCalls));
console.log('ERRORS:', errors.length ? errors.join('\n') : 'none');
process.exit(0);
