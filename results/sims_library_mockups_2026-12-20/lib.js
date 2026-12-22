// Sims Library mockups (2026-12-20): shared fake data and builders. Static, no server. Every number here is a
// placeholder made up for the mockup (synthetic 13x13 mixes, made-up counts, sizes and accuracies); no GTOW, Octopi
// or Range Library data is used. Positions: the last n of U9 U8 U7 LJ HJ CO BTN SB BB.

function h(tag, attrs, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === 'style' && typeof v === 'object') Object.assign(e.style, v);
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const k of kids.flat(Infinity)) if (k != null && k !== false) e.append(k.nodeType ? k : document.createTextNode(String(k)));
  return e;
}
const SVGNS = 'http://www.w3.org/2000/svg';
function svg(tag, attrs, ...kids) {
  const e = document.createElementNS(SVGNS, tag);
  for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
  for (const k of kids) e.append(k);
  return e;
}
function bird() {
  const s = svg('svg', { viewBox: '1.8 9.3 35.4 27.9', class: 'brand-mark', 'aria-hidden': 'true' });
  for (const [tag, a] of [
    ['path', { d: 'M26.4 13.4 L36.6 14.4 L28.5 16.6 Z', fill: '#00175A' }],
    ['path', { d: 'M9.5 26.4 L2.4 30.4 L7.2 31.6 L5.4 36.6 L13 30.9 Z', fill: '#00175A' }],
    ['ellipse', { cx: 19, cy: 21.5, rx: 10.5, ry: 11.5, fill: '#006FCF' }],
    ['rect', { x: 8.5, y: 20.2, width: 21, height: 2.6, fill: '#FFFFFF' }],
    ['circle', { cx: 24.2, cy: 15.4, r: 1.4, fill: '#FFFFFF' }],
  ]) s.append(svg(tag, a));
  return s;
}
function lens(size = 16) {
  return svg('svg', { width: size, height: size, viewBox: '0 0 16 16', 'aria-hidden': 'true' },
    svg('circle', { cx: 7, cy: 7, r: 4.8, fill: 'none', stroke: '#6B6B6B', 'stroke-width': 1.6 }),
    svg('path', { d: 'M10.6 10.6 L14 14', stroke: '#6B6B6B', 'stroke-width': 1.8, 'stroke-linecap': 'round' }));
}

/** The app shell: top bar (Theta Solver, Sims Play Review Tools, breadcrumb) and the page row. Returns the page host. */
function shell(crumbs) {
  const crumbEl = h('span', { class: 'bar-crumb' });
  crumbs.forEach((c, k) => {
    if (k) crumbEl.append(h('span', { class: 'bc-sep' }, '›'));
    crumbEl.append(k === crumbs.length - 1 ? h('span', { class: 'bc-here' }, c) : h('a', { href: '#' }, c));
  });
  const bar = h('header', { class: 'bar' },
    h('span', { class: 'brand', 'aria-label': 'Theta Solver' }, bird(), h('span', { class: 'brand-name' }, 'Theta', h('span', { class: 'brand-sub' }, ' Solver'))),
    h('nav', { class: 'nav' }, h('a', { 'aria-current': 'page', href: '#' }, 'Sims'), h('a', { href: '#' }, 'Play'), h('a', { href: '#' }, 'Review'), h('a', { href: '#' }, 'Tools')),
    crumbEl,
    h('span', { class: 'bar-spacer' }),
    h('button', { class: 'bar-settings', type: 'button' }, 'Settings'),
    h('button', { class: 'bar-settings lb-kbd', type: 'button', title: 'Keyboard shortcuts' }, '?'),
    h('button', { class: 'bar-settings', type: 'button', title: 'More', style: { fontSize: '18px' } }, '⋯'));
  const main = h('main', { class: 'main' });
  document.body.append(h('div', { class: 'app' }, bar, h('div'), h('div'), main));
  return main;
}

