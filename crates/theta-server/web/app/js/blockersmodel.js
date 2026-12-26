// theta app: the Blockers tab's model (study.js), no DOM. From one pass over a node's combos (postflop_node with
// hands: true) and the opponent's hand classes (postflop_study's per-combo made hand and draws, the same labels as the
// Hand categories tab) it gives, per card the player to act could hold:
//   - the frequency of every action among the combos holding it against the whole range (points),
//   - the EV change of every action (action_ev of those combos against the range, bb),
//   - EV / EQ / EQR of those combos,
//   - what it blocks: the share of each class of the opponent's range it removes, and the shares of the value and of
//     the bluff hands removed,
// and the ranking of the best blockers and unblockers for one action.
// The value / showdown / bluff grouping is a fixed map (owner decision, 2026-12-23, design-blockers.md option 1).
//
//   blockerModel({ hands, oppRange, oppCurve, nActions, board }) -> { range, cards, classes, totals }
//   rankCards(model, actionIndex, 'blockers' | 'unblockers', n = 8) -> cards
//   classOfMade(made, draws, street) -> { key, label, group }

import { dealtOf } from './simsmodel.js';

export const RANKS = 'AKQJT98765432';
const RANK_ORDER = '23456789TJQKA';
const SUIT_ORDER = 'cdhs';

/** Index 0..51 of a card "As": rank * 4 + suit (clubs, diamonds, hearts, spades). */
export function cardIndex(card) {
  const r = RANK_ORDER.indexOf(String(card[0]).toUpperCase());
  const s = SUIT_ORDER.indexOf(String(card[1]).toLowerCase());
  return r < 0 || s < 0 ? -1 : r * 4 + s;
}

/** Position of a combo "AhKh" in a range array (postflop_node's players.<p>.range): hi * (hi - 1) / 2 + lo. */
export function comboIndex(hand) {
  const a = cardIndex(hand.slice(0, 2));
  const b = cardIndex(hand.slice(2, 4));
  if (a < 0 || b < 0 || a === b) return -1;
  const [hi, lo] = a > b ? [a, b] : [b, a];
  return (hi * (hi - 1)) / 2 + lo;
}

/** The fixed class rows, best first. group: value (a bet or raise gets called by worse), showdown, bluff. */
export const CLASSES = [
  { key: 'flush', label: 'Flush or better', group: 'value' },
  { key: 'straight', label: 'Straight', group: 'value' },
  { key: 'sets', label: 'Sets', group: 'value' },
  { key: 'two_pair', label: 'Two pair', group: 'value' },
  { key: 'overpair', label: 'Overpair', group: 'value' },
  { key: 'top_pair', label: 'Top pair', group: 'value' },
  { key: 'weak_pair', label: 'Weaker pair', group: 'showdown' },
  { key: 'combo_draw', label: 'Combo draw', group: 'bluff', draw: true },
  { key: 'flush_draw', label: 'Flush draw', group: 'bluff', draw: true },
  { key: 'straight_draw', label: 'Straight draw', group: 'bluff', draw: true },
  { key: 'air', label: 'Air, missed draws', group: 'bluff' },
];
const BY_KEY = new Map(CLASSES.map((c) => [c.key, c]));

const MADE_CLASS = {
  straight_flush: 'flush', quads: 'flush', full_house: 'flush', flush: 'flush',
  straight: 'straight', set: 'sets', trips: 'sets', two_pair: 'two_pair', overpair: 'overpair',
  top_pair_top_kicker: 'top_pair', top_pair_good_kicker: 'top_pair', top_pair_weak_kicker: 'top_pair',
  pocket_below_top: 'weak_pair', middle_pair: 'weak_pair', weak_pair: 'weak_pair',
  ace_high: 'air', king_high: 'air', nothing: 'air', blocked: 'air',
};

/**
 * The class row of a combo from its made hand and draws (hand_categories names). Draw rows only before the river and
 * only for hands with no pair (a pair with a draw stays a pair): combo draw, then flush draw, then straight draw.
 */
export function classOfMade(made, draws = [], street = 'flop') {
  const key = MADE_CLASS[made] || 'air';
  if (key === 'air' && street !== 'river') {
    const d = new Set(draws || []);
    if (d.has('combo_draw')) return BY_KEY.get('combo_draw');
    if (d.has('flush_draw') || d.has('nut_flush_draw')) return BY_KEY.get('flush_draw');
    if (d.has('oesd') || d.has('gutshot')) return BY_KEY.get('straight_draw');
  }
  return BY_KEY.get(key);
}

const finite = (x) => (Number.isFinite(x) ? x : null);

/**
 * hands: postflop_node's hands ({ hand, weight, strategy[], ev, action_ev[], equity, eqr }) of the player to act.
 * oppRange: players.<other>.range (a weight per combo, triangular index). oppCurve: postflop_study's players.<other>.curve
 * ({ hand, made, draws }). nActions: the node's number of actions. board: ["Ks", ...] or a string.
 */
