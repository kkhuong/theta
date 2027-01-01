// theta app: the Badugi study's model. No DOM, so tests run it in plain node (crates/theta-server/tests/badugi_model.rs).
//
//   COLORS, label(action), ordered(choices)   how an action of badugi_study is drawn, and their places most aggressive first
//   boxOf(live)                               the box of the squares a hand lies in
//   sum(spot, hands)                          share of the range and mix of some of its hands
//   walk(before, answer)                      the walked line after an answer: { steps, cur, end }
//   stripOf(walked)                           its strip cards (simsmodel.js stripCards has their shape)

import { ACTION_COLORS } from './actions.js';
import { bb } from './simsmodel.js';

/** @typedef {{ actor: string, street: string, drawing: boolean, pot: number, stack: number | null, choices: string[], mix: number[], took?: string | null }} Step */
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
 * @param {Walked | null} before @param {any} answer of badugi_study, ready
 * @returns {Walked}
 */
export function walk(before, answer) {
  const { history, over } = answer;
  const cur = history.length;
  const on = before && before.steps.length >= cur + (over ? 0 : 1) && history.every((/** @type {Step} */ s, /** @type {number} */ i) => before.steps[i].took === s.took);
  // The numbers are the answer's: a round solved exactly says others than the training did.
  if (on) return { ...before, cur, steps: before.steps.map((s, i) => (i < cur ? history[i] : i === cur && !over ? { ...answer, took: s.took } : s)) };
  return { steps: over ? history : [...history, { ...answer, took: null }], cur, end: over ? { pot: answer.pot, seats: answer.seats } : null };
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