// ---------- actions and the synthetic 13x13 mixes ----------
const RANKS = 'AKQJT98765432';
const COL = { allin: '#6616bb', r1: '#b0574a', r2: '#c9705f', r3: '#da9083', call: '#a5c9a2', check: '#a5c9a2', fold: '#6da2c0' };
const ACTS = {
  open: (d) => [{ k: 'allin', label: `All-in ${d}bb` }, { k: 'r2', label: 'Raise 2bb' }, { k: 'fold', label: 'Fold' }],
  openCash: () => [{ k: 'r2', label: 'Raise 2.5bb' }, { k: 'fold', label: 'Fold' }],
  defend: (d, to = 2) => [{ k: 'allin', label: `All-in ${d}bb` }, { k: 'call', label: `Call ${to}bb` }, { k: 'fold', label: 'Fold' }],
  vs3: (d) => [{ k: 'allin', label: `All-in ${d}bb` }, { k: 'call', label: 'Call 5bb' }, { k: 'fold', label: 'Fold' }],
  bvb: (d) => [{ k: 'allin', label: `All-in ${d}bb` }, { k: 'r2', label: 'Raise 2.5bb' }, { k: 'call', label: 'Limp 1bb' }, { k: 'fold', label: 'Fold' }],
  flop: () => [{ k: 'r1', label: 'b75' }, { k: 'r3', label: 'b33' }, { k: 'check', label: 'Check' }],
};
const cellName = (i, j) => (i === j ? RANKS[i] + RANKS[j] : i < j ? RANKS[i] + RANKS[j] + 's' : RANKS[j] + RANKS[i] + 'o');
const combosOf = (i, j) => (i === j ? 6 : i < j ? 4 : 12);
function strength(i, j) {
  const a = 14 - i, b = 14 - j;
  if (i === j) return 0.5 + (a - 2) / 12 * 0.5;
  const hi = Math.max(a, b), lo = Math.min(a, b);
  return (hi - 2) / 12 * 0.52 + (lo - 2) / 12 * 0.3 + (i < j ? 0.1 : 0) + (hi - lo === 1 ? 0.04 : 0) + (hi === 14 ? 0.06 : 0);
}
const clamp = (x) => Math.max(0, Math.min(1, x));
/** Frequencies of a cell, in the order of the spot's actions. kind: open, openCash, defend, vs3, bvb, flop; w: width. */
function mixOf(kind, w, i, j) {
  const s = strength(i, j);
  const smallPair = i === j && i >= 6;
  if (kind === 'open') {
    if (smallPair) return [0.55, 0.25, 0.2];
    if (s > w + 0.3) return [0.08, 0.92, 0];
    if (s > w) { const r = clamp(0.35 + (s - w) / 0.3 * 0.65); const j2 = i > j && s < w + 0.1 ? 0.25 : 0; return [j2, r * (1 - j2), (1 - r) * (1 - j2)]; }
    return [0, 0, 1];
  }
  if (kind === 'openCash') { if (s > w) { const r = clamp(0.5 + (s - w) / 0.2); return [r, 1 - r]; } return [0, 1]; }
  if (kind === 'defend' || kind === 'vs3') {
    if (s > w + 0.42) return [0.7, 0.3, 0];
    if (smallPair) return [0.45, 0.35, 0.2];
    if (s > w + 0.18) return [0, 1, 0];
    if (s > w) { const c = clamp((s - w) / 0.18); return [0, c, 1 - c]; }
    return [0, 0, 1];
  }
  if (kind === 'bvb') {
    if (s > w + 0.35) return [0.2, 0.6, 0.2, 0];
    if (smallPair) return [0.6, 0, 0.3, 0.1];
    if (s > w) return [0, 0.15, 0.75, 0.1];
    return [0, 0, 0.2, 0.8];
  }
  // flop: a c-bet mix by strength
  if (s > 0.8) return [0.6, 0.2, 0.2];
  if (s > 0.55) return [0.2, 0.45, 0.35];
  return [0.1, 0.3, 0.6];
}
function spotActs(e) {
  const f = ACTS[e.kind];
  return f(e.depth, e.to);
}
/** Totals of a spot: frequency of each action over all combos. */
function totals(e) {
  const acts = spotActs(e), sum = acts.map(() => 0); let n = 0;
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const m = mixOf(e.kind, e.w, i, j), c = combosOf(i, j);
    m.forEach((f, k) => { sum[k] += f * c; }); n += c;
  }
  return acts.map((a, k) => ({ ...a, color: COL[a.k], freq: sum[k] / n }));
}
function fill(mix, acts) {
  const parts = []; let x = 0;
  mix.forEach((f, k) => { if (f > 0.001) { parts.push(`${COL[acts[k].k]} ${(x * 100).toFixed(2)}% ${((x + f) * 100).toFixed(2)}%`); x += f; } });
  return parts.length ? `linear-gradient(90deg, ${parts.join(', ')})` : '#ECECEC';
}
/** The small 13x13 preview of an entry (side px, fixed: never scrolls). */
function miniGrid(e, px) {
  const g = h('div', { class: 'lb-mg', style: { width: px + 'px', height: px + 'px' }, 'aria-label': 'Range preview' });
  const acts = spotActs(e);
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const m = mixOf(e.kind, e.w, i, j);
    g.append(h('i', { style: { background: fill(m, acts) }, title: cellName(i, j) }));
  }
  return g;
}
function legend(e) {
  return h('div', { class: 'lb-legend' }, totals(e).map((a) => h('span', {}, h('i', { class: 'lb-sw', style: { background: a.color } }), a.label, ' ', h('b', {}, pct(a.freq)))));
}
const pct = (f) => (f * 100).toFixed(1) + '%';

