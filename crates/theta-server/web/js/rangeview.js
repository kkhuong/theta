// What a 13x13 grid shows of a decision: the "range modes" (HRC's display
// modes of the range view and of the strategy column of the tree) and the
// data they draw from. Used by the range panel, the tree's strategy column,
// the info popup and the PNG export, so that all four draw the same thing.
//
//   registerRangeMode({ id, title, order, needs: 'evs' | null,
//                       cell: (view, classIndex) => spec | null,
//                       legend: (view) => 'text under the grid' });
//
// view = { hand, decision, action, actions, reach, unit, combos }
//   actions[i] = { label, word, amountText, series, frequency, range, locked,
//                  classes: Float64Array(169) | null     how often each hand class takes the action
//                  ev, evBest: Array(169) | null }       EV against the first / the best other action
//   reach      = Array(169) | null: the weight each class arrives with (0: removed earlier)
//   unit       = the display unit of the EVs, or null
// A spec is what widgets/grid.js paints: { fraction, color, on, value, describe } or
// { segments | pie: [{ fraction, color }], value, describe }, each with `dim` for a removed hand.

import { formatEv, hasDetail, unitOf, validEv } from './detail.js';
import { pct, plain } from './dom.js';
import { actionSeries, describeEntry, handTree, parseRange } from './hand.js';
import { CLASS_NAMES } from './widgets/grid.js';
import { inkOn } from './widgets/gridcanvas.js';

const modes = [];

export function registerRangeMode(mode) {
  const at = modes.findIndex((m) => m.id === mode.id);
  if (at >= 0) modes.splice(at, 1);
  modes.push({ order: 100, ...mode });
  modes.sort((a, b) => a.order - b.order);
}

export const rangeModes = () => modes;
export const rangeMode = (id) => modes.find((m) => m.id === id) || modes[0];

export const seriesColor = (series) => ({ color: `var(--act-${series})`, on: `var(--on-act-${series})` });

/** The actions of a decision as the grids need them; `classes` is filled for preflop decisions. */
export function buildActions(hand, decision) {
  const tree = handTree(hand);
  const preflop = (decision.street ?? 0) === 0;
  const detailed = hasDetail(hand);
  return decision.actions.map((a, index) => {
    const info = describeEntry(tree.entryOf(decision.path, index), hand.args.big_blind);
    return {
      label: a.action, word: info.word, amountText: info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : '', kind: info.kind,
      series: actionSeries(decision.actions, index, info.allIn), frequency: a.frequency, range: a.range,
      classes: preflop ? parseRange(a.range).classes : null,
      ev: detailed && preflop && Array.isArray(a.ev) && a.ev.length === 169 ? a.ev : null,
      evBest: detailed && preflop && Array.isArray(a.ev_vs_best) && a.ev_vs_best.length === 169 ? a.ev_vs_best : null,
      locked: detailed ? !!a.locked : false, rangeText: a.range_text || null, combos: a.combos ?? null,
    };
  });
}

const viewCache = new WeakMap();

/** The view of a preflop decision (everything is in the result); null after the flop. */
export function buildView(hand, decision, action = 0) {
  if (!decision || (decision.street ?? 0) !== 0) return null;
  const detailed = hasDetail(hand);
  let base = viewCache.get(decision);
  if (!base || base.detailed !== detailed) {
    base = {
      detailed,
      view: {
        hand, decision, actions: buildActions(hand, decision), combos: null, scales: new Map(),
        reach: detailed && Array.isArray(decision.reach) && decision.reach.length === 169 ? decision.reach : null,
        unit: unitOf(hand),
      },
    };
    viewCache.set(decision, base);
  }
  return { ...base.view, action };
}

export const removed = (view, index) => !!view.reach && !(view.reach[index] > 1e-9);

const name = (action) => `${action.word}${action.amountText}`;

/** A diverging colour for an EV: blue above zero, red below, stronger further out. */
function evColor(value, scale) {
  const t = scale > 0 ? Math.max(-1, Math.min(1, value / scale)) : 0;
  const strength = Math.round(Math.sqrt(Math.abs(t)) * 100);
  const color = `color-mix(in oklab, var(--${t >= 0 ? 'pos' : 'neg'}) ${strength}%, var(--mid))`;
  return { color, on: inkOn(color) };
}

/** The largest EV distance among the hands that get to the decision; the colours scale to it. */
function evScale(view, values) {
  view.scales ||= new Map();
  if (view.scales.has(values)) return view.scales.get(values);
  let top = 0;
  for (let i = 0; i < values.length; i++) if (validEv(values[i]) && !removed(view, i)) top = Math.max(top, Math.abs(values[i]));
  // A few extreme hands should not wash out the rest.
  const sorted = [];
  for (let i = 0; i < values.length; i++) if (validEv(values[i]) && !removed(view, i)) sorted.push(Math.abs(values[i]));
  sorted.sort((a, b) => a - b);
  const scale = sorted.length ? Math.max(sorted[Math.floor(sorted.length * 0.9)], top / 4) : 0;
  view.scales.set(values, scale);
  return scale;
}

function evMode(key, what) {
  return (view, index) => {
    const action = view.actions[view.action];
    const values = action?.[key];
    if (!values) return null;
    if (removed(view, index)) return { fraction: 0, dim: true, describe: `${CLASS_NAMES[index]}: removed by earlier actions` };
    const value = values[index];
    if (!validEv(value)) return null;
    const text = formatEv(value, view.unit);
    return { fraction: 1, ...evColor(value, evScale(view, values)), value: text, describe: `${CLASS_NAMES[index]}: ${name(action)} ${text}${view.unit?.symbol ? ` ${view.unit.symbol}` : ''} ${what}` };
  };
}

