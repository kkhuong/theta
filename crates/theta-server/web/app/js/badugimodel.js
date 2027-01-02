// theta app: the Badugi study's model. No DOM, so tests run it in plain node (crates/theta-server/tests/badugi_model.rs).
//
//   COLORS, label(action), ordered(choices)   how an action of badugi_study is drawn, and their places most aggressive first
//   boxOf(live)                               the box of the squares a hand lies in
//   sum(spot, hands)                          share of the range and mix of some of its hands
//   worth(spot, hands)                        what each choice wins them on average, and how much less than the best
//   priced(answer)                            whether what the choices win can be asked for
//   walk(before, answer)                      the walked line after an answer: { steps, cur, end }
//   stripOf(walked)                           its strip cards (simsmodel.js stripCards has their shape)

import { ACTION_COLORS } from './actions.js';
import { bb } from './simsmodel.js';

/** @typedef {{ actor: string, street: string, drawing: boolean, pot: number, stack: number | null, choices: string[], mix: number[], took?: string | null }} Step */
/** Hands with the same live cards: their share of the range, a chance for each choice, and what each wins in chips where that was asked for. @typedef {{ live: string, weight: number, chances: number[], values: (number | null)[] }} Row */
/** What the choices of one hand win, by playing them out. @typedef {{ known: boolean, choices: { choice: string, chance: number, wins: number, wins_error: number, error: number }[], problem: string | null }} Yours */
/** What every ready answer of badugi_study says. @typedef {{ line: string[], tables: number[], stacks_bb: number[], stack_bb: number, deep_above_bb: number, big_blind: number, status: string, history: Step[],
 *   exact_possible: boolean, exact_off: number | null, exact_from: string | null, exact_after: number, exact_by_net: boolean, net_problem: string | null, pot: number, seats: string[], yours: Yours | null }} Told */
/** A decision. @typedef {Told & Step & { ready: true, over: false, hands: Row[], to_call: number, unseen: number }} Spot */
/** The end of a hand. @typedef {Told & { ready: true, over: true }} Over */
/** An answer of badugi_study, which no golden holds: it takes a trained table. @typedef {Spot | Over | { ready: false, status: string, tables: number[] }} Study */
/** @typedef {{ steps: Step[], cur: number, end: { pot: number, seats: string[] } | null }} Walked */

export const RANKS = 'A23456789TJQK';
/** Every action in the order of a chart, most aggressive first, with its colour. @type {Record<string, string>} */
export const COLORS = {
  raise: ACTION_COLORS.raise[1],
  bet: ACTION_COLORS.raise[1],
  'draw 0': '#8b6fc4',
  'draw 1': '#e0b45c',
  'draw 2': '#ecd49a',
  'draw 3': '#f5ecd2',
  call: ACTION_COLORS.call,
  check: ACTION_COLORS.call,
  fold: ACTION_COLORS.fold,
};
const ORDER = Object.keys(COLORS);
const STREETS = ['pre-draw', 'draw 1', 'draw 2', 'draw 3'];

/** @param {string} a */
export const label = (a) => (a === 'draw 0' ? 'Stand pat' : a[0].toUpperCase() + a.slice(1));
/** @param {readonly string[]} choices */
export const ordered = (choices) => choices.map((a, i) => i).sort((x, y) => ORDER.indexOf(choices[x]) - ORDER.indexOf(choices[y]));

/** [square, row, column] of a hand, by ranks: three and four live cards by their two highest, fewer by all of them. @param {string} live */
export function boxOf(live) {
  const r = [...live].map((c) => RANKS.indexOf(c));
  if (r.length === 4) return ['main', r[1], r[0]];
  if (r.length === 3) return ['main', r[0], r[1]];
  return ['low', r[0], r[r.length - 1]];
}

/** Two players are left and the first draw is over. @param {Spot | Over} r */
export const priced = (r) => !r.over && r.seats.length === 2 && r.street !== 'pre-draw';

