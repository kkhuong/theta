// Charts of a hand: the Quick Graph (a detail panel of the hand editor) and the
// node plots (a workspace tab each).
//
// Quick Graph: the hands of the selected action ordered by EV, x the share of
// all hands so far, y the hand's EV against the decision's first action; the
// second series is the cumulative EV. The points come from the `ev_graph`
// operation.
//
// Node plots: openPlot(hand, spec, plot) shows one entry of `plots` of the
// nash operation; node-commands.js asks for them.

import { run as callOp } from '../api.js';
import { hasDetail, onThemeChange, validEv } from '../detail.js';
import { h, clear, plain } from '../dom.js';
import { seatsOf } from '../hand.js';
import { buildView } from '../rangeview.js';
import { bus } from '../state.js';
import { createChart } from '../widgets/chart.js';
import { openTab, registerView } from '../workspace.js';

const percent = (v) => `${plain(v * 100, 1)}%`;
const number = (v) => {
  const a = Math.abs(v);
  return (v < 0 ? '−' : '') + (a >= 100 ? a.toFixed(0) : a >= 10 ? a.toFixed(1) : a >= 1 ? a.toFixed(2) : a.toFixed(3)).replace(/(\.\d*?)0+$/, '$1').replace(/\.$/, '');
};

const unitLabel = (unit) => (unit ? `${unit.diff || 'Diff'}${unit.symbol ? ` [${unit.symbol}]` : unit.title ? ` [${unit.title}]` : ''}` : 'EV difference');

function chartTools(chart, name) {
  return h('div', { class: 'tool-row chart-tools' },
    h('button', { type: 'button', class: 'small', onclick: () => chart.savePng(name()).catch((e) => bus.emit('error', e.message)), title: 'Save the chart as a PNG image' }, 'Save as PNG'),
    h('button', { type: 'button', class: 'small', onclick: () => chart.resetZoom() }, 'Reset zoom'),
    h('button', { type: 'button', class: 'small', onclick: () => chart.clearMarkers() }, 'Clear markers'));
}

// ---- Quick Graph ----

function graphPanel(ctx) {
  const { hand } = ctx;
  const note = h('p', { class: 'hint' });
  const chart = createChart({ label: 'Quick Graph', height: 300 });
  const body = h('div', { class: 'graph-body' }, chartTools(chart, () => `${hand.name} quick graph.png`), chart.el);
  const el = h('div', { class: 'graph-panel' }, note, body);
  let token = 0;

  async function update() {
    const mine = ++token;
    const { decision, action } = ctx.selected();
    const say = (text) => {
      note.textContent = text;
      body.hidden = true;
    };
    if (!decision) return say('The graph shows the selected range once the hand has a tree.');
    if ((decision.street ?? 0) > 0) return say('The Quick Graph is for preflop decisions: after the flop the EVs are per combo on a board.');
    if (!hasDetail(hand)) return say('Reading the EVs...');
    const view = buildView(hand, decision, action);
    const current = view.actions[action];
    if (!current?.ev) return say('There are no EVs for this decision.');
    if (action === 0) return say(`The graph shows EVs against the decision's first action (${current.word}${current.amountText}); select another action.`);
    const ev = current.ev.map((v) => (validEv(v) ? v : null));
    try {
      const graph = await callOp('ev_graph', { ev, ...(view.reach ? { reach: view.reach } : {}), factor: view.unit?.factor ?? 1 });
      if (mine !== token) return;
      const points = graph.points || [];
      body.hidden = false;
      note.textContent = `${seatsOf(hand)[decision.player]} ${current.word}${current.amountText}: every hand in order of its EV. ${points.length} hands${graph.hrc_shows === false ? '; HRC\'s own view stays empty here (no hand has an EV above zero)' : ''}.`;
      chart.setData({
        xLabel: 'Range [%]', yLabel: `Hand ${unitLabel(view.unit)}`, zeroLine: true,
        xRange: graph.x_range, yRange: graph.y_range,
        xFormat: (v) => plain(v * 100, 1), yFormat: number,
        series: [
          { id: 'hand', name: 'Hand EV', color: 'var(--series-1)', points: points.map((p) => [p.x, p.y]), labels: points.map((p) => p.hand) },
          ...(graph.cumulative === false ? [] : [{ id: 'cumulative', name: 'Cumulative EV', color: 'var(--series-2)', points: points.map((p) => [p.x, p.cumulative]), labels: points.map((p) => p.hand) }]),
        ],
      });
    } catch (e) {
      if (mine === token) say(`The graph could not be made: ${e.message}`);
    }
  }

  const off = onThemeChange(() => chart.redraw());
  return { el, update, dispose: () => { off(); chart.dispose(); } };
}

