// theta app: the 169 cells of a range viewer from single hands (postflop_node, postflop_why), and the averages of its legend. No DOM
// (crates/theta-server/tests/why_model.mjs).
//
//   filteredCells(hands, n)        cells of some hands of a decision (a study filter): weight, mean strategy, EV, equity, `dealt`
//   actionTotals(actions, cells)   the legend's sums: { total, per: [{ combos, ev }] } by action
//
// How much of the range a cell or an action is goes by reach; an EV goes by how often the hand is dealt (simsmodel.js dealtOf). A cell
// has no room for that in its class averages, so it carries the sums: dealt = { w: [per action], ev: [per action, mean] }.

import { combosIn, classOfCombo } from './range.js';
import { dealtOf } from './simsmodel.js';

/** A cell of the 13x13 grid: how much of the class there is, how often each action, its EV and EQ, the EV of each action. `dealt`: what its action EVs are averaged by.
 *  @typedef {{ w: number, s: number[], ev?: number | null, eq?: number | null, aev?: Num[] | null, unsolved?: number | boolean, dealt?: { w: number[], ev: Array<number | null> } }} GridCell */

/** Sums per action of a class: how often its hands are dealt and take it, and their EV times that. @typedef {{ w: number[], ev: number[] }} Dealt */
/** @typedef {import('./simsmodel.js').Num} Num */

/** @param {number} n */
const zeros = (n) => new Array(n).fill(0);

/** Adds a hand to `sums` ({ w, ev } per action): dealt `d`, taking the actions at `s`, each worth `aev`.
 *  @param {Dealt} sums @param {number} d @param {number[]} s @param {Num[] | null | undefined} aev */
export function addDealt(sums, d, s, aev) {
  s.forEach((f, i) => { const x = aev?.[i]; if (f > 0 && Number.isFinite(x)) { sums.w[i] += d * f; sums.ev[i] += d * f * x; } });
}
/** @param {number} n */
export const newDealt = (n) => ({ w: zeros(n), ev: zeros(n) });
/** The sums as a cell carries them: the weight and the mean of each action. @param {Dealt} options */
export const dealtMeans = ({ w, ev }) => ({ w, ev: ev.map((x, i) => (w[i] ? x / w[i] : null)) });

/** @param {Iterable<import('./blockersmodel.js').Hand>} hands @param {number} n @returns {Array<GridCell | null>} */
export function filteredCells(hands, n) {
  /** @type {Array<{ w: number, s: number[], ev: number, evw: number, eq: number, eqw: number, dealt: Dealt } | null>} */
  const acc = new Array(169).fill(null);
  for (const x of hands) {
    if (!(x.weight > 0)) continue;
    const a = acc[classOfCombo(x.hand)] ??= { w: 0, s: zeros(n), ev: 0, evw: 0, eq: 0, eqw: 0, dealt: newDealt(n) };
    a.w += x.weight;
    const d = dealtOf(x);
    const s = Array.from({ length: n }, (_, i) => x.strategy?.[i] ?? 0);
    s.forEach((f, i) => { a.s[i] += x.weight * f; });
    addDealt(a.dealt, d, s, x.action_ev);
    if (x.ev != null) { a.ev += d * x.ev; a.evw += d; }
    if (x.equity != null) { a.eq += d * x.equity; a.eqw += d; }
  }
  return acc.map((a, k) => {
    if (!a) return null;
    const dealt = dealtMeans(a.dealt);
    return { w: a.w / combosIn(k), s: a.s.map((v) => v / a.w), ev: a.evw ? a.ev / a.evw : null, eq: a.eqw ? a.eq / a.eqw : null, aev: dealt.ev, dealt };
  });
}

/** A cell without `dealt` counts its EVs by reach: before the flop, where the actions bring their own averages (handdata.js).
 *  @param {Array<{ index: number }>} actions @param {ReadonlyArray<GridCell | null | undefined>} cells */
export function actionTotals(actions, cells) {
  let total = 0;
  const per = actions.map(() => ({ combos: 0, sum: 0, w: 0 }));
  cells.forEach((c, k) => {
    if (!c || !(c.w > 0)) return;
    const n = c.w * combosIn(k);
    total += n;
    actions.forEach((a, i) => {
      const f = c.s?.[a.index] ?? 0;
      per[i].combos += n * f;
      const [w, ev] = c.dealt ? [c.dealt.w[a.index], c.dealt.ev[a.index]] : [n * f, c.aev?.[a.index]];
      if (w > 0 && ev != null && Number.isFinite(ev)) { per[i].sum += w * ev; per[i].w += w; }
    });
  });
  return { total, per: per.map((p) => ({ combos: p.combos, ev: p.w > 0 ? p.sum / p.w : null })) };
}