// ---------- the library (all placeholder data) ----------
const SRC = {
  theta: { label: 'Theta', cls: 'theta', tip: 'Solved by Theta' },
  rl: { label: 'Range Library', cls: 'ref', tip: 'Reference · read-only · your Range Library folder (not shipped with Theta)' },
  gtow: { label: 'GTOW pack', cls: 'ref', tip: 'Reference · read-only · your saved GTOW packs folder (not shipped with Theta)' },
  oct: { label: 'Octopi pack', cls: 'ref', tip: 'Reference · read-only · your saved Octopi packs folder (not shipped with Theta)' },
};
const ANTE = {
  bb: 'BB ante 1bb · from stack',
  bbTop: 'BB ante 1bb · on top',
  each: '0.125bb each · from stack',
  none: 'No ante',
};
const FMT = { cash: 'Cash', chipev: 'MTT ChipEV', icm: 'MTT ICM', bounty: 'Bounty' };
const fmtLabel = (e) => (e.fmt === 'icm' ? `ICM · ${e.stage}` : FMT[e.fmt]);
const playersLabel = (n) => (n === 2 ? 'Heads-up' : `${n}\u2011max`);
// kind / w drive the synthetic grid; st: core (ships with Theta), cached (downloaded), remote, loading, local (reference folder).
const E = (o) => ({ players: 8, depth: 25, fmt: 'icm', stage: 'Bubble', src: 'theta', ante: 'bb', ver: 'v8', st: 'cached', fav: false, ...o });
const LIB = [
  E({ id: 'bvb25', title: 'BTN vs BB', spot: 'BB vs BTN open 2bb', kind: 'defend', w: 0.28, expl: '0.04% pot', tree: 'Open 2bb · 3-bet 5bb · all-in', st: 'cached', size: '41 MB', fav: true }),
  E({ id: 'btn25', title: 'BTN open', spot: 'BTN first in', kind: 'open', w: 0.42, expl: '0.03% pot', tree: 'Open 2bb · all-in', st: 'cached', size: '41 MB' }),
  E({ id: 'sb25', title: 'SB vs BB', spot: 'SB first in', kind: 'bvb', w: 0.34, expl: '0.05% pot', tree: 'Limp · raise 2.5bb · all-in', st: 'core', size: '18 MB', fav: true }),
  E({ id: 'co25', title: 'CO open', spot: 'CO first in', kind: 'open', w: 0.5, expl: '0.03% pot', tree: 'Open 2bb · all-in', st: 'remote', size: '36 MB' }),
  E({ id: 'hj3b', title: 'HJ vs BTN 3-bet', spot: 'HJ open 2bb, BTN 3-bet 5bb', kind: 'vs3', w: 0.4, expl: '0.06% pot', tree: 'Open 2bb · 3-bet 5bb · all-in', st: 'loading', size: '52 MB', prog: 0.64 }),
  E({ id: 'bvb25g', title: 'BTN vs BB', spot: 'BB vs BTN open 2bb', kind: 'defend', w: 0.3, src: 'gtow', expl: '—', tree: 'Open 2bb · all-in', ver: 'pack 2026-11', st: 'local' }),
  E({ id: 'bvb25o', title: 'BTN vs BB', spot: 'BB vs BTN open 2.1bb', kind: 'defend', w: 0.29, src: 'oct', ante: 'each', expl: '—', tree: 'Open 2.1bb · all-in', ver: 'pack 2026-10', st: 'local', to: 2.1 }),
  E({ id: 'btn25r', title: 'BTN open', spot: 'BTN first in', kind: 'open', w: 0.44, src: 'rl', expl: '—', tree: 'Open 2bb · all-in', ver: 'chart', st: 'local' }),
  E({ id: 'lj25', title: 'LJ open', spot: 'LJ first in', kind: 'open', w: 0.58, expl: '0.02% pot', tree: 'Open 2bb · all-in', st: 'remote', size: '34 MB' }),
  E({ id: 'u825', title: 'U8 open', spot: 'U8 first in', kind: 'open', w: 0.64, expl: '0.02% pot', tree: 'Open 2bb · all-in', st: 'remote', size: '33 MB' }),
  E({ id: 'sbbb', title: 'BB vs SB limp', spot: 'SB limps 1bb', kind: 'bvb', w: 0.3, expl: '0.07% pot', tree: 'Limp · raise 2.5bb · all-in', st: 'core', size: '18 MB' }),
  E({ id: 'q86', title: 'BTN vs BB · Q♥8♥6♣', spot: 'SRP flop, BB checks', kind: 'flop', w: 0.5, expl: '0.21% pot', tree: 'Flop b33 b75 · Turn b66 b125 · River b75 all-in', st: 'remote', size: '210 MB' }),
];
const MORE = [
  E({ id: 'cash1', title: 'BTN vs BB · K♠7♦2♣', fmt: 'cash', stage: null, players: 6, depth: 100, spot: 'SRP flop', kind: 'flop', w: 0.5, ante: 'none', expl: '0.18% pot', tree: 'Flop b33 b75 · Turn b66 b125', st: 'cached', size: '240 MB', fav: true }),
  E({ id: 'hu15', title: 'SB open', fmt: 'chipev', stage: null, players: 2, depth: 15, spot: 'SB first in', kind: 'open', w: 0.1, expl: '0.02% pot', tree: 'Open 2bb · all-in', st: 'core', size: '6 MB', fav: true }),
  E({ id: 'bty30', title: 'CO vs BTN 3-bet', fmt: 'bounty', stage: null, players: 8, depth: 30, spot: 'CO open 2bb, BTN 3-bet 5bb', kind: 'vs3', w: 0.38, expl: '0.08% pot', tree: 'Open 2bb · 3-bet 5bb · all-in', st: 'remote', size: '58 MB' }),
  E({ id: 'ft20', title: 'BTN vs SB', fmt: 'icm', stage: 'Final table', players: 8, depth: 20, spot: 'SB vs BTN open 2bb', kind: 'defend', w: 0.36, expl: '0.05% pot', tree: 'Open 2bb · all-in', st: 'cached', size: '44 MB', fav: true }),
  E({ id: 'cash6', title: 'CO open', fmt: 'cash', stage: null, players: 6, depth: 100, spot: 'CO first in', kind: 'openCash', w: 0.48, ante: 'none', expl: '0.03% pot', tree: 'Open 2.5bb · 3-bet 9bb · 4-bet 22bb', st: 'core', size: '12 MB' }),
];
const byId = (id) => LIB.concat(MORE).find((e) => e.id === id);

