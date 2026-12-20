// theta app: charts of a solved preflop hand (ported from Classic's Quick Graph and node plots).
//   quickGraph(ctx)  the hands of an action ordered by EV (x = share of the range), with the
//                    cumulative EV                                               (ev_graph)
//   nodePlot(ctx, type)  enumerated hands (as in HRC): hot_cold, range_vs_players, range_vs_hands,
//                    range_vs_best_response                       (a live result with `plots`)

import { run as call } from './api.js';
import { h, clear, field, select, text, fmt } from './ui.js';
import { decisionOf, defaultAction, actionSelect, query, nodeRef, lineText, nameOf, lineActions, workDialog, busyNote } from './handkit.js';
import { lineChart } from './linechart.js';
import { CLASS_NAMES } from './range.js';

const pct = (v) => fmt.num(v * 100, 1);
const unitText = (u) => (u ? `${u.diff || 'Diff'}${u.symbol ? ` [${u.symbol}]` : u.title ? ` [${u.title}]` : ''}` : 'EV difference');

// ---------- Quick graph ----------

export async function quickGraph(ctx) {
  const d = decisionOf(ctx);
  if (d.street > 0) throw new Error('The quick graph is for decisions before the flop: after the flop the EVs are per combo on a board.');
  const first = defaultAction(ctx, d.acts);
  const actSel = actionSelect(d.acts, first > 0 ? first : 1, { include: (a) => a.index > 0 });
  const note = h('p', { class: 'small muted', role: 'status' });
  const chart = lineChart({ label: 'Quick graph', height: 300 });
  const tools = h('div');
  const unit = ctx.last.result.unit;
  async function draw() {
    const a = d.acts[Number(actSel.value)];
    if (!a?.ev) { note.textContent = 'There are no EVs for this decision.'; chart.el.hidden = true; return; }
    const ev = a.ev.map((v) => (v != null && Number.isFinite(v) ? v : null));
    const reach = Array.isArray(d.node.reach) ? d.node.reach : undefined;
    const graph = await call('ev_graph', { ev, ...(reach ? { reach } : {}), factor: unit?.factor ?? 1 });
    const points = graph.points || [];
    chart.el.hidden = false;
    note.textContent = `${d.seats[d.node.player] || ''} ${a.label} against ${d.acts[0].label.toLowerCase()}: every hand in order of its EV, ${points.length} hands${graph.hrc_shows === false ? ' (no hand gains: HRC\'s view would stay empty)' : ''}.`;
    chart.set({
      xLabel: 'Range %', yLabel: `Hand ${unitText(unit)}`, zeroLine: true, xFormat: pct,
      yRange: graph.y_range,
      series: [
        { name: 'Hand EV', points: points.map((p) => [p.x, p.y]), labels: points.map((p) => p.hand) },
        ...(graph.cumulative === false ? [] : [{ name: 'Cumulative EV', points: points.map((p) => [p.x, p.cumulative]), labels: points.map((p) => p.hand) }]),
      ],
    });
    clear(tools, chart.tools(`${nameOf(ctx)} quick graph`));
  }
  actSel.addEventListener('change', () => draw().catch((e) => { note.textContent = e.message; }));
  const done = workDialog({
    title: `Quick graph: ${lineText(ctx)}`, width: 760,
    body: [field('Action', actSel), note, chart.el, tools],
    buttons: [['Close', null, 'primary']],
  });
  await draw().catch((e) => { note.textContent = `The graph could not be made: ${e.message}`; });
  return done;
}

// ---------- node plots ----------

export const PLOT_TITLES = {
  hot_cold: 'Hot/cold equity distribution',
  range_vs_players: 'Range vs player equities',
  range_vs_hands: 'Range vs hand equities',
  range_vs_best_response: 'Range vs best response',
};

function seriesOf(plot, unit) {
  const all = plot.series || [];
  if (plot.type === 'range_vs_best_response') {
    return all.map((s) => (s.axis === 'range'
      ? { name: 'Best response range', points: s.points, axis: 'right', dashed: true }
      : { name: `${s.seat || `Player ${s.player + 1}`} ${unit?.diff || 'EQDiff'}${s.best_response ? ' (best response)' : ''}`, points: s.points, dashed: !!s.best_response }));
  }
  return all.map((s, i) => ({ points: s.points, name: s.hand || (s.seat ? `${s.seat}${s.range != null ? ` (${pct(s.range)}% of hands)` : ''}` : s.name || `Series ${i + 1}`) }));
}

