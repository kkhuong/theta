// theta app: the parts of a postflop spot's form that the 2-way (postflop.js) and the 3-way page (multiway.js) share: the
// board, a player's range, a card. A part edits its form in place and calls save().
import { h, clear, fmt, text, button, toast, dialog, handoff, named } from './ui.js';
import { checked } from './refusals.js';
import { asProblem } from './problem.js';
import { boardCards, typedBoard } from './boardtext.js';
import { openRangeEditor } from './editor.js';
import { readRange } from './rangetext.js';
import { importRange } from './rangeviewer.js';
import { RANKS, cellClass, classMeans, comboIndexes, comboRangeText, expandClasses } from './range.js';

const SUITS = ['s', 'h', 'd', 'c'];
const SUIT_GLYPH = { s: '♠', h: '♥', d: '♦', c: '♣' };
let serial = 0;

export function cardEl(c, small = false) {
  const s = c[1].toLowerCase();
  return h('span', { class: `card c-${s}${small ? ' sm' : ''}`, 'aria-label': c }, c[0].toUpperCase(), h('small', null, SUIT_GLYPH[s]));
}

function randomFlop() {
  const deck = [];
  for (const r of RANKS) for (const s of SUITS) deck.push(r + s);
  const out = [];
  while (out.length < 3) { const c = deck[Math.floor(Math.random() * deck.length)]; if (!out.includes(c)) out.push(c); }
  return out.join('');
}


/** The 52 cards to click. `press` marks those that are picked, and among them those that lie apart.
 * @param {string} name @param {(card: string) => void} onPick @returns {{ el: HTMLElement, press: (cards: string[], apart?: string[]) => void }} */
export function cardDeck(name, onPick) {
  const el = h('div', { class: 'deck', role: 'group', 'aria-label': name });
  for (const suit of SUITS) {
    for (const rank of [...RANKS].reverse()) {
      const card = rank + suit;
      el.append(h('button', { type: 'button', class: `s-${suit}`, 'data-card': card, title: card, 'aria-label': card, onclick: () => onPick(card) }, rank, h('span', { class: 'cd-s' }, SUIT_GLYPH[suit])));
    }
  }
  const press = (/** @type {string[]} */ cards, /** @type {string[]} */ apart = []) => {
    for (const key of /** @type {NodeListOf<HTMLElement>} */ (el.querySelectorAll('button'))) {
      const card = key.dataset.card || '';
      key.setAttribute('aria-pressed', String(cards.includes(card) || apart.includes(card)));
      key.classList.toggle('apart', apart.includes(card));
    }
  };
  return { el, press };
}

/** `cards` after a click on `c`: without it, or with it where there are fewer than `most`. @param {string[]} cards @param {string} c @param {number} most */
export const clicked = (cards, c, most) => (cards.includes(c) ? cards.filter((x) => x !== c) : cards.length < most ? [...cards, c] : cards);

/** The board: a deck to click, a text box that also reads shorthand (K72r), a random flop. `f.board` holds it. */
export function boardPicker(f, save) {
  const shown = h('div', { class: 'board-row' });
  const input = named('board', text(f.board, { mono: true, label: 'Board', placeholder: 'Kh7d2c' }));
  const deck = cardDeck('Pick board cards', (c) => {
    const now = clicked(cards(), c, 5).join('');
    if (now === cards().join('')) return;
    f.board = now;
    save(); sync();
  });
  const cards = () => boardCards(f.board);
  function sync() {
    const cs = cards();
    clear(shown, cs.map((c) => cardEl(c)), cs.length < 5 ? Array.from({ length: Math.max(0, 3 - cs.length) }, () => h('span', { class: 'card blank' }, '?')) : null,
      h('span', { class: 'small muted', style: { marginLeft: '6px' } }, cs.length === 3 ? 'flop' : cs.length === 4 ? 'turn' : cs.length === 5 ? 'river' : 'pick 3 to 5 cards'));
    deck.press(cs);
    if (document.activeElement !== input) write();
  }
  const HINT = 'Cards (Kh7d2c) or shorthand: J84dcs, K72r, K72tt, K72m';
  const hint = h('small', { class: 'fld-h', 'aria-live': 'polite' }, HINT);
  input.setAttribute('aria-describedby', hint.id = `board-hint-${++serial}`);
  input.addEventListener('input', () => {
    const t = input.value.trim();
    const { cards: cs, error } = typedBoard(t);
    hint.classList.toggle('err', Boolean(error));
    hint.textContent = error || (boardCards(t).length || !t ? HINT : `${t} = ${cs.join(' ')}`);
    if (error) return;
    f.board = cs.join('');
    save(); sync();
  });
  // Typed to the end: the field shows the cards. What is not read stays as it was typed, marked, and the form does not solve (`checked`).
  input.addEventListener('change', () => { if (input.dataset.unread === undefined) input.value = cards().join(''); });
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') input.dispatchEvent(new Event('change')); });
  checked(input, (t) => typedBoard(t).error);
  /** The form's board in the field, in place of what was typed. */
  function write() {
    const t = cards().join('');
    if (input.value === t) return;
    input.value = t;
    input.dispatchEvent(new Event('input'));
  }
  sync();
  return h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Board', h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { f.board = randomFlop(); save(); sync(); } }, 'Random flop')), shown, deck.el, input, hint);
}