export function blockerModel({ hands, oppRange, oppCurve, nActions, board }) {
  const boardCards = Array.isArray(board) ? board : String(board || '').match(/[2-9TJQKA][shdc]/gi) || [];
  const street = boardCards.length <= 3 ? 'flop' : boardCards.length === 4 ? 'turn' : 'river';
  const dead = new Set(boardCards.map(cardIndex));
  const live = (hands || []).filter((x) => x.weight > 0);

  const sumOf = (list) => {
    let w = 0, ev = 0, evW = 0, eq = 0, eqW = 0, eqr = 0, eqrW = 0;
    const mix = new Array(nActions).fill(0);
    const aev = new Array(nActions).fill(0);
    const aevW = new Array(nActions).fill(0);
    for (const x of list) {
      w += x.weight;
      const d = dealtOf(x);
      if (Number.isFinite(x.ev)) { ev += d * x.ev; evW += d; }
      if (Number.isFinite(x.equity)) { eq += d * x.equity; eqW += d; }
      if (Number.isFinite(x.eqr) && x.equity > 0) { eqr += d * x.eqr; eqrW += d; }
      for (let i = 0; i < nActions; i++) {
        mix[i] += x.weight * (x.strategy?.[i] ?? 0);
        const v = x.action_ev?.[i];
        if (Number.isFinite(v)) { const t = d * (x.strategy?.[i] ?? 0); aev[i] += t * v; aevW[i] += t; }
      }
    }
    if (!(w > 0)) return null;
    return {
      combos: w, ev: evW ? ev / evW : null, eq: eqW ? eq / eqW : null, eqr: eqrW ? eqr / eqrW : null,
      mix: mix.map((v) => v / w), aev: aev.map((v, i) => (aevW[i] ? v / aevW[i] : null)),
    };
  };
  const range = sumOf(live);

  // The opponent's range by class: the total weight, and the weight holding each card.
  const classTotal = new Map();
  const classByCard = new Map();
  let oppTotal = 0;
  const oppByCard = new Array(52).fill(0);
  for (const p of oppCurve || []) {
    const idx = comboIndex(p.hand);
    const w = idx >= 0 ? Number(oppRange?.[idx]) || 0 : 0;
    if (!(w > 0)) continue;
    const c = classOfMade(p.made, p.draws, street);
    classTotal.set(c.key, (classTotal.get(c.key) || 0) + w);
    if (!classByCard.has(c.key)) classByCard.set(c.key, new Array(52).fill(0));
    const per = classByCard.get(c.key);
    for (const card of [cardIndex(p.hand.slice(0, 2)), cardIndex(p.hand.slice(2, 4))]) { per[card] += w; oppByCard[card] += w; }
    oppTotal += w;
  }
  const classes = CLASSES.filter((c) => classTotal.has(c.key)).map((c) => ({ ...c, total: classTotal.get(c.key), share: classTotal.get(c.key) / oppTotal }));
  const groupTotal = (g) => classes.filter((c) => c.group === g).reduce((s, c) => s + c.total, 0);
  const valueTotal = groupTotal('value');
  const bluffTotal = groupTotal('bluff');

  const cards = [];
  for (const r of RANKS) {
    for (const s of 'shdc') {
      const card = r + s;
      const idx = cardIndex(card);
      const onBoard = dead.has(idx);
      const mine = onBoard ? [] : live.filter((x) => x.hand.slice(0, 2) === card || x.hand.slice(2, 4) === card);
      const v = sumOf(mine);
      const removedOf = (key) => (classTotal.get(key) ? classByCard.get(key)[idx] / classTotal.get(key) : 0);
      const groupRemoved = (g, total) => (total > 0 ? classes.filter((c) => c.group === g).reduce((x, c) => x + classByCard.get(c.key)[idx], 0) / total : 0);
      const card1 = {
        card, idx, onBoard, combos: v?.combos || 0, ev: v?.ev ?? null, eq: v?.eq ?? null, eqr: v?.eqr ?? null,
        mix: v?.mix || null,
        // points (0..1 fractions) and bb against the whole range
        dFreq: v && range ? v.mix.map((m, i) => m - range.mix[i]) : null,
        dEv: v && range ? v.aev.map((a, i) => (a != null && range.aev[i] != null ? a - range.aev[i] : null)) : null,
        removed: oppTotal > 0 ? oppByCard[idx] / oppTotal : 0,
        blocks: classes.map((c) => ({ key: c.key, label: c.label, group: c.group, share: c.share, removed: removedOf(c.key) })),
        valueRemoved: groupRemoved('value', valueTotal),
        bluffsRemoved: groupRemoved('bluff', bluffTotal),
      };
      cards.push(card1);
    }
  }
  return { range, cards, classes, street, totals: { opp: oppTotal, value: valueTotal, bluff: bluffTotal } };
}

/** Top n cards for one action: blockers raise its frequency most, unblockers lower it most (ties by card name). */
export function rankCards(model, action, which = 'blockers', n = 8) {
  const list = model.cards.filter((c) => !c.onBoard && c.dFreq && finite(c.dFreq[action]) != null);
  const sign = which === 'blockers' ? -1 : 1;
  return list.slice().sort((a, b) => sign * (a.dFreq[action] - b.dFreq[action]) || (a.card < b.card ? -1 : 1)).slice(0, n);
}

/** What colours the card grid: 'freq' (action's frequency change), 'ev' (its EV change) or 'value' (value removed). */
export function gridValue(card, show, action) {
  if (card.onBoard || !card.dFreq) return null;
  if (show === 'ev') return card.dEv?.[action] ?? null;
  if (show === 'value') return card.valueRemoved;
  return card.dFreq[action];
}