const unitText = (view) => (view.unit ? (view.unit.symbol === '%' ? `percent of ${view.unit.title || 'equity'}` : view.unit.symbol || view.unit.title || 'chips') : 'the model\'s unit');

const shareText = (f) => (f > 0.9995 ? null : (f * 100).toFixed(f < 0.0995 ? 1 : 0));

/** All actions of a cell, the most aggressive first, as segments. */
function segmentsOf(view, index, { only = null, fade = null } = {}) {
  const segments = [];
  for (let i = view.actions.length - 1; i >= 0; i--) {
    const action = view.actions[i];
    const f = action.classes?.[index] ?? 0;
    if (f <= 0.0005 || (only && !only(action, i))) continue;
    const color = `var(--act-${action.series})`;
    segments.push({ fraction: f, color: fade && fade(action, i) ? `color-mix(in oklab, ${color} 45%, var(--surface))` : color, action: i });
  }
  return segments;
}

const describeAll = (view, index) => `${CLASS_NAMES[index]}: ${view.actions.filter((a) => a.classes).map((a) => `${name(a)} ${pct(a.classes[index])}`).join(', ')}`;

export function registerCoreRangeModes() {
  registerRangeMode({
    id: 'selected', title: 'Selected Range', short: 'Range', order: 10,
    cell(view, index) {
      const action = view.actions[view.action];
      if (removed(view, index)) return { fraction: 0, dim: true, describe: `${CLASS_NAMES[index]}: removed by earlier actions` };
      const f = action?.classes?.[index] ?? 0;
      if (f <= 0) return null;
      return { fraction: f, ...seriesColor(action.series), value: shareText(f), describe: `${CLASS_NAMES[index]}: ${action.word} ${pct(f)}` };
    },
    legend: () => 'Each cell is filled by how often the hand takes the selected action.',
  });
  registerRangeMode({
    id: 'ev', title: 'EVs, compared to folding', short: 'EVs', order: 20, needs: 'evs',
    cell: evMode('ev', 'against the first action'),
    legend: (view) => `EV of the selected action for each hand, minus that of the decision's first action (${name(view.actions[0])}), in ${unitText(view)}. Blue is better, red worse.`,
  });
  registerRangeMode({
    id: 'ev_best', title: 'EVs, compared to best other action', short: 'EVs vs best', order: 30, needs: 'evs',
    cell: evMode('evBest', 'against the best other action'),
    legend: (view) => `EV of the selected action for each hand, minus that of the best other action, in ${unitText(view)}. Blue: the selected action is best.`,
  });
  registerRangeMode({
    id: 'bars', title: 'Strategy (all actions)', short: 'All actions', order: 40,
    cell(view, index) {
      if (removed(view, index)) return { fraction: 0, dim: true, describe: `${CLASS_NAMES[index]}: removed by earlier actions` };
      const segments = segmentsOf(view, index, { fade: (_, i) => i !== view.action });
      if (!segments.length) return null;
      const mine = view.actions[view.action]?.classes?.[index] ?? 0;
      return { fraction: 0, segments, value: mine > 0.0005 ? shareText(mine) : null, describe: describeAll(view, index) };
    },
    legend: () => 'Each cell is split by all actions of the decision, the most aggressive on the left; the selected one is in full colour.',
  });
  registerRangeMode({
    id: 'pie', title: 'Strategy (pie)', short: 'Pie', order: 50,
    cell(view, index) {
      if (removed(view, index)) return { fraction: 0, dim: true, describe: `${CLASS_NAMES[index]}: removed by earlier actions` };
      const pie = segmentsOf(view, index);
      if (!pie.length) return null;
      return { fraction: 0, pie, describe: describeAll(view, index) };
    },
    legend: () => 'Each pie is the hand\'s strategy at this decision once it gets there.',
  });
  registerRangeMode({
    id: 'continue', title: 'Continuation overview', short: 'Continuation', order: 60,
    cell(view, index) {
      if (removed(view, index)) return { fraction: 0, dim: true, describe: `${CLASS_NAMES[index]}: removed by earlier actions` };
      const segments = segmentsOf(view, index, { only: (action) => action.kind !== 'fold' });
      const total = segments.reduce((sum, s) => sum + s.fraction, 0);
      if (total <= 0.0005) return null;
      return { fraction: 0, segments, value: shareText(total), describe: `${CLASS_NAMES[index]}: continues ${pct(total)}` };
    },
    legend: () => 'All actions but the fold together: how often each hand continues, and how.',
  });
}

/** Whether a mode can draw this view; otherwise why not. */
export function modeProblem(mode, view) {
  if (mode.needs !== 'evs') return null;
  const action = view.actions[view.action];
  if (action?.ev) return null;
  if (!hasDetail(view.hand)) return 'Reading the EVs...';
  return 'There are no EVs for this decision.';
}

/** The lines of HRC's hand details popup: per action its share and EV, then the reach. */
export function handDetails(view, index) {
  const units = [];
  for (let unit = view.unit; unit; unit = unit.base) units.push(unit);
  const first = view.unit?.factor || 1;
  const rows = view.actions.map((action, i) => ({
    index: i, name: name(action), series: action.series, selected: i === view.action,
    frequency: action.classes?.[index] ?? null,
    evs: action.ev && validEv(action.ev[index])
      ? (units.length ? units : [null]).map((unit) => `${formatEv(unit ? (action.ev[index] / first) * unit.factor : action.ev[index], unit)}${unit?.symbol ? ` ${unit.symbol}` : unit?.title ? ` ${unit.title.toLowerCase()}` : ''}`)
      : [],
    evBest: action.evBest && validEv(action.evBest[index]) ? formatEv(action.evBest[index], view.unit) : '',
  }));
  const reach = view.reach ? view.reach[index] : null;
  return { hand: CLASS_NAMES[index], rows, reach };
}
