// Helpers over a preflop solve's view (moved from Studio's results page): the hand model of a
// view, the actions of a decision with their strategies and EVs, the line to a node, the ranges
// along a line, and combos averaged into hand classes.

import { actionSeries, describeEntry, handTree, joinPath as childPath, parseRange, STREETS } from './hand.js';
import { CLASS_NAMES, combosIn as combosOf } from './range.js';
import { actionEv, dealtAgainst } from './simspremodel.js';
import { fmt } from './ui.js';


const SERIES_VAR = { fold: '--a-fold', check: '--a-check', call: '--a-call', allin: '--a-allin', bet1: '--a-bet1', bet2: '--a-bet2', bet3: '--a-bet3' };
const colorOf = (series) => `var(${SERIES_VAR[series] || '--a-bet4'})`;

const MODEL_TITLE = { icm: 'ICM', fgs: 'FGS', satellite: 'Satellite', chip: 'Chip EV' };

/** A minimal hand for hand.js: the tree index and the table along a line. */
export function fakeHand(spot, viewResult, key) {
  return { args: spot.args, result: { nodes: [...viewResult.nodes.values()], selection: viewResult.result.selection }, version: key, tree: null };
}

/** How often each class is dealt at `node` against the ranges of the others, also of those who folded (dealtAgainst); null after the flop, or
 *  where the view (`nodes`) has not every decision before it. */
export function dealtAt(spot, tree, node, nodes) {
  if ((node.street ?? 0) > 0) return null;
  const steps = lineOf(nodes, '[]', node.path);
  if (steps.at(-1)?.node.path !== node.path) return null;
  return dealtAgainst(rangesAlong(steps, tree, spot, spot.args.stacks.length).weights.filter((_, i) => i !== node.player));
}

/** What the average EV of an action over the range is, beside the EV of each hand, which is the solver's: a hint for where it is shown. */
export const averageHint = (players) => (players > 2 ? `EV: the average over the hands that take it, by how often they are dealt; with ${players} players within about ${players > 4 ? '0.01' : '0.003'} bb` : 'EV: the average over the hands that take it, by how often they are dealt');

/** The hands without a strategy at a decision (the server's `unsolved`), 1 by class; null: none. */
export const unsolvedOf = (node) => (node?.unsolved?.hands ? parseRange(node.unsolved.hands).classes : null);

/** The decision's actions with names, colours, per-class strategies and EVs. `nodes`: the view's, by path. */
export function actionsOf(spot, tree, node, nodes) {
  const left = dealtAt(spot, tree, node, nodes);
  const allIns = node.actions.map((_, i) => {
    const entry = tree.entryOf(node.path, i);
    return entry ? describeEntry(entry, spot.args.big_blind) : null;
  });
  const reach = Array.isArray(node.reach) ? node.reach : null;
  return node.actions.map((a, i) => {
    const d = allIns[i] || { word: a.action, amountBb: null, allIn: false };
    const series = actionSeries(node.actions, i, d.allIn);
    const strategy = Array.isArray(a.strategy) && a.strategy.length === 169 ? a.strategy.map((x) => x ?? 0) : a.range != null ? Array.from(parseRange(a.range).classes) : null;
    const averageOf = (ev) => (strategy && Array.isArray(ev) ? actionEv({ ev, strategy, reach, left }) : null);
    let combos = 0;
    if (strategy) {
      for (let k = 0; k < 169; k++) {
        combos += (reach ? reach[k] : 1) * strategy[k] * combosOf(k);
      }
    }
    let label = d.word;
    if (spot.kind === 'cash' && d.amount != null) {
      // Dollars, rounded to the game's bet steps.
      const step = spot.increment || 1;
      const dollars = Math.round(d.amount / step) * step;
      label = `${d.word} $${fmt.num(dollars, Number.isInteger(step) ? 0 : 2)}`;
    } else if (d.kind === 'call' || d.kind === 'check') {
      // A call's amount is in the pot already; a forced check after it ("C, X") says nothing new.
      label = d.word.split(',')[0];
    } else if (d.amountBb != null && d.word !== 'All-in') {
      label = `${d.word} ${fmt.num(d.amountBb, d.amountBb < 10 ? 1 : 0)}`;
    }
    return {
      index: i, token: a.action, word: d.word, label,
      series, color: colorOf(series), frequency: a.frequency ?? null, strategy, ev: Array.isArray(a.ev) ? a.ev : null,
      evBest: Array.isArray(a.ev_vs_best) ? a.ev_vs_best : null, combos, evAvg: averageOf(a.ev), evBestAvg: averageOf(a.ev_vs_best),
    };
  });
}