function srcBadge(e) { const s = SRC[e.src]; return h('span', { class: `lb-src ${s.cls}`, title: s.tip }, s.label); }
function stateEl(e) {
  if (e.st === 'core') return h('span', { class: 'lb-st core', title: 'Ships with Theta' }, h('i'), 'Included');
  if (e.st === 'cached') return h('span', { class: 'lb-st cached', title: `Downloaded · ${e.size} on disk` }, h('i'), 'Downloaded');
  if (e.st === 'remote') return h('span', { class: 'lb-st remote', title: 'Downloads on open, then cached' }, h('i'), `↓ ${e.size}`);
  if (e.st === 'loading') return h('span', { class: 'lb-st loading', title: `Downloading · ${e.size}` }, h('span', { class: 'lb-prog' }, h('span', { style: { width: e.prog * 100 + '%' } })), Math.round(e.prog * 100) + '%');
  return h('span', { class: 'lb-st local', title: 'Read from your local folder' }, h('i'), 'Local');
}
function star(on) { return h('button', { class: 'lb-star' + (on ? ' on' : ''), type: 'button', title: on ? 'Remove from favourites' : 'Add to favourites', 'aria-pressed': on ? 'true' : 'false' }, on ? '★' : '☆'); }
/** Settings of an entry as short labelled values. */
function settings(e, { src = true, ver = true } = {}) {
  return h('div', { class: 'lb-set' },
    src ? h('span', {}, srcBadge(e)) : null,
    h('span', { title: 'Exploitability: what a best response wins, % of the pot' }, 'Expl ', h('b', {}, e.expl)),
    h('span', { title: 'Ante structure' }, h('b', {}, ANTE[e.ante])),
    h('span', { title: 'Tree' }, h('b', {}, e.tree)),
    ver ? h('span', { title: e.src === 'theta' ? 'Theta version that solved it' : 'Pack version' }, h('b', {}, e.ver)) : null);
}
function kv(e) {
  const rows = [
    ['Source', h('span', {}, srcBadge(e))],
    ['Format', `${fmtLabel(e)} · ${playersLabel(e.players)} · ${e.depth}bb`],
    ['Expl', e.expl === '—' ? h('span', { title: 'Not given by the pack' }, '—') : e.expl],
    ['Ante', ANTE[e.ante]],
    ['Tree', e.tree],
    ['Version', e.ver],
    ['State', stateEl(e)],
  ];
  return h('dl', { class: 'lb-kv' }, rows.map(([k, v]) => [h('dt', {}, k), h('dd', {}, v)]));
}

