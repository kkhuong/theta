// Boards for the Lab interface: a lenient parser for typed boards and the card picker.
//
// parseBoard accepts, in any case and with or without spaces or commas:
//   "Jh9d3d"           every card with its suit
//   "J84dcs"           the ranks first, then their suits in the same order (Jd 8c 4s)
//   "Jh93dd"           some cards with suits, the others' suits at the end, in order (Jh 9d 3d)
//   "K72r"  rainbow    "K72tt" two-tone    "K72m" monotone   (also "rainbow", "twotone", "mono")
// A texture picks one board of that kind, always the same one: the ranks high to low, with the
// first suits in the order spades, hearts, diamonds, clubs that give the texture (K72r = Ks7h2d,
// K72tt = Ks7s2h, K72m = Ks7s2s).

import { h } from '../../js/dom.js';
import { icon } from './icons.js';

export const RANKS = 'AKQJT98765432';
export const SUITS = 'shdc';
const SUIT_GLYPH = { s: '♠\uFE0E', h: '♥\uFE0E', d: '♦\uFE0E', c: '♣\uFE0E' };
const SUIT_NAME = { s: 'spades', h: 'hearts', d: 'diamonds', c: 'clubs' };
const TEXTURES = [['rainbow', 'r'], ['twotone', 'tt'], ['twotones', 'tt'], ['monotone', 'm'], ['mono', 'm'], ['tt', 'tt'], ['r', 'r'], ['m', 'm']];

const isRank = (c) => RANKS.includes(c.toUpperCase());
const isSuit = (c) => SUITS.includes(c);
const card = (rank, suit) => rank.toUpperCase() + suit;

/** "Ks7h2d" -> ["Ks", "7h", "2d"]. */
export const cardsOf = (board) => String(board || '').match(/[2-9TJQKA][shdc]/g) || [];

/**
 * A typed board as cards: { cards: ["Ks", "7h", "2d"] } or { error }. `need` (3, 4 or 5) is how
 * many cards are wanted; a texture letter is only read as one where the ranks before it make
 * that many cards.
 */
export function parseBoard(text, need = null) {
  const s = String(text || '').toLowerCase().replace(/[\s,;-]+/g, '');
  if (!s) return { error: 'Enter a board.' };
  for (const [word, kind] of TEXTURES) {
    if (!s.endsWith(word)) continue;
    const ranks = s.slice(0, -word.length);
    if (![...ranks].every(isRank) || !ranks.length) continue;
    if (need != null && ranks.length !== need) continue;
    return textured(ranks, kind);
  }
  // A run of suits at the end belongs to the cards written without one, in order.
  let end = s.length;
  while (end > 0 && isSuit(s[end - 1])) end -= 1;
  const tail = s.slice(end);
  const body = s.slice(0, end);
  const items = [];
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (!isRank(c)) return { error: `"${text}": ${c.toUpperCase()} is not a rank.` };
    const next = body[i + 1];
    if (next && isSuit(next)) { items.push(card(c, next)); i += 1; } else items.push(c);
  }
  const bare = items.filter((x) => x.length === 1).length;
  let suits = [...tail];
  // "Ks7h2d": the body is "Ks7h2" and the tail "d" -- the last card's own suit.
  if (bare !== suits.length) return { error: bare > suits.length ? 'Give every card a suit, or end with r, tt or m (rainbow, two-tone, monotone).' : 'More suits than cards.' };
  const cards = items.map((x) => (x.length === 1 ? card(x, suits.shift()) : x));
  return check(cards, need);
}

function check(cards, need) {
  if (new Set(cards).size !== cards.length) return { error: 'A card appears twice.' };
  if (need != null && cards.length !== need) return { error: `Enter ${need} cards${need === 3 ? ' (a flop)' : need === 4 ? ' (flop and turn)' : ' (the whole board)'}.` };
  if (cards.length < 3 || cards.length > 5) return { error: 'A board has 3 to 5 cards.' };
  return { cards };
}

