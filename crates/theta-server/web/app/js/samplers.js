// theta app: Node details of a full-tree (Monte Carlo) hand, ported from Classic: two samplers
// that run as server jobs on all cores, their tables filling while they run; Stop keeps what was
// sampled.
//   Line EV sampling  hands that reach a decision are dealt and played out by the solved
//                     strategies: each line's share and EV (avg, min, max, SD), and HRC's stats
//                     (PFR, VPIP, WTSD, AF, AFq, c-bet, …)          (job line_stats; pause / resume
//                     with line_stats_control)
//   Bunching          what the preflop actions say about the cards left in the deck: per step of
//                     the line, the range, samples passed, unknown cards, the rank distribution
//                     and the card density                          (job bunching)

import { SOLVER } from './defaults.js';
import { run as call } from './api.js';
import { h, clear, field, num, select, segmented, button, runJob, progressBar, fmt, showProblem } from './ui.js';
import { argumentsOf } from './refusals.js';
import { decisionOf, defaultAction, actionSelect, handPathOf, nodeRef, lineText, subtreeOf, boardField, cardsNeeded, STREET_NAMES, workDialog, chipEv } from './handkit.js';
import { joinPath as childPath } from './hand.js';
import { settings, displayArg } from './settings.js';

let sessions = 0;

/** Start / Pause / Stop, a progress bar and a status line around one sampling job. */
function sampler({ startLabel, again, operation, args, onResult, pausable = false }) {
  const pb = progressBar();
  pb.el.hidden = true;
  const status = h('span', { class: 'small muted', role: 'status' });
  const err = h('p', { class: 'err', role: 'alert', hidden: true });
  let job = null;
  let session = null;
  let paused = false;
  let pinged = 0;
  let closed = false;
  const startBtn = button(startLabel, () => go(), { kind: 'primary sm' });
  const pauseBtn = button('Pause', async () => {
    if (!job || !session) return;
    const want = paused ? 'resume' : 'pause';
    pauseBtn.disabled = true;
    try { await call('line_stats_control', { session, action: want }); paused = want === 'pause'; pauseBtn.querySelector('span').textContent = paused ? 'Resume' : 'Pause'; } catch { /* over already */ }
    setTimeout(() => { if (job) pauseBtn.disabled = false; }, 500);
  }, { kind: 'sm', title: 'Pause: what has been sampled stays; Resume adds hands to it' });
  pauseBtn.hidden = !pausable;
  pauseBtn.disabled = true;
  const stopBtn = button('Stop', () => { stopBtn.disabled = true; status.textContent = 'Stopping…'; job?.cancel(); }, { kind: 'sm', ico: 'stop', title: 'Stop; what has been sampled is kept' });
  stopBtn.disabled = true;
  async function go() {
    if (job) return;
    err.hidden = true;
    let request;
    try { request = await argumentsOf(err, args); } catch (e) { showProblem(err, e); return; }
    if (pausable) { session = `app-linestats-${Date.now()}-${++sessions}`; request.session = session; paused = false; pinged = Date.now(); pauseBtn.disabled = false; }
    startBtn.disabled = true;
    stopBtn.disabled = false;
    pb.el.hidden = false;
    pb.set(0, 'Starting…');
    const t0 = Date.now();
    job = runJob(operation, request, (p) => {
      if (closed) return;
      pb.set(p.fraction ?? (p.paused ? 1 : null), `${p.paused ? 'Paused, ' : ''}${p.status || ''}${p.deals_per_second && !p.paused ? `, ${fmt.num(p.deals_per_second / 1000, 0)}k/s` : ''}`);
      if (pausable && Date.now() - pinged > 20000) { pinged = Date.now(); call('line_stats_control', { session, action: 'ping' }).catch(() => {}); }
      if (p.partial) onResult(p.partial, true);
    });
    try {
      const result = await job.promise;
      if (closed) return;
      onResult(result, false);
      status.textContent = `${result.cancelled ? 'Stopped' : 'Finished'} after ${fmt.num((Date.now() - t0) / 1000, 1)} s.`;
      startBtn.querySelector('span').textContent = again;
    } catch (e) {
      if (!closed) { showProblem(err, e); status.textContent = ''; }
    } finally {
      job = null;
      session = null;
      startBtn.disabled = false;
      stopBtn.disabled = true;
      pauseBtn.disabled = true;
      pauseBtn.querySelector('span').textContent = 'Pause';
      pb.el.hidden = true;
    }
  }
  return {
    el: h('div', { class: 'ht-sampler' }, h('div', { class: 'row' }, startBtn, pauseBtn, stopBtn, status), pb.el, err),
    start: go,
    running: () => !!job,
    dispose() { closed = true; job?.cancel(); },
  };
}