// ---------- the home's shared bits ----------
const CONTINUE = [
  { t: 'BTN vs BB · 25bb · b50', s: 'Re-solved from Library · ICM bubble · 8\u2011max', r: 'Saved · 21:40', tag: 'mine' },
  { t: 'Sunday Major FT', s: '8-handed · ICM · push/fold', r: 'Last spot · 20:15' },
  { t: 'Postflop · J♠9♠4♦', s: 'pot 6.5bb · 22bb behind · cEV', r: 'Saved · Yesterday' },
  { t: 'Cash 6-max · CO vs BTN 3-bet', s: '100bb · rake 5% cap 3bb', r: 'Saved · Dec 18' },
];
function contRow(c) {
  return h('a', { class: 'lb-row', href: '#' },
    h('span', { class: 'lb-row-main' }, h('span', { class: 'lb-row-t' }, c.t), h('span', { class: 'lb-row-s' }, c.s)),
    h('span', { class: 'lb-row-r' }, c.r));
}
function newSimRow() {
  return h('div', { class: 'lb-entry-row' },
    h('a', { class: 'lb-chipbtn', href: '#', title: 'The Quick MTT form (P)' }, h('b', {}, 'Tournament spot')),
    h('a', { class: 'lb-chipbtn', href: '#', title: 'Postflop (F)' }, h('b', {}, 'Postflop spot')),
    h('a', { class: 'lb-chipbtn', href: '#' }, h('b', {}, 'Cash game')),
    h('a', { class: 'lb-chipbtn', href: '#', title: 'Open… (⌘O)' }, h('b', {}, 'Open a file')));
}
function tournamentsPanel() {
  return h('section', { class: 'lb-panel' }, h('div', { class: 'lb-ph' }, h('h2', {}, 'Tournaments'), h('a', { class: 'lb-link', href: '#' }, 'Add')),
    h('div', { class: 'lb-rows' },
      h('a', { class: 'lb-row', href: '#' }, h('span', { class: 'lb-row-main' }, h('span', { class: 'lb-row-t' }, 'Sunday Major'), h('span', { class: 'lb-row-s' }, '1,850 entries · 270 paid · 3 saved stages')), h('span', { class: 'lb-row-r' }, '×'))));
}
function about() { return h('p', { class: 'sh-home-about', style: { margin: 0 } }, 'theta release 8 · theta folder ', h('span', { class: 'mono' }, '~/Theta'), ' · library folder ', h('span', { class: 'mono' }, '~/Theta/library'), ' · ', h('a', { href: '#' }, 'Help')); }

