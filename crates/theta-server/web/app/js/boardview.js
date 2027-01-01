// theta app: postflop decisions of a Monte Carlo (full) preflop hand on a board. Strategies after
// the flop are kept per bucket; a board maps them back onto the combos (the server's export, one
// CSV per action), averaged into the 169 classes by how often each combo gets there.
//
//   boardPicker({ need, board, onApply })   a board field (typed or picked from a deck); `need` cards
//   loadBoard(solver, path, acts, board)    { avg: { reach, actions, ev }, combos: [{ hand, cls, reach, s[], ev[] }] }
//   comboTable(data, deco, { unit })        the per-combo table with class and suit filters

import { h, clear, fmt, button, toast } from './ui.js';
import { NOT_SOLVED_HAND } from './rarespots.js';
import { averageCombos } from './handdata.js';

/** @typedef {import('./actions.js').Decorated<{ kind: string, label: string }>} Deco */
/** A combo: how much of it there is, how often and with what EV each action. @typedef {{ hand: string, cls: string, reach: number, s: number[], ev: Array<number | null>, unsolved?: boolean }} ComboRow (unsolved: no strategy, rarespots.js) */

const RANKS = 'AKQJT98765432';
const SUITS = [['s', '♠'], ['h', '♥'], ['d', '♦'], ['c', '♣']];
/** "AhKd" -> "AKo" (the class name the grid uses). @param {string} hand */
function classOf(hand) {
  const order = '23456789TJQKA';
  const [a, b] = [hand.slice(0, 2), hand.slice(2, 4)].sort((x, y) => order.indexOf(y[0]) - order.indexOf(x[0]));
  return a[0] === b[0] ? a[0] + b[0] : `${a[0]}${b[0]}${a[1] === b[1] ? 's' : 'o'}`;
}
/** @param {unknown} t */
const cardsOf = (t) => (String(t).replace(/\s+/g, '').match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());

/** A board field: typed ("Ks8d3c") or clicked on a deck; Show applies it.
 *  @param {{ need: number, board?: string, onApply: (board: string) => void }} options */
export function boardPicker({ need, board = '', onApply }) {
  let cards = cardsOf(board).slice(0, need);
  const input = h('input', { type: 'text', class: 'mono bv-in', value: cards.join(''), placeholder: need === 3 ? 'Ks8d3c' : need === 4 ? 'Ks8d3c2h' : 'Ks8d3c2h7s', 'aria-label': 'Board', spellcheck: 'false' });
  const deck = h('div', { class: 'bv-deck', role: 'group', 'aria-label': 'Pick the board cards' });
  const err = h('span', { class: 'err small' });
  function drawDeck() {
    clear(deck, SUITS.map(([s, sym]) => h('div', { class: 'bv-suit' }, [...RANKS].map((r) => {
      const c = r + s;
      const on = cards.includes(c);
      const b = h('button', { type: 'button', class: `bv-card s-${s}${on ? ' on' : ''}`, 'aria-pressed': String(on), title: c, disabled: !on && cards.length >= need }, r, h('span', { 'aria-hidden': 'true' }, sym));
      b.addEventListener('click', () => { cards = on ? cards.filter((x) => x !== c) : [...cards, c]; input.value = cards.join(''); drawDeck(); });
      return b;
    }))));
  }
  input.addEventListener('input', () => { cards = cardsOf(input.value).slice(0, need); drawDeck(); });
  const apply = () => {
    const c = cardsOf(input.value);
    if (c.length !== need || new Set(c).size !== need) { err.textContent = `Enter ${need} different cards, like ${input.placeholder}.`; return; }
    err.textContent = '';
    onApply(c.join(''));
  };
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { apply(); e.preventDefault(); e.stopPropagation(); } });
  const random = button('Random', () => {
    const all = SUITS.flatMap(([s]) => [...RANKS].map((r) => r + s)).filter((c) => !cards.includes(c));
    while (cards.length < need) cards.push(all.splice(Math.floor(Math.random() * all.length), 1)[0]);
    input.value = cards.join('');
    drawDeck();
  }, { kind: 'ghost sm' });
  drawDeck();
  return h('div', { class: 'bv-pick' },
    h('p', { class: 'small muted' }, `Strategies after the flop depend on the board: ${need === 3 ? 'the flop' : need === 4 ? 'the flop and the turn' : 'the whole board'}. Each cell then averages the hand's combos, weighted by how often they get here.`),
    h('div', { class: 'row', style: { alignItems: 'center', gap: '6px' } }, input, button('Show', apply, { kind: 'sm primary' }), random, button('Clear', () => { cards = []; input.value = ''; drawDeck(); }, { kind: 'ghost sm' }), err),
    deck);
}

/** Per-combo CSV lines (Hand,Class,Reach,Strategy,Played,EV) of every action -> classes and combos.
 *  @param {any} solver @param {string} path @param {Array<{ label?: string }>} acts @param {string} board (any: solve.js, which is not checked yet) */