/** The line from the first decision to `path`: [{ node, taken (index | null) }]. */
export function lineOf(nodes, root, path) {
  const steps = [];
  let at = root;
  for (let guard = 0; guard < 60; guard++) {
    const node = nodes.get(at);
    if (!node) break;
    if (at === path) { steps.push({ node, taken: null }); break; }
    const i = node.actions.findIndex((a) => {
      const child = childPath(at, a.action);
      return path === child || path.startsWith(child.slice(0, -1) + ', ');
    });
    steps.push({ node, taken: i >= 0 ? i : null });
    if (i < 0) break;
    at = childPath(at, node.actions[i].action);
  }
  return steps;
}

/** Each player's range at the end of a line: the product of his strategies along it. */
export function rangesAlong(steps, tree, spot, n) {
  const weights = Array.from({ length: n }, () => new Float64Array(169).fill(1));
  const folded = new Array(n).fill(false);
  for (const { node, taken } of steps) {
    if (taken == null) continue;
    const a = node.actions[taken];
    const strat = Array.isArray(a.strategy) && a.strategy.length === 169 ? a.strategy : a.range != null ? parseRange(a.range).classes : null;
    if (strat) for (let k = 0; k < 169; k++) weights[node.player][k] *= strat[k];
    if (a.action.trim().startsWith('F')) folded[node.player] = true;
  }
  return { weights, folded };
}

/** Per-combo CSVs of a board, averaged into the 169 classes weighted by reach. A combo without a strategy ("n/a") is left out;
 *  `unsolved`: 1 for a class of which no combo has one. */
export function averageCombos(csvs) {
  const n = csvs.length;
  const reachSum = new Float64Array(169);
  const seen = new Float64Array(169);
  const solved = new Float64Array(169);
  const strat = Array.from({ length: n }, () => new Float64Array(169));
  const ev = Array.from({ length: n }, () => new Float64Array(169));
  const evw = Array.from({ length: n }, () => new Float64Array(169));
  csvs.forEach((csv, a) => {
    for (const lineText of csv.split('\n').slice(1)) {
      const [, cls, reach, s, , e] = lineText.split(',');
      if (!s) continue;
      const k = CLASS_NAMES.indexOf(cls);
      if (k < 0) continue;
      const w = Number(reach) || 0;
      if (a === 0) { reachSum[k] += w; seen[k] += 1; if (Number.isFinite(Number(s))) solved[k] += w; }
      if (!Number.isFinite(Number(s))) continue;
      strat[a][k] += w * Number(s);
      if (e != null && e.trim() !== '' && Number.isFinite(Number(e))) { ev[a][k] += w * Number(e); evw[a][k] += w; }
    }
  });
  return {
    reach: Array.from(reachSum, (w, k) => (seen[k] ? (w > 0 ? Math.min(1, w / seen[k]) : 0) : 0)),
    actions: strat.map((row) => Array.from(row, (v, k) => (solved[k] > 0 ? v / solved[k] : 0))),
    unsolved: Array.from(reachSum, (w, k) => (w > 0 && !(solved[k] > 0) ? 1 : 0)),
    ev: ev.map((row, a) => Array.from(row, (v, k) => (evw[a][k] > 0 ? v / evw[a][k] : null))),
  };
}