// ---------- Line EV sampling ----------

const STAT_ROWS = [['cbet', 'C-bet'], ['fold_to_cbet', 'Fold to c-bet'], ['check_raise', 'Check-raise'], ['donk', 'Donk'], ['probe', 'Probe']];
const share = (x, dg = 0) => (x == null ? '–' : `${(x * 100).toFixed(dg)}%`);
const factor = (x) => (x == null ? '–' : x.toFixed(2));

function lineStatsTab(ctx) {
  const d = decisionOf(ctx);
  const seats = ctx.seats;
  const action = defaultAction(ctx, d.acts);
  const choices = [];
  for (const a of d.acts) {
    const child = childPath(ctx.path, a.token);
    const next = ctx.last.nodes.get(child);
    if (next) choices.push([child, `${seats[next.player]} after ${lineText(ctx, ctx.path, a.index)} (${STREET_NAMES[next.street ?? 0]})`]);
  }
  choices.push([ctx.path, `${seats[d.node.player]} at this decision: ${lineText(ctx)} (${STREET_NAMES[d.street]})`]);
  const firstChild = childPath(ctx.path, d.acts[action].token);
  const node = select(choices, choices.some((c) => c[0] === firstChild) ? firstChild : ctx.path, null, { label: 'Decision' });
  const nodeOf = () => ctx.last.nodes.get(node.value);
  const amount = select([['stopped', 'Until stopped'], ['hands', 'A number of hands']], 'hands', null, { label: 'How long' });
  const hands = num(SOLVER.statHands, { int: true, min: 1, step: 1, label: 'Hands' });
  const unit = select([['table_equity', 'Big blinds, or % of the table\'s equity'], ['regular_prizes', 'Big blinds, or % of the regular prizes'], ['base', 'Chips or prize money']], displayArg(), null, { label: 'Display unit' });
  if (chipEv(ctx)) unit.value = 'table_equity';
  const player = select(seats.map((s, i) => [i, s]), d.node.player, null, { label: 'Player' });
  const scope = select([['', 'All actions']], '', null, { label: 'Stats scope' });
  const fixed = subtreeOf(ctx)?.board || '';
  const board = boardField({ value: ctx.board || fixed });
  const boardHint = h('small', { class: 'fld-h' });
  const results = h('div', { class: 'ht-results' }, h('p', { class: 'small muted' }, 'Start: hands that reach the decision are dealt and played out by the solved strategies.'));
  let last = null;
  const syncAmount = () => { hands.hidden = amount.value !== 'hands'; };
  amount.addEventListener('change', syncAmount);
  syncAmount();
  function syncNode() {
    const n = nodeOf();
    player.value = String(n.player);
    clear(scope, h('option', { value: '' }, 'All actions'), ...n.actions.map((a, i) => h('option', { value: i }, `When ${seats[n.player]} ${a.action}`)));
    const need = cardsNeeded(n.street ?? 0);
    boardHint.textContent = fixed ? 'The postflop calculation\'s board; later cards can be added.' : need ? `On the ${STREET_NAMES[n.street]}: at least ${need} cards.` : 'Optional before the flop: restricts the run-outs to this board.';
    last = null;
    clear(results, h('p', { class: 'small muted' }, 'Start: hands that reach the decision are dealt and played out by the solved strategies.'));
  }
  function draw() {
    if (!last) return;
    const r = last;
    const p = Number(player.value);
    const s = scope.value === '' ? null : Number(scope.value);
    const actor = r.seats[r.player];
    const cell = (v) => h('td', { class: 'num' }, v == null ? '–' : fmt.num(v, 3));
    const row = (label, shareText, sum, cls) => h('tr', { class: cls || null }, h('td', null, label), h('td', { class: 'num' }, shareText), h('td', { class: 'num' }, fmt.num(sum?.n, 0)), cell(sum?.avg), cell(sum?.min), cell(sum?.max), cell(sum?.sd));
    const table = h('table', { class: 'tbl' },
      h('caption', { class: 'small muted' }, `Results of ${r.seats[p]} in ${r.unit}${r.board ? `, run-outs on ${r.board}` : ''}`),
      h('thead', null, h('tr', null, ['Line', 'Share', 'Samples', 'EV avg', 'Min', 'Max', 'SD'].map((t, i) => h('th', { class: i ? 'num' : null }, t)))),
      h('tbody', null, row(`${actor} overall`, '100%', r.results[p], 'ht-total'), (r.actions || []).map((a) => row(`${actor} ${a.label}`, share(a.share, 2), a.results[p]))));
    const st = (s == null ? r.stats : r.actions[s].stats)[p];
    const streets = (label, values, f) => h('tr', null, h('td', null, label), (values || [null, null, null, null]).map((v) => h('td', { class: 'num' }, f(v))));
    const stats = h('table', { class: 'tbl' },
      h('caption', { class: 'small muted' }, `${r.seats[p]} stats, ${s == null ? 'all actions' : `when ${actor} ${r.actions[s].label}`} (${fmt.num(st.hands, 0)} hands; HRC's definitions)`),
      h('thead', null, h('tr', null, h('th', null, 'Stat'), ['Overall', 'Flop', 'Turn', 'River'].map((t) => h('th', { class: 'num' }, t)))),
      h('tbody', null,
        h('tr', null, h('td', null, 'PFR'), h('td', { class: 'num' }, share(st.pfr, 1)), h('td', { colspan: 3 })),
        h('tr', null, h('td', null, 'VPIP'), h('td', { class: 'num' }, share(st.vpip, 1)), h('td', { colspan: 3 })),
        h('tr', null, h('td', null, 'WTSD'), h('td', { class: 'num' }, share(st.wtsd, 1)), h('td', { colspan: 3 })),
        streets('AF', st.af, factor), streets('AFq', st.afq, share), STAT_ROWS.map(([k, l]) => streets(l, st[k], share))));
    clear(results, h('div', { class: 'ht-scroll' }, table), h('div', { class: 'ht-scroll' }, stats));
  }
  const run = sampler({
    startLabel: 'Start sampling', again: 'Sample again', operation: 'line_stats', pausable: true,
    async args() {
      const n = nodeOf();
      const count = amount.value === 'hands' ? Number(hands.value) : 0;
      if (amount.value === 'hands' && (!Number.isInteger(count) || count < 1)) throw new Error('Hands: a whole number of at least 1.');
      const cards = board.get();
      if (cardsNeeded(n.street ?? 0) > cards.length / 2) throw new Error(`Choose a board of at least ${cardsNeeded(n.street)} cards: the decision is on the ${STREET_NAMES[n.street]}.`);
      const req = { path: handPathOf(ctx), node: nodeRef(n.path), hands: count, display: unit.value, threads: settings.get('threads') || 0 };
      if (cards && cards !== fixed) req.board = cards;
      return req;
    },
    onResult(result) { last = result; draw(); },
  });
  node.addEventListener('change', syncNode);
  player.addEventListener('change', draw);
  scope.addEventListener('change', draw);
  syncNode();
  const el = h('div', { class: 'ht-tab' },
    field('Decision', node),
    h('div', { class: 'grid4' }, field('Sample', h('span', { class: 'row' }, amount, hands)), field('Display unit', unit), field('Player', player), field('Stats scope', scope)),
    field('Board', h('span', null, board.el, boardHint)), run.el, results);
  return { el, dispose: run.dispose };
}