/**
 * What each choice wins `hands` on average, in chips, and how much less that is than the best of them. Choices none of them has are left out.
 * @param {{ choices: string[] }} spot @param {ReadonlyArray<Pick<Row, 'weight' | 'values'>>} hands @returns {{ choice: string, wins: number, less: number }[]}
 */
export function worth({ choices }, hands) {
  const all = choices.flatMap((choice, i) => {
    let [weight, total] = [0, 0];
    for (const x of hands) { const v = x.values?.[i]; if (v != null) { weight += x.weight; total += x.weight * v; } }
    return weight > 0 ? [{ choice, wins: total / weight }] : [];
  });
  const best = Math.max(...all.map((x) => x.wins));
  return all.map((x) => ({ ...x, less: best - x.wins }));
}

/** @param {{ choices: string[] }} spot @param {ReadonlyArray<{ weight: number, chances: number[] }>} hands */
export function sum(spot, hands) {
  const mix = spot.choices.map(() => 0);
  let weight = 0;
  for (const x of hands) {
    weight += x.weight;
    x.chances.forEach((p, a) => { mix[a] += x.weight * p; });
  }
  return { weight, mix: mix.map((m) => (weight > 0 ? m / weight : 0)) };
}

/**
 * An answer on the line already walked keeps what comes after it, so a player can go back and forth; any other starts a new one.
 * @param {Walked | null} before @param {Spot | Over} answer
 * @returns {Walked}
 */
export function walk(before, answer) {
  const { history } = answer;
  const cur = history.length;
  const on = before && before.steps.length >= cur + (answer.over ? 0 : 1) && history.every((s, i) => before.steps[i].took === s.took);
  // The numbers are the answer's: a round solved exactly says others than the training did.
  if (on) return { ...before, cur, steps: before.steps.map((s, i) => (i < cur ? history[i] : i === cur && !answer.over ? { ...answer, took: s.took } : s)) };
  if (answer.over) return { steps: history, cur, end: { pot: answer.pot, seats: answer.seats } };
  return { steps: [...history, { ...answer, took: null }], cur, end: null };
}

/** A draw is the start of the round it leads to. @param {Step} s */
const roundOf = (s) => STREETS[STREETS.indexOf(s.street) + (s.drawing ? 1 : 0)];

/** How the hand ended, amounts in chips. @param {{ pot: number, seats: string[] }} end @param {(chips: number) => string} amount */
export const ending = (end, amount) => (end.seats.length === 1 ? `${end.seats[0]} wins ${amount(end.pot)}` : `Showdown for ${amount(end.pot)}`);

/** @param {Walked} walked @param {number} bigBlind in chips */
export function stripOf({ steps, cur, end }, bigBlind) {
  /** @type {import('./simsmodel.js').StripCard[]} */
  const cards = [];
  let round = '';
  steps.forEach((s, index) => {
    const status = index < cur ? 'past' : index === cur ? 'cur' : 'next';
    if (roundOf(s) !== round) {
      round = roundOf(s);
      cards.push({ kind: 'street', street: round.toUpperCase(), cards: [], pot: s.pot / bigBlind, index, status: index <= cur ? 'past' : 'next', first: true });
    }
    cards.push({
      kind: 'seat', index, status, pos: s.actor, stack: s.stack == null ? null : s.stack / bigBlind, path: '',
      acts: ordered(s.choices).map((i) => ({ label: label(s.choices[i]), freq: s.mix[i], color: COLORS[s.choices[i]], token: s.choices[i], chosen: s.took === s.choices[i] })),
    });
  });
  if (end) cards.push({ kind: 'end', index: steps.length, status: cur === steps.length ? 'cur' : 'next', text: ending(end, (x) => bb(x / bigBlind, 'bb')) });
  else if (cur === steps.length - 1) cards.push({ kind: 'next', status: 'next', text: 'next' });
  return cards;
}
