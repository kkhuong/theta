// theta app: study tools for a solved postflop node (operation postflop_study). Tabs:
//   Summary     the node in words, range and nut advantage of both players
//   Equity      the equity graph: each player's combos sorted by equity (x = share of the range),
//               or by EV; hover shows the combo, its class and category
//   Buckets     equity buckets (strong/good/weak/trash, thresholds editable) with both players'
//               shares and the strategy of the player to act in each
//   Hands       made-hand categories and draws (Pio / GTO Wizard style), same columns
// A click on a bucket, category or draw filters the strategy grid to those combos (onFilter).
//
//   const st = createStudy({ onFilter(filter | null) })
//   st.el; st.load(handle, path, deco); st.matches(hand) -> bool for the active filter

import { run } from './api.js';
import { h, clear, fmt, segmented, store, toast } from './ui.js';

const SVG = 'http://www.w3.org/2000/svg';
const svg = (tag, attrs = {}) => {
  const e = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) if (v != null) e.setAttribute(k, v);
  return e;
};

export function createStudy({ onFilter } = {}) {
  let tab = store.get('study.tab', 'summary');
  let curveKind = 'equity';
  let data = null;
  let deco = [];
  // The grid filter: clauses { kind: 'bucket'|'made'|'draw'|'suit', name, label, lo?, hi?, exclude? };
  // a combo shows when it matches one of the included clauses (or there are none) and none of the
  // excluded ones. `preview` is a clause under the pointer, shown on the grid until it leaves.
  let clauses = [];
  let preview = null;
  let filter = null; // the summary the page reads: { label } or null
  let byHand = new Map(); // hand -> curve point of the player to act
  let thresholds = store.get('study.buckets', [0.75, 0.5, 0.25]);
  let req = 0;

  const body = h('div', { class: 'st-body' });
  const tabs = segmented([['summary', 'Summary'], ['equity', 'Equity graph'], ['buckets', 'Buckets'], ['hands', 'Hand categories'], ['blockers', 'Blockers']], tab, (v) => { tab = v; store.set('study.tab', v); draw(); }, { label: 'Study view', small: true });
  const filterEl = h('span', { class: 'st-filter' });
  const el = h('div', { class: 'sec st' }, h('div', { class: 'sec-t' }, h('span', null, 'Study this node'), filterEl), tabs, body);

  async function load(handle, path, d) {
    deco = d || [];
    const my = ++req;
    clear(body, h('p', { class: 'small muted' }, 'Reading the node…'));
    try {
      const r = await run('postflop_study', { handle, line: path, buckets: thresholds });
      if (my !== req) return;
      data = r;
      byHand = new Map();
      const actor = r.player === 'OOP' ? 'oop' : r.player === 'IP' ? 'ip' : null;
      for (const p of (actor ? r.players[actor].curve : []) || []) byHand.set(p.hand, p);
      // A filter that no longer applies (another node) stays if its kind exists here.
      draw();
    } catch (e) {
      if (my !== req) return;
      data = null;
      clear(body, h('p', { class: 'small err' }, e.message));
    }
  }

  const same = (a, b) => a && b && a.kind === b.kind && a.name === b.name;
  function summary() {
    const all = preview && !clauses.some((c) => same(c, preview)) ? [...clauses, preview] : clauses;
    if (!all.length) return null;
    return { label: all.map((c) => `${c.exclude ? 'not ' : ''}${c.label}`).join(', '), clauses: all };
  }
  /** Toggle a clause (exclude: shift / alt click); null clears every clause. */
  function setFilter(f, exclude = false) {
    if (!f) clauses = [];
    else {
      const i = clauses.findIndex((c) => same(c, f));
      if (i >= 0 && !!clauses[i].exclude === exclude) clauses.splice(i, 1);
      else if (i >= 0) clauses[i] = { ...f, exclude };
      else clauses.push({ ...f, exclude });
    }
    preview = null;
    filter = summary();
    drawFilter();
    draw();
    onFilter?.(filter);
  }
  function setPreview(f) {
    if (same(f, preview) || (!f && !preview)) return;
    preview = f;
    filter = summary();
    onFilter?.(filter);
  }
  function drawFilter() {
    clear(filterEl, clauses.map((c) => h('button', { type: 'button', class: `pill ${c.exclude ? 'lock' : 'accent'}`, title: 'Remove this filter', onclick: () => setFilter(c, !!c.exclude) }, `${c.exclude ? 'not ' : ''}${c.label} ×`)),
      clauses.length > 1 ? h('button', { type: 'button', class: 'pill', title: 'Show every combo again', onclick: () => setFilter(null) }, 'Clear') : null);
  }

  function one(c, hand, p) {
    if (c.kind === 'suit') return hand.includes(c.name);
    if (!p) return false;
    if (c.kind === 'made') return p.made === c.name;
    if (c.kind === 'draw') return (p.draws || []).includes(c.name);
    if (c.kind === 'bucket') return p.equity != null && p.equity >= c.lo && (c.hi >= 1 ? true : p.equity < c.hi);
    return true;
  }
  /** Does a combo (Pio name "AhKh") pass the active filter? */
  function matches(hand) {
    if (!filter) return true;
    const p = byHand.get(hand) || byHand.get(hand.slice(2) + hand.slice(0, 2));
    const all = filter.clauses || [];
    const inc = all.filter((c) => !c.exclude);
    if (inc.length && !inc.some((c) => one(c, hand, p))) return false;
    return !all.some((c) => c.exclude && one(c, hand, p));
  }

  const actorKey = () => (data?.player === 'OOP' ? 'oop' : data?.player === 'IP' ? 'ip' : null);

  function draw() {
    if (!data) return;
    if (tab === 'equity') return drawGraph();
    if (tab === 'buckets') return drawBuckets();
    if (tab === 'hands') return drawHands();
    if (tab === 'blockers') return drawBlockers();
    return drawSummary();
  }

  // ---------- summary ----------
  function drawSummary() {
    const adv = data.advantage || {};
    const row = (label, key, title) => {
      const o = adv[key]?.oop; const i = adv[key]?.ip;
      return h('tr', { title },
        h('td', null, label),
        h('td', { class: 'num' }, fmt.pct1(o)), h('td', { class: 'num' }, fmt.pct1(i)),
        h('td', { class: 'st-vs' }, vsBar(o, i)));
    };
    clear(body,
      h('ul', { class: 'st-sum' }, (data.summary || []).map((s) => h('li', null, s))),
      h('table', { class: 'tbl st-adv' },
        h('thead', null, h('tr', null, h('th', null, ''), h('th', { class: 'num' }, h('span', { class: 'sw st-oop' }), 'OOP'), h('th', { class: 'num' }, h('span', { class: 'sw st-ip' }), 'IP'), h('th', null, ''))),
        h('tbody', null,
          row('Equity', 'equity', 'Average equity of each range against the other (range advantage)'),
          row(`Nutted (≥ ${Math.round((adv.nut_equity ?? 0.9) * 100)}% equity)`, 'nut_share', 'Share of each range with nut-like equity (nut advantage)'),
          row(`Strong (≥ ${Math.round((thresholds[0] ?? 0.75) * 100)}%)`, 'strong_share', 'Share of each range in the strongest bucket'),
          valuesRow('EV', 'ev', 'Each range\'s EV from this node (postflop_node; theta counts chips put in since the start of the spot as spent)'),
          valuesRow('EQR', 'eqr', 'Equity realisation: EV as a share of the pot / (EQ x P), P the pot as GTO Wizard counts it (the street\'s starting pot plus your chips on it plus your chips when you last decided; facing a bet, your chips twice, so the bet still to call is left out); 100% realises exactly the equity. Decisions only.'))),
      h('p', { class: 'small faint' }, 'Equity: against the other range at this node, by showdown (no further betting). Shares are of the combos that reach the node.'));
  }

  /** A row of the node's range values (postflop_node players.*.values), when the node report has them. From the
   * study answer of this very node (postflop_study carries them since 2026-12-17), so a card node shows its own
   * values, not the last decision's; the page's node only for an older server. */
  function valuesRow(label, key, title) {
    const v = (who) => (data?.players?.[who]?.values ?? node?.players?.[who]?.values)?.[key];
    if (v('oop') == null && v('ip') == null) return null;
    const f = (x) => (key === 'ev' ? fmt.num(x, 2) : fmt.pct(x));
    return h('tr', { title }, h('td', null, label), h('td', { class: 'num' }, f(v('oop'))), h('td', { class: 'num' }, f(v('ip'))), h('td', null));
  }

  function vsBar(o, i) {
    if (o == null || i == null) return null;
    const t = o + i || 1;
    return h('span', { class: 'st-vsbar' }, h('span', { class: 'st-oop', style: { width: `${(o / t) * 100}%` } }), h('span', { class: 'st-ip', style: { width: `${(i / t) * 100}%` } }));
  }

  // ---------- equity graph ----------
  function drawGraph() {
    const W = 560; const H = 240; const L = 40; const R = 12; const T = 10; const B = 28;
    const pw = W - L - R; const ph = H - T - B;
    const series = ['oop', 'ip'].map((who) => {
      let pts = (data.players[who]?.curve || []).filter((p) => (curveKind === 'equity' ? p.equity != null : p.ev != null));
      if (curveKind === 'ev') {
        pts = [...pts].sort((a, b) => b.ev - a.ev);
        const tot = pts.reduce((s, p) => s + p.weight, 0) || 1;
        let cum = 0;
        pts = pts.map((p) => { const x = (cum + p.weight / 2) / tot; cum += p.weight; return { ...p, x }; });
      }
      return { who, pts };
    });
    const vals = series.flatMap((s) => s.pts.map((p) => (curveKind === 'equity' ? p.equity : p.ev)));
    let lo = 0; let hi = 1;
    if (curveKind === 'ev') { lo = Math.min(0, ...vals); hi = Math.max(0.01, ...vals); const pad = (hi - lo) * 0.05; lo -= pad; hi += pad; }
    const X = (x) => L + x * pw;
    const Y = (v) => T + (1 - (v - lo) / (hi - lo || 1)) * ph;
    const s = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'st-graph', role: 'img', 'aria-label': `${curveKind === 'equity' ? 'Equity' : 'EV'} of each combo against the share of the range, OOP and IP` });
    // grid and axes (recessive)
    const ticks = curveKind === 'equity' ? [0, 0.25, 0.5, 0.75, 1] : niceTicks(lo, hi);
    for (const t of ticks) {
      s.append(svg('line', { x1: L, x2: W - R, y1: Y(t), y2: Y(t), class: t === 0 && curveKind === 'ev' ? 'st-axis' : 'st-grid' }));
      const lab = svg('text', { x: L - 6, y: Y(t) + 3, class: 'st-tick', 'text-anchor': 'end' });
      lab.textContent = curveKind === 'equity' ? `${Math.round(t * 100)}%` : fmt.num(t, Math.abs(hi - lo) < 5 ? 1 : 0);
      s.append(lab);
    }
    for (const t of [0, 0.25, 0.5, 0.75, 1]) {
      const lab = svg('text', { x: X(t), y: H - 10, class: 'st-tick', 'text-anchor': t === 0 ? 'start' : t === 1 ? 'end' : 'middle' });
      lab.textContent = `${Math.round(t * 100)}%`;
      s.append(lab);
    }
    const xl = svg('text', { x: L + pw / 2, y: H - 0.5, class: 'st-tick', 'text-anchor': 'middle' });
    xl.textContent = 'share of the range (best hands first)';
    s.append(xl);
    for (const { who, pts } of series) {
      if (!pts.length) continue;
      const v = (p) => (curveKind === 'equity' ? p.equity : p.ev);
      // a step line from x=0 to 1
      let d = `M${X(0).toFixed(1)},${Y(v(pts[0])).toFixed(1)}`;
      const tot = pts.reduce((a, p) => a + p.weight, 0) || 1;
      let cum = 0;
      for (const p of pts) { cum += p.weight; d += `H${X(cum / tot).toFixed(1)}V${Y(v(p)).toFixed(1)}`; }
      s.append(svg('path', { d, class: `st-line st-${who}` }));
      const last = pts[pts.length - 1];
      const lab = svg('text', { x: X(0) + 4, y: Y(v(pts[0])) + (who === 'oop' ? -5 : 12), class: 'st-dlabel' });
      lab.textContent = who.toUpperCase();
      s.append(lab);
      void last;
    }
    // hover: crosshair + tooltip
    const cross = svg('line', { y1: T, y2: T + ph, class: 'st-cross', visibility: 'hidden' });
    const dots = series.map(({ who }) => svg('circle', { r: 4, class: `st-dot st-${who}`, visibility: 'hidden' }));
    s.append(cross, ...dots);
    const tip = h('div', { class: 'st-tip', hidden: true });
    const wrap = h('div', { class: 'st-graphwrap' }, s, tip);
    const hit = svg('rect', { x: L, y: T, width: pw, height: ph, fill: 'transparent' });
    s.append(hit);
    const pick = (pts, x) => { let lo2 = 0; let hi2 = pts.length - 1; while (lo2 < hi2) { const m = (lo2 + hi2) >> 1; if (pts[m].x < x) lo2 = m + 1; else hi2 = m; } return pts[Math.max(0, Math.min(pts.length - 1, lo2))]; };
    hit.addEventListener('pointermove', (e) => {
      const r = s.getBoundingClientRect();
      const x = Math.max(0, Math.min(1, ((e.clientX - r.left) / r.width * W - L) / pw));
      cross.setAttribute('x1', X(x)); cross.setAttribute('x2', X(x)); cross.setAttribute('visibility', 'visible');
      const rows = [];
      series.forEach(({ who, pts }, k) => {
        if (!pts.length) { dots[k].setAttribute('visibility', 'hidden'); return; }
        const p = pick(pts, x);
        const v = curveKind === 'equity' ? p.equity : p.ev;
        dots[k].setAttribute('cx', X(x)); dots[k].setAttribute('cy', Y(v)); dots[k].setAttribute('visibility', 'visible');
        rows.push(h('div', { class: 'st-tiprow' }, h('span', { class: `sw st-${who}` }), h('b', null, who.toUpperCase()), ` ${p.hand} · ${p.class} · ${label(p.made)}`, h('span', { class: 'num' }, ` eq ${fmt.pct1(p.equity)} · EV ${fmt.num(p.ev, 2)}`)));
      });
      clear(tip, h('div', { class: 'faint' }, `Top ${fmt.pct(x)} of the range`), rows);
      tip.hidden = false;
      const px = (X(x) / W) * r.width;
      tip.style.left = `${Math.min(px + 12, r.width - 260)}px`;
    });
    hit.addEventListener('pointerleave', () => { cross.setAttribute('visibility', 'hidden'); dots.forEach((d) => d.setAttribute('visibility', 'hidden')); tip.hidden = true; });
    const kind = segmented([['equity', 'Equity'], ['ev', 'EV']], curveKind, (v) => { curveKind = v; drawGraph(); }, { label: 'Graph shows', small: true });
    clear(body, h('div', { class: 'st-graphhead' }, kind, h('span', { class: 'st-legend' }, h('span', { class: 'sw st-oop' }), `OOP ${fmt.pct1(data.advantage?.equity?.oop)}`, h('span', { class: 'sw st-ip', style: { marginLeft: '12px' } }), `IP ${fmt.pct1(data.advantage?.equity?.ip)}`)),
      wrap,
      h('p', { class: 'small faint' }, curveKind === 'equity' ? 'Each combo\'s equity against the other range, best first; the x axis is the share of the range (by weight). A curve above the other at the left: more strong hands.' : `Each combo's EV (${data.ev_units === 'payout' ? 'payout units' : 'bb'}) at this node, best first.`));
  }

  // ---------- buckets and categories ----------
  function stratBar(strategy) {
    if (!strategy) return null;
    return h('span', { class: 'st-strat', title: deco.map((a) => `${a.label} ${fmt.pct(strategy[a.index])}`).join(' · ') },
      deco.map((a) => (strategy[a.index] > 0.001 ? h('span', { style: { width: `${strategy[a.index] * 100}%`, background: a.color } }) : null)));
  }

  function table(rows, kind, { extra } = {}) {
    const actor = actorKey();
    const head = h('tr', null, h('th', null, kind === 'bucket' ? 'Bucket' : kind === 'draw' ? 'Draw' : 'Hand'),
      h('th', { class: 'num' }, h('span', { class: 'sw st-oop' }), 'OOP'), h('th', { class: 'num' }, h('span', { class: 'sw st-ip' }), 'IP'),
      actor ? h('th', null, `${data.player} strategy`) : null,
      actor ? deco.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))) : null,
      h('th', { class: 'num' }, 'Equity'));
    const trs = rows.map((r) => {
      const cl = clauses.find((c) => c.kind === kind && c.name === r.name);
      const on = !!cl;
      const mine = r[actor];
      const tr = h('tr', { class: `st-row${on ? (cl.exclude ? ' off' : ' on') : ''}${!(mine?.combos > 0) && actor ? ' zero' : ''}`, tabindex: 0, title: actor ? `Click: show these ${data.player} combos on the grid (with other rows: any of them). Shift-click: leave them out. Hover: preview.` : '' },
        h('td', null, r.label),
        h('td', { class: 'num' }, r.oop ? fmt.pct1(r.oop.share) : '–'),
        h('td', { class: 'num' }, r.ip ? fmt.pct1(r.ip.share) : '–'),
        actor ? h('td', { class: 'st-stratcell' }, stratBar(mine?.strategy)) : null,
        actor ? deco.map((a) => h('td', { class: 'num' }, mine?.strategy ? fmt.pct(mine.strategy[a.index]) : '')) : null,
        h('td', { class: 'num' }, fmt.pct1(mine?.equity ?? r.oop?.equity)));
      const clause = { kind, name: r.name, label: r.label, lo: r.lo, hi: r.hi };
      const act = (ex) => { if (actor && mine?.combos > 0) setFilter(clause, ex); };
      tr.addEventListener('click', (e) => act(e.shiftKey || e.altKey));
      tr.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); act(e.shiftKey || e.altKey); } });
      tr.addEventListener('mouseenter', () => { if (actor && mine?.combos > 0) setPreview(clause); });
      tr.addEventListener('mouseleave', () => setPreview(null));
      return tr;
    });
    return h('div', { class: 'st-tblwrap' }, h('table', { class: 'tbl st-tbl' }, h('thead', null, head), h('tbody', null, trs)), extra);
  }

  function merge(listOf) {
    const out = new Map();
    for (const who of ['oop', 'ip']) {
      for (const r of listOf(data.players[who]) || []) {
        if (!out.has(r.name)) out.set(r.name, { name: r.name, label: r.label ?? r.name, lo: r.lo, hi: r.hi });
        out.get(r.name)[who] = r;
      }
    }
    return [...out.values()];
  }

  function drawBuckets() {
    const rows = merge((p) => p.buckets);
    const input = h('input', { type: 'text', class: 'mono', value: thresholds.map((x) => Math.round(x * 100)).join(','), style: { width: '120px' }, 'aria-label': 'Bucket thresholds (% equity)' });
    const apply = h('button', { type: 'button', class: 'btn sm' }, 'Apply');
    apply.addEventListener('click', () => {
      const t = input.value.split(/[,\s]+/).map(Number).filter((x) => x > 0 && x < 100).map((x) => x / 100).sort((a, b) => b - a);
      if (!t.length) { toast('Enter thresholds such as 75,50,25', 'error'); return; }
      thresholds = t; store.set('study.buckets', t);
      if (clauses.some((c) => c.kind === 'bucket')) { clauses = clauses.filter((c) => c.kind !== 'bucket'); filter = summary(); drawFilter(); onFilter?.(filter); }
      reload?.();
    });
    clear(body, table(rows, 'bucket'),
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'small muted' }, 'Thresholds (% equity)'), input, apply),
      h('p', { class: 'small faint' }, 'Each combo\'s equity against the other range at this node. Click a bucket to see only its combos on the grid.'));
  }

  function drawHands() {
    const made = merge((p) => p.categories?.made);
    const draws = merge((p) => p.categories?.draws);
    const suitBtn = (sc, glyph) => {
      const c = clauses.find((x) => x.kind === 'suit' && x.name === sc);
      const clause = { kind: 'suit', name: sc, label: `holds ${glyph}` };
      const b = h('button', { type: 'button', class: `btn sm s-${sc}`, 'aria-pressed': String(!!c), title: `Combos holding a ${glyph}: click to show, shift-click to leave out` }, c?.exclude ? `no ${glyph}` : glyph);
      b.addEventListener('click', (e) => setFilter(clause, e.shiftKey || e.altKey));
      b.addEventListener('mouseenter', () => setPreview(clause));
      b.addEventListener('mouseleave', () => setPreview(null));
      return b;
    };
    clear(body,
      h('div', { class: 'row', style: { alignItems: 'center', gap: '4px', marginBottom: '6px' } }, h('span', { class: 'small muted' }, 'Suits'), [['s', '♠'], ['h', '♥'], ['d', '♦'], ['c', '♣']].map(([sc, g]) => suitBtn(sc, g))),
      h('div', { class: 'small muted' }, 'Made hands (what the hole cards add)'), table(made, 'made'),
      draws.length ? [h('div', { class: 'small muted', style: { marginTop: '8px' } }, 'Draws (a hand can have several)'), table(draws, 'draw')] : null,
      h('p', { class: 'small faint' }, 'Click rows to see only those combos on the grid (any of them), shift-click to leave rows out, hover to preview. Top pair kickers: top = the best unseen rank, good = the 2nd or 3rd best.'));
  }

  // ---------- blockers ----------
  // For each card the player to act could hold: how much of the other range it removes, and how the
  // player's hands holding it play against the whole range (aggressive share), from the node's
  // per-combo data (postflop_node with hands).
  let node = null;
  function drawBlockers() {
    const hands = (node?.hands || []).filter((x) => x.weight > 0);
    const opp = node?.player === 'OOP' ? 'ip' : 'oop';
    const oppRange = node?.players?.[opp]?.range;
    if (!hands.length || !Array.isArray(oppRange)) { clear(body, h('p', { class: 'small muted' }, 'Blockers need a decision of a solved spot.')); return; }
    const aggr = deco.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin').map((a) => a.index);
    const passive = deco.filter((a) => a.kind === 'check' || a.kind === 'call').map((a) => a.index);
    const fold = deco.filter((a) => a.kind === 'fold').map((a) => a.index);
    const share = (list) => { let w = 0; const f = [0, 0, 0]; for (const x of list) { w += x.weight; for (const [k, idx] of [[0, aggr], [1, passive], [2, fold]]) for (const i of idx) f[k] += x.weight * (x.strategy?.[i] ?? 0); } return w > 0 ? f.map((v) => v / w) : null; };
    const base = share(hands);
    let oppTotal = 0;
    const oppByCard = new Array(52).fill(0);
    for (let hi = 1; hi < 52; hi++) for (let lo = 0; lo < hi; lo++) { const r = Number(oppRange[(hi * (hi - 1)) / 2 + lo]) || 0; if (!r) continue; oppTotal += r; oppByCard[hi] += r; oppByCard[lo] += r; }
    const board = String(node.board || '').match(/[2-9TJQKA][shdc]/gi) || [];
    const RANKS = 'AKQJT98765432';
    const cardIdx = (r, sc) => '23456789TJQKA'.indexOf(r) * 4 + 'cdhs'.indexOf(sc);
    let maxD = 1e-9;
    const cells = [];
    for (const r of RANKS) {
      for (const sc of ['s', 'h', 'd', 'c']) {
        const card = r + sc;
        const onBoard = board.some((b) => b[0].toUpperCase() === r && b[1].toLowerCase() === sc);
        const mine = onBoard ? [] : hands.filter((x) => x.hand.slice(0, 2) === card || x.hand.slice(2, 4) === card);
        const sh = share(mine);
        const d = sh && base ? sh[0] - base[0] : null;
        if (d != null) maxD = Math.max(maxD, Math.abs(d));
        cells.push({ card, onBoard, sh, d, combos: mine.reduce((a, x) => a + x.weight, 0), removed: oppTotal > 0 ? oppByCard[cardIdx(r, sc)] / oppTotal : 0 });
      }
    }
    const color = (d) => {
      if (d == null) return null;
      const t = Math.min(1, Math.abs(d) / maxD);
      return d >= 0 ? `rgba(176, 87, 74, ${(0.12 + 0.55 * t).toFixed(2)})` : `rgba(165, 201, 162, ${(0.15 + 0.6 * t).toFixed(2)})`;
    };
    const grid = h('div', { class: 'st-blk', role: 'table', 'aria-label': 'Blockers by card' },
      h('span', { class: 'st-blk-h' }), ['♠', '♥', '♦', '♣'].map((g, i) => h('span', { class: `st-blk-h s-${'shdc'[i]}` }, g)),
      [...RANKS].flatMap((r, ri) => [h('span', { class: 'st-blk-h' }, r), cells.slice(ri * 4, ri * 4 + 4).map((c) => h('span', {
        class: `st-blk-c${c.onBoard ? ' board' : ''}`, style: c.d != null ? { background: color(c.d) } : null,
        title: c.onBoard ? `${c.card} is on the board` : c.sh ? `Holding ${c.card} (${fmt.combos(c.combos)} combos): bets or raises ${fmt.pct1(c.sh[0])} (range ${fmt.pct1(base[0])}), checks or calls ${fmt.pct1(c.sh[1])}${fold.length ? `, folds ${fmt.pct1(c.sh[2])}` : ''}. It removes ${fmt.pct1(c.removed)} of ${opp.toUpperCase()}'s range.` : `No ${node.player} combo holds ${c.card}`,
      }, c.onBoard ? '·' : c.d == null ? '' : fmt.signed(c.d * 100, 0), h('small', null, c.onBoard ? '' : fmt.pct(c.removed))))]));
    clear(body, grid,
      h('p', { class: 'small faint' }, `Each card ${node.player} could hold: the big number is how much more (red) or less (green) often its combos bet or raise than the whole range, in points; the small one is the share of ${opp.toUpperCase()}'s range the card removes. Hover for the full mix.`));
  }

  let reload = null;
  return {
    /** The node with its hands (postflop_node hands: true), for the Blockers tab. */
    setNode(n) { node = n; if (tab === 'blockers' && data) drawBlockers(); if (tab === 'summary' && data) drawSummary(); },
    el,
    load: (handle, path, d) => { reload = () => load(handle, path, d); return load(handle, path, d); },
    matches,
    get filter() { return filter; },
    clearFilter: () => { if (filter) setFilter(null); },
  };
}

const LABELS = new Map();
function label(name) {
  return LABELS.get(name) || String(name || '').replace(/_/g, ' ');
}

function niceTicks(lo, hi) {
  const span = hi - lo || 1;
  const step = 10 ** Math.floor(Math.log10(span / 4));
  const m = [1, 2, 5, 10].find((k) => span / (k * step) <= 5) * step;
  const out = [];
  for (let t = Math.ceil(lo / m) * m; t <= hi + 1e-9; t += m) out.push(Math.round(t / m) * m);
  return out;
}