// ---------- Bunching ----------

const RANK_NAMES = { 2: 'Deuces', 3: 'Threes', 4: 'Fours', 5: 'Fives', 6: 'Sixes', 7: 'Sevens', 8: 'Eights', 9: 'Nines', T: 'Tens', J: 'Jacks', Q: 'Queens', K: 'Kings', A: 'Aces' };
const NS = 'http://www.w3.org/2000/svg';
const svg = (tag, attrs = {}, txt) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs || {})) if (v != null) e.setAttribute(k, v); if (txt != null) e.textContent = txt; return e; };

function barChart({ label, bars, baseline = null, ticks, tickText, readout }) {
  const W = 560;
  const H = 200;
  const L = 46;
  const R = 12;
  const T = 14;
  const B = 26;
  const vals = bars.flatMap((b) => [b.value, b.base ?? b.value]);
  const lo = Math.min(0, ...vals.map((v) => v - (baseline ?? 0)));
  const hi = Math.max(0.0001, ...vals.map((v) => v - (baseline ?? 0)));
  const span = Math.max(Math.abs(lo), hi) * 1.15;
  const twoSided = baseline != null;
  const y = (v) => (twoSided ? T + ((span - v) / (2 * span)) * (H - T - B) : T + (1 - v / (hi * 1.1)) * (H - T - B));
  const s = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'ht-svg', role: 'img', 'aria-label': `${label}; the table has the numbers` });
  for (const t of ticks(span, hi)) {
    s.append(svg('line', { x1: L, x2: W - R, y1: y(t), y2: y(t), class: t === 0 ? 'ht-axis' : 'ht-grid' }), svg('text', { x: L - 6, y: y(t) + 3, 'text-anchor': 'end', class: 'ht-tick' }, tickText(t)));
  }
  const band = (W - L - R) / bars.length;
  bars.forEach((b, i) => {
    const x = L + i * band;
    const v = b.value - (baseline ?? 0);
    const y0 = y(0);
    const y1 = y(v);
    const parts = [svg('rect', { x: x + band * (b.base != null ? 0.16 : 0.2), width: band * (b.base != null ? 0.32 : 0.6), y: Math.min(y0, y1), height: Math.max(1, Math.abs(y1 - y0)), rx: 2, class: 'ht-bar ht-f0' })];
    if (b.base != null) parts.push(svg('rect', { x: x + band * 0.52, width: band * 0.32, y: y(b.base), height: Math.max(1, y(0) - y(b.base)), rx: 2, class: 'ht-bar base' }));
    const hit = svg('rect', { x, width: band, y: T, height: H - T - B, fill: 'transparent', tabindex: 0, 'aria-label': b.text }, null);
    hit.append(svg('title', null, b.text));
    const show = () => { readout.textContent = b.text; parts[0].classList.add('on'); };
    const hide = () => parts[0].classList.remove('on');
    hit.addEventListener('mouseenter', show); hit.addEventListener('focus', show);
    hit.addEventListener('mouseleave', hide); hit.addEventListener('blur', hide);
    s.append(...parts, hit, svg('text', { x: x + band / 2, y: H - 8, 'text-anchor': 'middle', class: 'ht-tick' }, b.label));
  });
  return s;
}