/** The first board, in the canonical order, with these ranks and this texture. */
function textured(ranksText, kind) {
  const ranks = [...ranksText].map((r) => r.toUpperCase()).sort((a, b) => RANKS.indexOf(a) - RANKS.indexOf(b));
  const n = ranks.length;
  const ok = (suits) => {
    const counts = {};
    for (const x of suits) counts[x] = (counts[x] || 0) + 1;
    const distinct = Object.keys(counts).length;
    if (kind === 'r') return distinct === n;
    if (kind === 'm') return distinct === 1;
    return distinct === 2 && Math.max(...Object.values(counts)) <= 2;
  };
  const suits = new Array(n);
  let found = null;
  (function walk(i) {
    if (found) return;
    if (i === n) {
      const cards = ranks.map((r, k) => card(r, suits[k]));
      if (new Set(cards).size === n && ok(suits)) found = cards;
      return;
    }
    for (const x of SUITS) { suits[i] = x; walk(i + 1); if (found) return; }
  })(0);
  if (!found) {
    const name = kind === 'r' ? 'rainbow' : kind === 'm' ? 'monotone' : 'two-tone';
    return { error: `There is no ${name} board with ${ranks.join('')}.` };
  }
  return check(found, null);
}

/** A card face: the rank over a large faint suit, in the four-colour deck. */
export function cardFace(c, { size = '' } = {}) {
  if (!c) return h('span', { class: `lab-cardface empty sz-${size || 'm'}` }, h('b', null, '?'));
  const suit = c[1];
  return h('span', { class: `lab-cardface ${suit} sz-${size || 'm'}`, 'aria-label': `${c[0]} of ${SUIT_NAME[suit]}` }, h('i', { 'aria-hidden': 'true' }, SUIT_GLYPH[suit]), h('b', null, c[0]));
}

/**
 * The board picker: slots for the cards (those already dealt kept), the 52 cards in rows by suit,
 * a field to type a board, Random Pick, Clear All and Continue. Resolves to the board ("Ks7h2d")
 * or null.
 */