export async function loadBoard(solver, path, acts, board) {
  let csvs;
  try {
    csvs = await solver.boardView(path, acts, board);
  } catch (e) {
    // A viewer save shown from its file: its combos come from json_export.
    if (!solver.current?.session && /\.hrcv$/i.test(solver.current?.file || '') && solver.viewerCombos) return fromViewer(await solver.viewerCombos(path, board), acts.length);
    throw e;
  }
  const avg = averageCombos(csvs);
  /** @type {Map<string, ComboRow>} */
  const byHand = new Map();
  csvs.forEach((/** @type {string} */ csv, /** @type {number} */ a) => {
    for (const line of csv.split('\n').slice(1)) {
      const [hand, cls, reach, s, , e] = line.split(',');
      if (!hand || !s) continue;
      let x = byHand.get(hand);
      if (!x) { x = { hand, cls, reach: Number(reach) || 0, s: new Array(acts.length).fill(0), ev: new Array(acts.length).fill(null) }; byHand.set(hand, x); }
      if (Number.isFinite(Number(s))) x.s[a] = Number(s); else x.unsolved = true;
      const ev = Number(e);
      x.ev[a] = e != null && e.trim() !== '' && Number.isFinite(ev) ? ev : null;
    }
  });
  return { avg, combos: [...byHand.values()] };
}

/** A viewer save's combos (solve.js viewerCombos: [{ hand, reach, strategy[], ev[] }]) in the CSV's shape.
 *  @param {Array<{ hand: string, reach?: number, strategy?: number[], ev?: Array<number | null> }>} list @param {number} n */
function fromViewer(list, n) {
  const combos = list.map((x) => ({ hand: x.hand, cls: classOf(x.hand), reach: x.reach ?? 1, unsolved: !!x.strategy?.some((f) => f == null), s: Array.from({ length: n }, (_, i) => x.strategy?.[i] ?? 0), ev: Array.from({ length: n }, (_, i) => x.ev?.[i] ?? null) }));
  const csvs = Array.from({ length: n }, (_, a) => ['Hand,Class,Reach,Strategy,Played,EV', ...combos.map((c) => `${c.hand},${c.cls},${c.reach},${c.unsolved ? 'n/a' : c.s[a] ?? 0},0,${c.ev[a] ?? ''}`)].join('\n'));
  return { avg: averageCombos(csvs), combos };
}

/** A combo's EV over what it does, null where no action has one. @param {ComboRow} c */
const evOf = (c) => (c.ev.some((x) => x != null) ? c.s.reduce((sum, f, i) => sum + f * (c.ev[i] ?? 0), 0) : null);

/** The combos of the board view as the range viewer's suit-level data: Map(class -> [{ hand, w, s, ev, aev }]). @param {ComboRow[]} combos */
export function combosMap(combos) {
  const m = new Map();
  for (const c of combos) {
    if (!(c.reach > 0)) continue;
    const ev = evOf(c);
    const list = m.get(c.cls) || [];
    list.push({ hand: c.hand, w: Math.min(1, c.reach), s: c.s, unsolved: c.unsolved, ev, aev: c.ev });
    m.set(c.cls, list);
  }
  return m;
}

/** The per-combo table: class filter (text), suit of the high and the low card, sorted by reach.
 *  @param {{ combos: ComboRow[] }} data @param {Deco[]} deco @param {{ unit?: string }} [options] */
export function comboTable(data, deco, { unit = '' } = {}) {
  const cls = h('input', { type: 'text', class: 'mono', placeholder: 'AK, 99, T9s', 'aria-label': 'Hand class filter', style: { width: '110px' } });
  /** @param {string} label */
  const suitSel = (label) => h('select', { 'aria-label': label }, h('option', { value: '' }, `${label}: any`), SUITS.map(([s, sym]) => h('option', { value: s }, `${label}: ${sym}`)));
  const hi = suitSel('High card');
  const lo = suitSel('Low card');
  const tbody = h('tbody');
  const count = h('span', { class: 'small faint' });
  function draw() {
    const want = cls.value.trim().toUpperCase().split(/[\s,]+/).filter(Boolean);
    const rows = data.combos.filter((c) => c.reach > 0.0005
      && (!want.length || want.some((w) => c.cls.toUpperCase().startsWith(w)))
      && (!hi.value || c.hand[1] === hi.value) && (!lo.value || c.hand[3] === lo.value))
      .sort((a, b) => b.reach - a.reach);
    count.textContent = `${rows.length} combos`;
    clear(tbody, rows.slice(0, 400).map((c) => {
      const ev = evOf(c);
      return h('tr', null, h('td', { class: 'mono' }, c.hand), h('td', { class: 'num' }, fmt.pct1(Math.min(1, c.reach))),
        deco.map((a) => h('td', { class: 'num', title: c.unsolved ? NOT_SOLVED_HAND : null }, fmt.pct1(c.unsolved ? null : c.s[a.index]))), h('td', { class: 'num' }, ev == null ? '–' : fmt.signed(ev, 2)));
    }));
  }
  for (const x of [cls, hi, lo]) x.addEventListener('input', draw);
  for (const x of [hi, lo]) x.addEventListener('change', draw);
  draw();
  return h('div', { class: 'sec bv-combos' },
    h('div', { class: 'sec-t' }, 'Combos on this board', count),
    h('div', { class: 'row', style: { gap: '6px', flexWrap: 'wrap' } }, cls, hi, lo, button('Clear', () => { cls.value = ''; hi.value = ''; lo.value = ''; draw(); }, { kind: 'ghost sm' })),
    h('div', { class: 'bv-tblwrap' }, h('table', { class: 'tbl' }, h('thead', null, h('tr', null, h('th', null, 'Combo'), h('th', { class: 'num' }, 'Reach'), deco.map((a) => h('th', { class: 'num' }, h('span', { class: 'sw', style: { background: a.color } }), ' ', a.label)), h('th', { class: 'num' }, `EV${unit ? ` (${unit})` : ''}`))), tbody)));
}

export { cardsOf, toast };