/**
 * One node plot of an enumerated hand. range_vs_hands asks for the equity action and the hands,
 * range_vs_best_response for the responding action.
 */
export async function nodePlot(ctx, type) {
  const d = decisionOf(ctx);
  const first = defaultAction(ctx, d.acts);
  const needsRange = type !== 'hot_cold';
  const actSel = actionSelect(d.acts, needsRange && first === 0 ? 1 : first, { include: (a) => !needsRange || a.index > 0 });
  const extras = [];
  let other = null;
  let hands = null;
  if (type === 'range_vs_hands' || type === 'range_vs_best_response') {
    const opts = lineActions(ctx, { allow: (n, i) => i > 0 });
    // The decision that answers the action: one below it when the view has it.
    const below = opts.find((o) => o.node.path !== ctx.path && o.node.path.startsWith(ctx.path.slice(0, -1)));
    other = select(opts.map((o) => [o.value, o.label]), (below || opts[0])?.value, null, { label: type === 'range_vs_hands' ? 'The action whose EVs are plotted' : 'The responding action' });
    extras.push(field(type === 'range_vs_hands' ? 'EVs taken at' : 'Responding range', other, type === 'range_vs_hands' ? 'The hands\' EVs at this action, while the range of the selected action is rebuilt hand by hand.' : 'The decision that answers the selected action: its own, one above or one below.'));
  }
  if (type === 'range_vs_hands') {
    hands = text('AA, TT, 55, 22, AKs, AJo, A5s, KQs, KTo, QJs, T9s, 76s, 72o', { label: 'Hands', mono: true });
    extras.push(field('Up to 20 hands', hands, 'Hand classes or a range in HRC notation; the first 20 hands are plotted.'));
  }
  const status = busyNote();
  const chart = lineChart({ label: PLOT_TITLES[type], height: 360 });
  chart.el.hidden = true;
  const tools = h('div');
  const sub = h('p', { class: 'small muted' });
  async function draw() {
    const action = Number(actSel.value);
    const spec = { type, node: nodeRef(ctx.path), action };
    let subtitle = `${d.seats[d.node.player] || ''} ${d.acts[action].label} at ${lineText(ctx)}`;
    if (other) {
      const [p, i] = other.value.split('|');
      if (type === 'range_vs_hands') Object.assign(spec, { equity_node: nodeRef(p), equity_action: Number(i) });
      else Object.assign(spec, { response_node: nodeRef(p), response_action: Number(i) });
      subtitle += `; ${type === 'range_vs_hands' ? 'EVs at' : 'response of'} ${other.selectedOptions[0]?.textContent || ''}`;
    }
    if (hands) {
      const parsed = await call('range', { range: hands.value });
      const named = Object.entries(parsed.hands || {}).filter(([, w]) => w > 0).map(([n]) => n);
      const list = named.sort((a, b) => CLASS_NAMES.indexOf(b) - CLASS_NAMES.indexOf(a)).slice(0, 20);
      if (!list.length) throw new Error('No hand was named.');
      spec.hands = list;
    }
    status.textContent = 'Calculating the plot…';
    try {
      const r = await query(ctx, { plots: [spec] });
      const plot = r.plots?.[0];
      if (!plot) throw new Error('The plot came back empty.');
      const unit = r.unit || ctx.last.result.unit;
      const yUnit = unitText(unit);
      const axes = {
        hot_cold: { yLabel: 'Hot/cold equity %', yFormat: pct },
        range_vs_players: { yLabel: `Player ${yUnit}`, zeroLine: true },
        range_vs_hands: { yLabel: `Hand ${yUnit}`, zeroLine: true },
        range_vs_best_response: { yLabel: yUnit, y2Label: 'Best response range %', y2Format: pct, zeroLine: true },
      }[type];
      chart.el.hidden = false;
      chart.set({ xLabel: 'Range %', xFormat: pct, ...axes, series: seriesOf(plot, unit) });
      sub.textContent = subtitle;
      clear(tools, chart.tools(`${nameOf(ctx)} ${PLOT_TITLES[type]}`));
    } finally { status.textContent = ''; }
  }
  return workDialog({
    title: PLOT_TITLES[type], width: 800,
    body: [h('div', { class: 'grid2' }, field(needsRange ? 'Range of the action' : 'After the action', actSel), ...extras.slice(0, 1)), ...extras.slice(1), status, sub, chart.el, tools],
    buttons: [['Close', null], ['Plot', () => draw(), 'primary']],
  });
}