function bunchingTab(ctx) {
  const d = decisionOf(ctx);
  if (d.street > 0) return { el: h('p', { class: 'small muted' }, 'Bunching is for an action of a decision before the flop: it tells what the preflop actions say about the cards left in the deck.') };
  const actSel = actionSelect(d.acts, defaultAction(ctx, d.acts));
  const samples = num(SOLVER.bunchingSamples, { min: 1, step: 1, label: 'Samples' });
  const tbody = h('tbody');
  const table = h('table', { class: 'tbl' },
    h('thead', null, h('tr', null, h('th', null, 'Charts'), h('th', null, 'Player'), h('th', null, 'Action'),
      h('th', { class: 'num', title: 'Hand range of the action in the solved strategy' }, 'Range'),
      h('th', { class: 'num', title: 'Samples that matched the range of those tested' }, 'Matched'),
      h('th', { class: 'num', title: 'Samples that passed this step of all samples' }, 'Passed'),
      h('th', { class: 'num' }, 'Samples passed'),
      h('th', { class: 'num', title: 'Cards that no decision up to here looked at' }, 'Unknown cards'))), tbody);
  const charts = h('div', { class: 'ht-charts' }, h('p', { class: 'small muted' }, 'Run sampling to fill the charts.'));
  let last = null;
  let chosen = null;
  let rank = 12;
  const group = `bunch-${Date.now()}`;
  const exact = (density) => density.map((v, k) => v - (density[k + 1] ?? 0));
  function drawCharts() {
    clear(charts);
    if (!last) return;
    const step = last.steps[chosen ?? last.steps.length - 1];
    if (!step || !step.passed) { charts.append(h('p', { class: 'small muted' }, 'No sample has passed this action yet.')); return; }
    const ranks = last.ranks;
    const ra = h('p', { class: 'small', role: 'status' });
    const rb = h('p', { class: 'small', role: 'status' });
    const after = `${step.seat} ${step.action}`;
    const rankBars = step.remaining.map((v, i) => ({ label: ranks[i], value: v, text: `${RANK_NAMES[ranks[i]]}: ${v.toFixed(2)} left on average, ${fmt.signed(((v - step.baseline_remaining) / step.baseline_remaining) * 100, 1)}% against ${step.baseline_remaining.toFixed(2)} without bunching` }));
    const rankSel = select([...ranks].map((r, i) => [i, RANK_NAMES[r]]).reverse(), rank, (v) => { rank = Number(v); drawCharts(); }, { label: 'Rank of the density chart' });
    const aft = exact(step.density.map((row) => row[rank]));
    const base = exact(step.baseline_density);
    const densBars = aft.map((v, k) => ({ label: String(k), value: v, base: base[k], text: `${k} ${RANK_NAMES[ranks[rank]].toLowerCase()} left: ${(v * 100).toFixed(2)}% (without bunching ${(base[k] * 100).toFixed(2)}%)` }));
    charts.append(
      h('div', { class: 'ht-chartcard' }, h('div', { class: 'sec-t' }, `Rank distribution after ${after}`),
        h('p', { class: 'small muted' }, `Cards left in the deck per rank; the middle line is a deck without bunching (${step.baseline_remaining.toFixed(2)} a rank).`),
        barChart({ label: 'Cards left per rank against the baseline', bars: rankBars, baseline: step.baseline_remaining, ticks: (span) => [span / 1.15, 0, -span / 1.15], tickText: (t) => (step.baseline_remaining + t).toFixed(2), readout: ra }), ra),
      h('div', { class: 'ht-chartcard' }, h('div', { class: 'sec-t row' }, `Card density after ${after}`, rankSel),
        h('p', { class: 'small muted' }, h('span', { class: 'sw ht-f0' }), ' after the action ', h('span', { class: 'sw ht-base' }), ' without bunching'),
        barChart({ label: `Chance of 0 to 4 ${RANK_NAMES[ranks[rank]].toLowerCase()} left`, bars: densBars, ticks: (span, hi) => [0, hi * 0.5, hi], tickText: (t) => `${(t * 100).toFixed(0)}%`, readout: rb }), rb),
      h('details', { class: 'ht-data' }, h('summary', null, 'Numbers of both charts'),
        h('div', { class: 'ht-scroll' }, h('table', { class: 'tbl' },
          h('thead', null, h('tr', null, h('th', null, 'Rank'), h('th', { class: 'num' }, 'Left'), h('th', { class: 'num' }, 'vs baseline'), [0, 1, 2, 3, 4].map((k) => h('th', { class: 'num' }, `${k} left`)))),
          h('tbody', null, [...ranks].map((_, i) => i).reverse().map((i) => h('tr', null, h('td', null, RANK_NAMES[ranks[i]]), h('td', { class: 'num' }, step.remaining[i].toFixed(3)),
            h('td', { class: 'num' }, `${fmt.signed(((step.remaining[i] - step.baseline_remaining) / step.baseline_remaining) * 100, 1)}%`),
            exact(step.density.map((row) => row[i])).map((v) => h('td', { class: 'num' }, `${(v * 100).toFixed(2)}%`)))),
          h('tr', { class: 'ht-total' }, h('td', null, 'Baseline'), h('td', { class: 'num' }, step.baseline_remaining.toFixed(3)), h('td'), base.map((v) => h('td', { class: 'num' }, `${(v * 100).toFixed(2)}%`))))))));
  }
  function draw() {
    clear(tbody);
    if (!last) return;
    tbody.append(h('tr', null, h('td'), h('td'), h('td', null, 'Start of the hand'), h('td'), h('td'), h('td'), h('td', { class: 'num' }, fmt.num(last.samples, 0)), h('td', { class: 'num' }, '52')));
    last.steps.forEach((step, i) => {
      const on = (chosen ?? last.steps.length - 1) === i;
      const radio = h('input', { type: 'radio', name: group, checked: on, 'aria-label': `Charts after ${step.seat} ${step.action}` });
      radio.addEventListener('change', () => { chosen = i; drawCharts(); });
      tbody.append(h('tr', null, h('td', null, radio), h('td', null, step.seat), h('td', null, step.action),
        h('td', { class: 'num' }, fmt.pct1(step.range)), h('td', { class: 'num' }, step.tested ? fmt.pct1(step.passed / step.tested) : ''),
        h('td', { class: 'num' }, `${((step.passed / last.samples) * 100).toFixed(2)}%`), h('td', { class: 'num' }, fmt.num(step.passed, 0)), h('td', { class: 'num' }, step.unknown_cards)));
    });
    drawCharts();
  }
  const run = sampler({
    startLabel: 'Run sampling', again: 'Run sampling again', operation: 'bunching',
    async args() {
      const count = Number(samples.value);
      if (!Number.isInteger(count) || count < 1) throw new Error('Samples: a whole number of at least 1.');
      return { path: handPathOf(ctx), node: nodeRef(ctx.path), action: Number(actSel.value), samples: count, threads: settings.get('threads') || 0 };
    },
    onResult(result) { last = result; chosen = null; draw(); },
  });
  const el = h('div', { class: 'ht-tab' },
    h('p', { class: 'small muted' }, `Hands are dealt to the players of the line in the order they act; a sample goes on while every action is one the solved strategy takes with the hand dealt.`),
    h('div', { class: 'grid2' }, field('Action', actSel), field('Samples', samples)), run.el, h('div', { class: 'ht-scroll' }, table), charts);
  return { el, dispose: run.dispose };
}

/** The Node details dialog: Line EV sampling and Bunching tabs. */
export function nodeDetails(ctx, tab = 'line') {
  const made = {};
  const body = h('div');
  const show = (id) => {
    made[id] ??= id === 'line' ? lineStatsTab(ctx) : bunchingTab(ctx);
    clear(body, made[id].el);
  };
  const tabs = segmented([['line', 'Line EV sampling'], ['bunching', 'Bunching']], tab, show, { label: 'Node details' });
  show(tab);
  return workDialog({
    title: `Node details: ${lineText(ctx)}`, width: 960,
    body: [tabs, body],
    buttons: [['Close', null, 'primary']],
    onClose: () => Object.values(made).forEach((m) => m.dispose?.()),
  });
}