// ---------- an opened library spot on the Sims screen ----------
/** The Sims screen of entry e at BB's decision. variant: 'strip' (A), 'panel' (B), 'card' (C). */
function spotScreen(e, variant) {
  const t = totals(e);
  const act = (a, chosen) => h('button', { class: 'sm-act' + (chosen ? ' sm-chosen' : ' sm-play'), type: 'button' },
    h('span', { class: 'sm-sw', style: { background: a.color } }), h('span', { class: 'sm-act-t' }, a.label), h('b', {}, pct(a.freq)));
  const card = (pos, stack, acts, cls = '', tools) => h('div', { class: 'sm-card ' + cls },
    h('button', { class: 'sm-card-h', type: 'button' }, h('span', { class: 'sm-pos' }, pos), h('span', { class: 'sm-stack' }, stack)),
    acts, tools ? h('div', { class: 'sm-tools' }, tools) : null);
  const fake = (k, label, f) => ({ k, label, color: COL[k], freq: f });
  const spotCard = h('div', { class: 'sm-card sm-spot', style: { position: 'relative' } },
    h('span', { class: 'sm-spot-t' }, `${e.title} · ${e.depth}bb`),
    h('span', { class: 'sm-sub' }, `${fmtLabel(e)} · ${playersLabel(e.players)}`),
    h('span', { class: 'sm-sub' }, variant === 'card' ? [h('span', { class: 'lb-src', style: { background: '#FFFFFF', color: '#00175A', height: '16px' } }, SRC[e.src].label), ' ', e.expl, ' · ', e.ver] : '18 left · 15 paid · 1/2(2)'),
    h('span', { class: 'sm-spot-f' }, h('span', { class: 'sm-tag', title: 'ICM over the payouts' }, 'ICM'),
      variant === 'card' ? h('button', { class: 'sm-linkbtn', type: 'button', style: { color: '#FFFFFF', fontWeight: 700, textDecoration: 'underline' } }, 'Settings') : null,
      h('button', { class: 'sm-linkbtn', type: 'button', title: 'Back to the library at this spot' }, 'Library')));
  const strip = h('div', { class: 'sm-strip' },
    h('a', { class: 'sm-back', href: '#' }, h('span', { class: 'sm-back-i' }, '‹'), h('span', { class: 'sm-sub' }, 'Library')),
    spotCard,
    card('U8–CO', '', [act(fake('fold', 'Fold ×5', 1), true)], 'sm-past', null),
    card('BTN', '25bb', [act(fake('allin', 'All-in 25bb', 0.081)), act(fake('r2', 'Raise 2bb', 0.412), true), act(fake('fold', 'Fold', 0.507))], 'sm-past'),
    card('SB', '24.5bb', [act(fake('allin', 'All-in 24.5bb', 0.094)), act(fake('call', 'Call 2bb', 0.031)), act(fake('fold', 'Fold', 0.875), true)], 'sm-past'),
    card('BB', '24bb', t.map((a) => act(a)), 'sm-cur', [
      h('button', { class: 'sm-tool lb-resolve', type: 'button', title: 'A new sim from this decision: your own sizes and stacks' }, 'Re-solve from here'),
      h('button', { class: 'sm-tool', type: 'button' }, 'Lock'), h('button', { class: 'sm-tool', type: 'button' }, 'Tree')]),
    h('div', { class: 'sm-card sm-street sm-next' }, h('span', { class: 'sm-street' }, 'FLOP'), h('span', { class: 'sm-pot' }, 'pot 5.5bb'), h('span', { class: 'sm-cards' }, h('span', { class: 'sm-card-empty' }), h('span', { class: 'sm-card-empty' }), h('span', { class: 'sm-card-empty' }))));
  const top = h('div', { class: 'sm-top' }, strip);
  if (variant === 'strip') {
    top.append(h('div', { class: 'lb-setstrip' }, settings(e),
      h('span', { class: 'lb-st cached' }, stateEl(e)),
      star(e.fav),
      h('button', { class: 'lb-btn sm pri', type: 'button', title: 'A new sim from BB\'s decision: your own sizes and stacks' }, 'Re-solve from here')));
  }
  if (variant === 'card') {
    top.append(h('div', { class: 'lb-pop', style: { left: '128px', top: '138px' } },
      h('div', { class: 'lb-ph' }, h('h3', {}, 'Library spot'), star(e.fav)),
      kv(e),
      h('div', { class: 'la-btns' }, h('button', { class: 'lb-btn sm pri', type: 'button' }, 'Re-solve from here'), h('button', { class: 'lb-btn sm', type: 'button' }, 'Similar spots'))));
  }

  // the grid
  const acts = spotActs(e);
  const grid = h('div', { class: 'sm-grid' });
  const sel = [3, 9]; // KJ? row 3 col 9: (J,5)? pick a hand for the Hand panel below
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const m = mixOf(e.kind, e.w, i, j), s = strength(i, j);
    const ev = (s - 0.42) * 6 - (m[m.length - 1] > 0.99 ? (s - 0.42) * 6 : 0);
    const dark = m[0] > 0.5 || (acts[1] && acts[1].k.startsWith('r') && m[1] > 0.5);
    const f = h('span', { class: 'sm-fill', style: { background: fill(m, acts), height: '100%' } });
    grid.append(h('button', { class: 'sm-cell' + (i === sel[0] && j === sel[1] ? ' sm-sel' : ''), type: 'button', title: cellName(i, j) }, f,
      h('span', { class: 'sm-ink', style: { color: dark ? '#FFFFFF' : '#1A1A1A' } }, h('span', { class: 'sm-cname' }, cellName(i, j)), h('span', { class: 'sm-cnum' }, ev.toFixed(2)))));
  }
  const seg = (opts, on) => h('div', { class: 'sm-seg' }, opts.map((o) => h('button', { type: 'button', class: o === on ? 'on' : '' }, o)));
  const mainCard = h('section', { class: 'sm-main' },
    h('div', { class: 'sm-head' },
      h('div', { class: 'sm-head-l' }, h('span', {}, 'Pot ', h('b', { class: 'sm-big', style: { color: '#00175A' } }, '5bb')), h('span', { class: 'sm-stacks' }, 'BB 24bb · BTN 23bb · SB 24.5bb')),
      h('div', { class: 'sm-head-m' }, h('div', { class: 'sm-mix' }, t.map((a) => h('span', { style: { width: a.freq * 100 + '%', background: a.color } }))),
        h('div', { class: 'sm-legend' }, t.map((a) => h('span', {}, h('i', { class: 'sm-dot', style: { background: a.color } }), a.label, ' ', h('b', {}, `(${pct(a.freq)})`)))))),
    h('div', { class: 'sm-ctrl' }, seg(['EV', 'Equity', 'EQR', 'Strategy'], 'EV'), seg(['Normalized', 'Range height'], 'Normalized'), seg(['Vertical', 'Horizontal'], 'Vertical')),
    h('div', { class: 'sm-gridbox' }, grid));

  // Hand panel: K9o-ish (row 3 col 9 = J5o)
  const hand = cellName(sel[0], sel[1]);
  const hm = mixOf(e.kind, e.w, sel[0], sel[1]);
  const evs = ['−0.84', '+0.12', '0.00', '0.00'];
  const handPanel = h('section', { class: 'sm-panel' },
    h('div', { class: 'sm-hand-h' }, h('h2', {}, hand), h('span', {}, `${combosOf(sel[0], sel[1])} combos`)),
    h('div', { class: 'sm-mix sm-mix-l' }, hm.map((f, k) => h('span', { style: { width: f * 100 + '%', background: COL[acts[k].k] } }))),
    h('table', { class: 'sm-tbl' }, h('thead', {}, h('tr', {}, h('th', {}, 'Action'), h('th', {}, 'Frequency'), h('th', {}, 'EV'))),
      h('tbody', {}, acts.map((a, k) => h('tr', { class: hm[k] < 0.001 ? 'sm-zero' : '' }, h('td', {}, h('i', { class: 'sm-dot', style: { background: COL[a.k] } }), a.label), h('td', {}, pct(hm[k])), h('td', { class: hm[k] > 0.5 ? 'sm-best' : '' }, evs[k] + 'bb'))))),
    h('div', { class: 'sm-tiles' },
      h('div', { title: 'Expected value, bb' }, h('span', {}, 'EV'), h('b', {}, '+0.07bb')),
      h('div', { title: 'Equity against the other range' }, h('span', {}, 'EQ'), h('b', {}, '38.6%')),
      h('div', { title: 'Equity realisation: EV share ÷ equity' }, h('span', {}, 'EQR'), h('b', {}, '71%'))));
  const tableRows = [['U8–CO', 'Fold', '25bb'], ['BTN', 'Raise 2bb', '23bb'], ['SB', 'Fold', '24.5bb'], ['BB', 'To act', '24bb']];
  const tablePanel = h('section', { class: 'sm-panel' },
    h('div', { class: 'sm-ph' }, h('h2', {}, 'Table'), h('span', { class: 'sm-psub' }, 'Pot 5bb')),
    h('table', { class: 'sm-tbl' }, h('tbody', {}, tableRows.map(([p, a, s]) => h('tr', {}, h('td', {}, h('b', { style: { color: '#00175A' } }, p)), h('td', { style: { textAlign: 'left', color: a === 'To act' ? '#00175A' : '#6B6B6B', fontWeight: a === 'To act' ? 700 : 400 } }, a), h('td', {}, s))))));
  const icmPanel = h('section', { class: 'sm-panel' },
    h('div', { class: 'sm-ph' }, h('h2', {}, 'ICM'), h('span', { class: 'sm-psub' }, 'BB vs BTN')),
    h('div', { class: 'sm-tiles' }, h('div', { title: 'Risk premium' }, h('span', {}, 'RP'), h('b', {}, '+9.4%')), h('div', { title: 'Bubble factor' }, h('span', {}, 'BF'), h('b', {}, '1.52'))));
  const side = [];
  if (variant === 'panel') {
    side.push(h('section', { class: 'sm-panel', style: { borderColor: '#B8C9E0' } },
      h('div', { class: 'sm-ph' }, h('h2', {}, 'Library spot'), star(e.fav)),
      kv(e),
      h('button', { class: 'lb-btn pri', type: 'button', style: { width: '100%' }, title: 'A new sim from BB\'s decision: your own sizes and stacks' }, 'Re-solve from here'),
      h('div', { style: { display: 'flex', justifyContent: 'space-between' } }, h('a', { class: 'lb-link', href: '#' }, 'Compare sources (3)'), h('a', { class: 'lb-link', href: '#' }, 'Similar spots'))));
  }
  side.push(tablePanel, icmPanel);
  const body = h('div', { class: 'sm-body' }, mainCard,
    h('div', { class: 'sm-col' }, handPanel),
    h('div', { class: 'sm-col sm-side' }, side));
  const page = h('div', { class: 'sm-page' }, top, body);
  return { page, grid };
}

/** Square grid sized like fit.js: the smallest of its box's width, maxPx and the height left to the window's bottom. */
function fitGrid(grid, maxPx, pad = 40) {
  const box = grid.parentElement;
  const top = grid.getBoundingClientRect().top + (grid.closest('.sm-page, .main')?.scrollTop || 0);
  const side = Math.max(240, Math.min(maxPx, window.innerWidth - 48, window.innerHeight - top - pad));
  grid.style.width = side + 'px';
  grid.style.height = side + 'px';
}