// ---- node plots ----

const PLOT_TITLES = {
  hot_cold: 'Hot/Cold Equity Distribution',
  range_vs_players: 'Range vs Player Equities',
  range_vs_hands: 'Range vs Hand Equities',
  range_vs_best_response: 'Range vs Best Response',
};

const plots = new Map();
let plotCounter = 0;

function seriesOf(plot, unit) {
  const colors = (i) => `var(--series-${(i % 8) + 1})`;
  const all = plot.series || [];
  if (plot.type === 'range_vs_best_response') {
    return all.map((s, i) => {
      if (s.axis === 'range') return { id: `s${i}`, name: 'Best response range', color: 'var(--series-3)', points: s.points, axis: 'right', dashed: true };
      const who = s.seat || `Player ${s.player + 1}`;
      return { id: `s${i}`, name: `${who} ${unit?.diff || 'EQDiff'}${s.best_response ? ' (best response)' : ''}`, color: colors(s.best_response ? i + 3 : i), points: s.points, dashed: !!s.best_response };
    });
  }
  return all.map((s, i) => ({
    id: `s${i}`, color: colors(i), points: s.points,
    name: s.hand || (s.seat ? `${s.seat}${s.range != null ? ` (${plain(s.range * 100, 1)}% of hands)` : ''}` : s.name || `Series ${i + 1}`),
  }));
}

function plotView(tab) {
  const entry = plots.get(tab.params.plotId);
  if (!entry) return { el: h('div', { class: 'panel placeholder' }, h('p', null, 'This plot is no longer available; ask for it again from the hand.')) };
  const { plot, title, subtitle, unit, handName } = entry;
  const chart = createChart({ label: title, height: 440 });
  const yUnit = unitLabel(unit);
  const axes = {
    hot_cold: { xLabel: 'Range [%]', yLabel: 'Hot/cold equity [%]', yFormat: (v) => plain(v * 100, 1) },
    range_vs_players: { xLabel: 'Range [%]', yLabel: `Player ${yUnit}`, zeroLine: true },
    range_vs_hands: { xLabel: 'Range [%]', yLabel: `Hand ${yUnit}`, zeroLine: true },
    range_vs_best_response: { xLabel: 'Range [%]', yLabel: yUnit, y2Label: 'Best response range [%]', y2Format: (v) => plain(v * 100, 1), zeroLine: true },
  }[plot.type] || {};
  const el = h('div', { class: 'panel plot-view' },
    h('h1', { class: 'hand-title' }, title),
    h('p', { class: 'hand-summary' }, `${handName}: ${subtitle}`),
    chartTools(chart, () => `${handName} ${title}.png`), chart.el,
    h('p', { class: 'hint' }, 'The checkboxes above the chart switch series on and off.'));
  chart.setData({ xFormat: (v) => plain(v * 100, 1), yFormat: number, ...axes, series: seriesOf(plot, unit) });
  const off = onThemeChange(() => chart.redraw());
  return { el, onShow: () => chart.redraw(), dispose: () => { off(); chart.dispose(); plots.delete(tab.params.plotId); } };
}

/** Opens a node plot (one entry of the `plots` of a nash result) in a tab of its own. */
export function openPlot(hand, plot, { subtitle = '', unit = null } = {}) {
  const plotId = `p${++plotCounter}`;
  const title = PLOT_TITLES[plot.type] || 'Plot';
  plots.set(plotId, { plot, title, subtitle, unit, handName: hand.name });
  openTab({ kind: 'plot', id: `plot:${plotId}`, persist: false, params: { plotId, title: `${title} - ${hand.name}` } });
}

export function registerGraphs(registerHandPanel) {
  registerHandPanel({ id: 'graph', title: 'Quick Graph', order: 40, create: graphPanel });
  registerView('plot', { title: (params) => params.title || 'Plot', create: plotView });
}
