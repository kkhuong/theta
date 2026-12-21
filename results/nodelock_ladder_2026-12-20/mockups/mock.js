// Shared data and helpers for the node-lock ladder mockups (static; numbers illustrative, from the GTO Wizard
// experiment #5 in poker-coach/tools/NODELOCK.md: Q86hh, BTN 2x vs BB call, 40bb ChipEV, flop pot 5.5bb,
// BB overfolds vs b33, weakest call-EV first). Per-class mixes are synthetic.
const C = { b50: "#c9705f", b75: '#b0574a', b33: '#c9705f', x: '#a5c9a2', c: '#a5c9a2', f: '#6da2c0' };
const R = 'AKQJT98765432';
const STEPS = [
  { label: 'Theory', pts: 0, fold: 39.0, resp: { b75: 40, b33: 27, x: 33 }, ev: { BTN: 3.818, BB: 1.682 } },
  { label: '+5', pts: 5, fold: 44.0, resp: { b75: 32, b33: 46, x: 22 }, ev: { BTN: 3.822, BB: 1.678 } },
  { label: '+10', pts: 10, fold: 49.0, resp: { b75: 18, b33: 79, x: 3 }, ev: { BTN: 3.860, BB: 1.640 } },
  { label: '+20', pts: 20, fold: 59.0, resp: { b75: 0, b33: 100, x: 0 }, ev: { BTN: 4.013, BB: 1.487 } },
];
const LINES = [
  [{ line: 'BTN after BB x', act: 'b33', d: 0 }, { line: 'BTN after BB x', act: 'x', d: 0 }, { line: 'BTN after b33 c, 2♠', act: 'b50', d: 0 }],
  [{ line: 'BTN after BB x', act: 'b33', d: 19 }, { line: 'BTN after BB x', act: 'x', d: -11 }, { line: 'BTN after b33 c, 2♠', act: 'b50', d: 6 }],
  [{ line: 'BTN after BB x', act: 'b33', d: 52 }, { line: 'BTN after BB x', act: 'x', d: -30 }, { line: 'BTN after b33 c, 2♠', act: 'b50', d: 14 }],
  [{ line: 'BTN after BB x', act: 'b33', d: 73 }, { line: 'BTN after BB x', act: 'x', d: -33 }, { line: 'BTN after b33 c, 2♠', act: 'b50', d: 21 }],
];
function strength(i, j) {
  const a = 12 - i, b = 12 - j;
  if (i === j) return a >= 10 ? 0.95 : a >= 4 ? 0.7 : 0.45;
  const hi = Math.max(a, b), lo = Math.min(a, b), suited = i < j;
  const q = [10, 6, 4].includes(hi) || [10, 6, 4].includes(lo) ? 0.35 : 0; // pairs Q, 8, 6
  return Math.min(1, hi / 14 * 0.45 + lo / 14 * 0.15 + q + (suited ? 0.08 : 0));
}
function inRange(i, j) { return strength(i, j) > 0.3 || i === j || (i < j && j - i < 4); }
function mix(i, j, s) {
  const st = strength(i, j);
  const t = [0, 0.35, 0.8, 1][s] * (st < 0.5 ? 1.15 : 0.85);
  const th = st > 0.7 ? { b75: 0.75, b33: 0.15, x: 0.10 } : st > 0.45 ? { b75: 0.25, b33: 0.25, x: 0.5 } : st > 0.3 ? { b75: 0.2, b33: 0.3, x: 0.5 } : { b75: 0.3, b33: 0.1, x: 0.6 };
  const k = Math.min(1, t);
  return { b75: th.b75 * (1 - k), b33: th.b33 + (1 - th.b33) * k, x: th.x * (1 - k) };
}
function el(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) if (k === 'style') Object.assign(e.style, v); else e.setAttribute(k, v);
  for (const k of kids.flat(Infinity)) if (k != null) e.append(k.nodeType ? k : document.createTextNode(k));
  return e;
}
function miniGrid(s, px) {
  const g = el('div', { class: 'mg', style: { width: px + 'px', height: px + 'px' } });
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const cell = el('div', { class: 'mg-c' });
    if (inRange(i, j)) {
      const m = mix(i, j, s);
      let x = 0; const parts = [];
      for (const k of ['b75', 'b33', 'x']) { parts.push(`${C[k]} ${x}% ${x + m[k] * 100}%`); x += m[k] * 100; }
      cell.style.background = `linear-gradient(90deg, ${parts.join(',')})`;
    } else cell.style.background = 'var(--rv-empty)';
    cell.title = (i === j ? R[i] + R[j] : i < j ? R[i] + R[j] + 's' : R[j] + R[i] + 'o');
    g.append(cell);
  }
  return g;
}
function bar(resp, w) {
  const b = el('div', { class: 'xb', style: { width: (w || 120) + 'px' } });
  for (const k of ['b75', 'b33', 'x']) if (resp[k] > 0) b.append(el('span', { style: { width: resp[k] + '%', background: C[k] }, title: `${k} ${resp[k]}%` }));
  return b;
}
const sgn = (x, d = 2) => (x > 0 ? '+' : x < 0 ? '−' : '±') + Math.abs(x).toFixed(d);
const sw = (k) => el('span', { class: 'sw', style: { background: C[k] } });
function shell(centerKids, sideKids, opts = {}) {
  const app = el('div', { class: 'app' });
  const barEl = el('header', { class: 'bar' },
    el('span', { class: 'brand' }, el('span', { class: 'brand-name' }, 'Theta Solver')),
    el('nav', { class: 'nav' }, el('a', { 'aria-current': 'page' }, 'Sims'), el('a', {}, 'Play'), el('a', {}, 'Review'), el('a', {}, 'Tools')),
    el('span', { class: 'bar-crumb' }, el('a', {}, 'Sims'), el('span', { class: 'bc-sep' }, '›'), el('a', {}, 'Postflop'), el('span', { class: 'bc-sep' }, '›'), el('span', { class: 'bc-here' }, 'Q♥8♥6♣')),
    el('span', { class: 'bar-spacer' }));
  const left = el('aside', { class: 'pane pane-l' }, el('div', { class: 'pane-head' }, el('h2', {}, 'Spot')),
    el('div', { class: 'pane-body' },
      el('dl', { class: 'kv' }, el('dt', {}, 'Players'), el('dd', {}, 'BTN vs BB'), el('dt', {}, 'Stacks'), el('dd', {}, '40bb'), el('dt', {}, 'Ante'), el('dd', {}, 'BB ante 1bb, from stack'), el('dt', {}, 'Board'), el('dd', {}, 'Q♥8♥6♣'), el('dt', {}, 'Pot'), el('dd', {}, '5.5bb'), el('dt', {}, 'Payouts'), el('dd', {}, 'chip EV'))));
  const lineEl = el('div', { class: 'line' },
    el('span', { class: 'ln-step' }, el('b', {}, 'BB'), ' x'),
    el('span', { class: 'ln-step' }, el('b', {}, 'BTN'), ' ', sw('b33'), 'b33'),
    el('span', { class: 'ln-step current' }, el('b', {}, 'BB'), ' to act'));
  const center = el('section', { class: 'center' }, lineEl, ...(opts.lockbar ? [opts.lockbar] : []), el('div', { class: 'center-body' }, ...centerKids));
  const right = el('aside', { class: 'pane pane-r' }, el('div', { class: 'pane-head' }, el('h2', {}, opts.sideTitle || 'BB · facing b33')), el('div', { class: 'pane-body' }, ...sideKids));
  app.append(barEl, el('div'), el('div'), el('main', { class: 'main' }, el('div', { class: 'study' }, left, center, right)));
  document.body.append(app);
}
function nodeGrid(px) {
  // The BB's node (fold / call / raise) as the page shows it: a 13x13 of synthetic mixes.
  const g = el('div', { class: 'mg', style: { width: px + 'px', height: px + 'px' } });
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const st = strength(i, j);
    const cell = el('div', { class: 'mg-c' });
    const r = st > 0.8 ? 30 : st < 0.3 ? 8 : 4, f = st > 0.55 ? 0 : st > 0.35 ? 25 : 70, c = 100 - r - f;
    cell.style.background = `linear-gradient(90deg, #b0574a 0 ${r}%, ${C.c} ${r}% ${r + c}%, ${C.f} ${r + c}% 100%)`;
    cell.append(el('span', {}, i === j ? R[i] + R[j] : i < j ? R[i] + R[j] + 's' : R[j] + R[i] + 'o'));
    g.append(cell);
  }
  return g;
}
const STYLE = `
.mg { display: grid; grid-template-columns: repeat(13, 1fr); gap: 1px; background: var(--rv-gap); border-radius: var(--r); overflow: hidden; }
.mg-c { position: relative; font-size: 9px; color: #16181b; display: flex; align-items: flex-start; padding: 1px 2px; }
.mg-c span { font-weight: 600; }
.xb { display: inline-flex; height: 10px; border-radius: 2px; overflow: hidden; background: var(--surface-3); vertical-align: middle; }
.xb span { display: block; height: 100%; }
.lad td, .lad th { padding: 5px 6px; }
.lad tr.pick td { background: var(--accent-weak); }
.lad tr.pick td:first-child { box-shadow: inset 3px 0 0 var(--accent); }
.up { color: var(--ok); } .down { color: var(--danger); }
.stepcols { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: var(--s3); }
.stepcol { border: 1px solid var(--line); border-radius: var(--r-l); padding: var(--s2); display: flex; flex-direction: column; gap: 6px; background: var(--surface); cursor: pointer; }
.stepcol.pick { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent); }
.stepcol h3 { display: flex; justify-content: space-between; align-items: baseline; }
.lad-setup { display: flex; gap: var(--s2); align-items: center; flex-wrap: wrap; padding: 6px 8px; border: 1px solid var(--line); border-radius: var(--r); background: var(--surface-2); }
.lad-setup select, .lad-setup input { height: 24px; font-size: var(--fs-s); }
.lad-h { display: flex; align-items: center; justify-content: space-between; gap: var(--s2); }
.fake-dlg { position: fixed; inset: 0; background: rgba(10, 12, 16, 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
.fake-dlg .dlg { position: static; }
`;
document.head.append(el('style', {}, STYLE));