export function pickBoard({ need = 3, fixed = [], current = [], title = 'Select board cards' } = {}) {
  return new Promise((resolve) => {
    const picked = [...fixed, ...current.slice(fixed.length)].slice(0, need);
    const back = h('div', { class: 'lab-modal-back' });
    const slots = h('div', { class: 'lab-slots' });
    const grid = h('div', { class: 'lab-deck', role: 'grid', 'aria-label': 'Cards' });
    const typed = h('input', { type: 'text', class: 'lab-input wide', placeholder: need === 3 ? 'Type a flop: Jh9d3d, J84dcs, K72r, K72tt, K72m' : fixed.length ? `Type the ${need === 4 ? 'turn' : 'river'} card, e.g. 5c` : 'Type the board, e.g. Jh9d3d5c', spellcheck: false, 'aria-label': 'Type a board' });
    typed.dataset.ownEnter = '1';
    const note = h('p', { class: 'lab-modal-note', role: 'status' });
    const cont = h('button', { type: 'button', class: 'lab-continue' }, 'Continue');
    const random = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Random Pick');
    const clearAll = h('button', { type: 'button', class: 'lab-ghostbtn' }, 'Clear All');
    const close = h('button', { type: 'button', class: 'lab-modal-x', 'aria-label': 'Close' }, '✕');
    const street = (i) => (i < 3 ? 'Flop' : i === 3 ? 'Turn' : 'River');

    function draw() {
      slots.replaceChildren();
      let label = null;
      let group = null;
      for (let i = 0; i < need; i++) {
        if (street(i) !== label) {
          label = street(i);
          if (group) slots.append(h('span', { class: 'lab-slot-sep', 'aria-hidden': 'true' }));
          group = h('div', { class: 'lab-slot-group' }, h('span', { class: 'lab-slot-label' }, label), h('div', { class: 'lab-slot-row' }));
          slots.append(group);
        }
        const c = picked[i];
        const locked = i < fixed.length;
        const b = h('button', { type: 'button', class: `lab-slot ${i === picked.length ? 'active' : ''} ${locked ? 'locked' : ''}`, title: locked ? 'Dealt already' : c ? 'Take this card back' : '' }, cardFace(c, { size: 'xl' }));
        if (c && !locked) b.addEventListener('click', () => { picked.splice(i, 1); draw(); });
        group.lastChild.append(b);
      }
      for (const b of grid.querySelectorAll('button')) {
        const on = picked.includes(b.dataset.card);
        b.classList.toggle('chosen', on);
        b.disabled = picked.slice(0, fixed.length).includes(b.dataset.card);
      }
      cont.disabled = picked.length !== need;
    }
    for (const suit of SUITS) {
      for (const rank of RANKS) {
        const c = rank + suit;
        const b = h('button', { type: 'button', 'data-card': c }, cardFace(c, { size: 'l' }));
        b.addEventListener('click', () => {
          const at = picked.indexOf(c);
          if (at >= fixed.length) picked.splice(at, 1);
          else if (at < 0 && picked.length < need) picked.push(c);
          note.textContent = '';
          draw();
        });
        grid.append(b);
      }
    }
    typed.addEventListener('input', () => {
      if (!typed.value.trim()) { note.textContent = ''; return; }
      const fixedText = fixed.join('');
      let r = parseBoard(typed.value, need);
      // Only the new cards typed: put the dealt ones in front.
      if (r.error && fixed.length) {
        const more = parseBoard(fixedText + typed.value.replace(/\s+/g, ''), need);
        if (!more.error) r = more;
      }
      if (r.error) { note.textContent = r.error; note.classList.add('bad'); return; }
      if (fixed.length && r.cards.slice(0, fixed.length).join('') !== fixedText) { note.textContent = `The board so far is ${fixedText}.`; note.classList.add('bad'); return; }
      note.classList.remove('bad');
      note.textContent = r.cards.join(' ');
      picked.splice(0, picked.length, ...r.cards);
      draw();
    });
    typed.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !cont.disabled) { e.preventDefault(); done(picked.join('')); } });
    random.addEventListener('click', () => {
      const deck = [];
      for (const suit of SUITS) for (const rank of RANKS) if (!picked.includes(rank + suit)) deck.push(rank + suit);
      while (picked.length < need) picked.push(deck.splice(Math.floor(Math.random() * deck.length), 1)[0]);
      draw();
    });
    clearAll.addEventListener('click', () => { picked.splice(fixed.length); typed.value = ''; note.textContent = ''; draw(); });
    cont.addEventListener('click', () => done(picked.join('')));
    close.addEventListener('click', () => done(null));
    back.addEventListener('click', (e) => { if (e.target === back) done(null); });
    const onKey = (e) => {
      if (e.key === 'Escape') done(null);
      else if (e.key === 'Enter' && e.target !== typed && !e.target.closest?.('button') && picked.length === need) done(picked.join(''));
    };
    document.addEventListener('keydown', onKey);

    function done(value) {
      document.removeEventListener('keydown', onKey);
      back.remove();
      resolve(value);
    }

    const dialog = h('div', { class: 'lab-modal', role: 'dialog', 'aria-modal': 'true', 'aria-label': title },
      close,
      h('h2', null, title),
      h('p', { class: 'lab-modal-sub' }, 'Select or random pick board cards, or type them.'),
      slots,
      h('div', { class: 'lab-modal-type' }, icon('spot', 16), typed),
      note,
      h('hr', { class: 'lab-sep' }),
      grid,
      h('div', { class: 'lab-modal-foot' }, random, clearAll, h('span', { class: 'grow' }), cont));
    back.append(dialog);
    document.body.append(back);
    draw();
    typed.focus();
  });
}