/** A player's range: a small grid that opens the range editor, paste, and the ranges of the preflop solve on screen. `f[key]` holds
 *  the text; `label` names the player; `arg` is the API's name of the range (errors mark it). */
export function rangeInput(f, key, label, save, onTake = null, arg = null) {
  const mini = h('canvas', { width: 184, height: 184, 'aria-label': `${label} range, click to edit`, tabindex: 0 });
  const txt = h('div', { class: 'rin-text' });
  const info = h('div', { class: 'small' });
  let weights = null;
  async function load() {
    try {
      const p = await readRange(f[key]);
      weights = p.combos;
      info.className = 'small';
      let c = 0; for (const x of weights) c += x;
      info.textContent = `${label}, ${fmt.combos(c)} combos`;
      // (HRC's notation has no single combos: with one in it, the combos themselves.)
      txt.textContent = [...classMeans(weights)].every((m, k) => Math.abs(m - weights[comboIndexes(k)[0]]) < 1e-6) ? p.notation : comboRangeText(weights);
      drawMini(mini, classMeans(weights));
    } catch (e) { clear(info, `${label}: ${asProblem(e).plain}`); info.className = 'small err'; }
  }
  async function edit() {
    const w = await openRangeEditor({ title: `${label} range`, initial: weights });
    if (!w) return;
    f[key] = comboRangeText(w, 'pio') || 'AA:0';
    save(); load();
  }
  mini.addEventListener('click', edit);
  mini.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); edit(); } });
  const fromSolve = button('From preflop…', async () => {
    const src = handoff.ranges || [];
    if (!src.length) { toast('Solve a preflop spot and go to the flop decision: the players\' ranges are offered here.'); return; }
    const pick = await dialog({ title: `${label} range from the preflop solve`, body: h('p', { class: 'small muted' }, `At ${src[0].where}`), buttons: [...src.map((s, i) => [s.label, i, '']), ['Cancel', null]] });
    if (pick == null) return;
    const sw = src[pick].weights; f[key] = comboRangeText(sw.length === 1326 ? Float64Array.from(sw) : expandClasses(sw), 'pio') || 'AA:0';
    save(); load();
    onTake?.(src[pick]);
  }, { kind: 'sm', title: 'A player\'s range at the node you looked at in Preflop, with the line\'s folded players' });
  const paste = button('Paste', async () => {
    const w = await importRange({ title: `${label} range: paste HRC, Pio or GTO Wizard text` });
    if (!w) return;
    f[key] = comboRangeText(w.combos, 'pio') || 'AA:0';
    save(); load();
  }, { kind: 'sm' });
  load();
  return h('div', { class: 'rin', 'data-arg': arg }, mini, h('div', { class: 'rin-side' }, info, txt, h('div', { class: 'rin-btns' }, button('Edit', edit, { kind: 'sm' }), paste, fromSolve)));
}

function drawMini(canvas, w) {
  const ctx = canvas.getContext('2d');
  const size = canvas.width;
  const cell = size / 13;
  const st = getComputedStyle(canvas);
  ctx.fillStyle = st.getPropertyValue('--rv-gap').trim() || '#fff';
  ctx.fillRect(0, 0, size, size);
  for (let i = 0; i < 13; i++) {
    for (let j = 0; j < 13; j++) {
      const k = cellClass(i, j);
      ctx.fillStyle = st.getPropertyValue('--rv-empty').trim() || '#eee';
      ctx.fillRect(j * cell, i * cell, cell - 1, cell - 1);
      if (w[k] > 0) {
        ctx.fillStyle = st.getPropertyValue('--range').trim() || '#4f79b8';
        const ht = (cell - 1) * Math.min(1, w[k]);
        ctx.fillRect(j * cell, i * cell + (cell - 1) - ht, cell - 1, ht);
      }
    }
  }
}
