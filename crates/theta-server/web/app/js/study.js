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

import { run } from '../../js/api.js';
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
  let filter = null; // { kind: 'bucket'|'made'|'draw'|'group', name, label, lo?, hi? }
  let byHand = new Map(); // hand -> curve point of the player to act
  let thresholds = store.get('study.buckets', [0.75, 0.5, 0.25]);
  let req = 0;

  const body = h('div', { class: 'st-body' });
  const tabs = segmented([['summary', 'Summary'], ['equity', 'Equity graph'], ['buckets', 'Buckets'], ['hands', 'Hand categories']], tab, (v) => { tab = v; store.set('study.tab', v); draw(); }, { label: 'Study view', small: true });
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

  function setFilter(f) {
    filter = f && filter && f.kind === filter.kind && f.name === filter.name ? null : f;
    drawFilter();
    draw();
    onFilter?.(filter);
  }
  function drawFilter() {
    clear(filterEl, filter ? h('button', { type: 'button', class: 'pill accent', title: 'Show every combo again', onclick: () => setFilter(null) }, `Grid: ${filter.label} ×`) : null);
  }

  /** Does a combo (Pio name "AhKh") pass the active filter? */
  function matches(hand) {
    if (!filter) return true;
    const p = byHand.get(hand) || byHand.get(hand.slice(2) + hand.slice(0, 2));
    if (!p) return false;
    if (filter.kind === 'made') return p.made === filter.name;
    if (filter.kind === 'draw') return (p.draws || []).includes(filter.name);
    if (filter.kind === 'bucket') return p.equity != null && p.equity >= filter.lo && (filter.hi >= 1 ? true : p.equity < filter.hi);
    return true;
  }

  const actorKey = () => (data?.player === 'OOP' ? 'oop' : data?.player === 'IP' ? 'ip' : null);

  function draw() {
    if (!data) return;
    if (tab === 'equity') return drawGraph();
    if (tab === 'buckets') return drawBuckets();
    if (tab === 'hands') return drawHands();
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
          row(`Strong (≥ ${Math.round((thresholds[0] ?? 0.75) * 100)}%)`, 'strong_share', 'Share of each range in the strongest bucket'))),
      h('p', { class: 'small faint' }, 'Equity: against the other range at this node, by showdown (no further betting). Shares are of the combos that reach the node.'));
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
      const on = filter && filter.kind === kind && filter.name === r.name;
      const mine = r[actor];
      const tr = h('tr', { class: `st-row${on ? ' on' : ''}${!(mine?.combos > 0) && actor ? ' zero' : ''}`, tabindex: 0, title: actor ? `Show only these ${data.player} combos on the grid` : '' },
        h('td', null, r.label),
        h('td', { class: 'num' }, r.oop ? fmt.pct1(r.oop.share) : '–'),
        h('td', { class: 'num' }, r.ip ? fmt.pct1(r.ip.share) : '–'),
        actor ? h('td', { class: 'st-stratcell' }, stratBar(mine?.strategy)) : null,
        actor ? deco.map((a) => h('td', { class: 'num' }, mine?.strategy ? fmt.pct(mine.strategy[a.index]) : '')) : null,
        h('td', { class: 'num' }, fmt.pct1(mine?.equity ?? r.oop?.equity)));
      const act = () => { if (actor && mine?.combos > 0) setFilter({ kind, name: r.name, label: r.label, lo: r.lo, hi: r.hi }); };
      tr.addEventListener('click', act);
      tr.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); act(); } });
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
      if (filter?.kind === 'bucket') setFilter(null);
      reload?.();
    });
    clear(body, table(rows, 'bucket'),
      h('div', { class: 'row', style: { alignItems: 'center' } }, h('span', { class: 'small muted' }, 'Thresholds (% equity)'), input, apply),
      h('p', { class: 'small faint' }, 'Each combo\'s equity against the other range at this node. Click a bucket to see only its combos on the grid.'));
  }

  function drawHands() {
    const made = merge((p) => p.categories?.made);
    const draws = merge((p) => p.categories?.draws);
    clear(body,
      h('div', { class: 'small muted' }, 'Made hands (what the hole cards add)'), table(made, 'made'),
      draws.length ? [h('div', { class: 'small muted', style: { marginTop: '8px' } }, 'Draws (a hand can have several)'), table(draws, 'draw')] : null,
      h('p', { class: 'small faint' }, 'Click a row to see only those combos on the grid. Top pair kickers: top = the best unseen rank, good = the 2nd or 3rd best.'));
  }

  let reload = null;
  return {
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
