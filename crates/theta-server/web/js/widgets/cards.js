// Playing cards: parsing, small card faces, and the board picker.
//
//   parseCards('As9c7h') -> ['As', '9c', '7h']
//   cardEl('As')                         a small face, coloured by suit
//   const board = await pickBoard({ title, min: 3, max: 5, value: 'As9c7h', fixed: 'As9c7h', dead: [] });
//
// pickBoard resolves to the cards as one string ("As9c7hTd"), or null when cancelled.

import { h } from '../dom.js';
import { openModal } from './modal.js';

export const RANKS = 'AKQJT98765432';
export const SUITS = 'shdc';
const SUIT_SIGN = { s: '♠', h: '♥', d: '♦', c: '♣' };
const SUIT_NAME = { s: 'spades', h: 'hearts', d: 'diamonds', c: 'clubs' };
const RANK_NAME = { A: 'Ace', K: 'King', Q: 'Queen', J: 'Jack', T: 'Ten' };

export function parseCards(text) {
  return (String(text || '').match(/[2-9TJQKA][shdc]/gi) || []).map((c) => c[0].toUpperCase() + c[1].toLowerCase());
}

export const cardName = (card) => `${RANK_NAME[card[0]] || card[0]} of ${SUIT_NAME[card[1]]}`;

export function cardEl(card) {
  return h('span', { class: `card suit-${card[1]}`, title: cardName(card), 'aria-label': cardName(card) }, card[0], h('span', { 'aria-hidden': 'true' }, SUIT_SIGN[card[1]]));
}

/** The cards of a board as faces, with gaps between flop, turn and river. */
export function boardEl(cards) {
  const list = Array.isArray(cards) ? cards : parseCards(cards);
  return h('span', { class: 'board' }, list.flatMap((card, i) => [i === 3 || i === 4 ? h('span', { class: 'board-gap' }) : null, cardEl(card)]));
}

export function pickBoard({ title = 'Board', min = 3, max = 5, value = '', fixed = '', dead = [], hint } = {}) {
  const locked = parseCards(fixed);
  const blocked = new Set(dead);
  let chosen = parseCards(value).filter((c) => !blocked.has(c));
  for (const card of locked) if (!chosen.includes(card)) chosen.push(card);
  chosen = [...locked, ...chosen.filter((c) => !locked.includes(c))].slice(0, max);

  const summary = h('div', { class: 'board-summary', 'aria-live': 'polite' });
  const buttons = new Map();
  const grid = h('div', { class: 'card-grid', role: 'group', 'aria-label': 'Cards' });
  for (const suit of SUITS) {
    const row = h('div', { class: 'card-row' });
    for (const rank of RANKS) {
      const card = rank + suit;
      const button = h('button', { type: 'button', class: `card-pick suit-${suit}`, 'aria-pressed': 'false', 'aria-label': cardName(card) }, rank, h('span', { 'aria-hidden': 'true' }, SUIT_SIGN[suit]));
      button.addEventListener('click', () => {
        if (chosen.includes(card)) chosen = chosen.filter((c) => c !== card);
        else if (chosen.length < max) chosen.push(card);
        draw();
      });
      buttons.set(card, button);
      row.append(button);
    }
    grid.append(row);
  }

  function draw() {
    for (const [card, button] of buttons) {
      button.setAttribute('aria-pressed', String(chosen.includes(card)));
      button.disabled = blocked.has(card) || locked.includes(card) || (!chosen.includes(card) && chosen.length >= max);
    }
    const street = ['', '', '', 'Flop', 'Turn', 'River'][chosen.length] || '';
    summary.replaceChildren(chosen.length ? boardEl(chosen) : h('span', { class: 'hint' }, 'No cards chosen'),
      h('span', { class: 'hint' }, ` ${chosen.length} of ${min === max ? max : `${min} to ${max}`} cards${street ? ` (${street})` : ''}`));
  }
  draw();

  const body = h('div', null, hint ? h('p', { class: 'hint' }, hint) : null, summary, grid);
  return openModal({
    title, body, width: 600,
    buttons: [
      { label: 'Cancel', value: null },
      { label: 'Clear', onClick: () => { chosen = [...locked]; draw(); return false; } },
      {
        label: 'OK', primary: true,
        onClick(modal) {
          if (chosen.length < min || (chosen.length > 0 && chosen.length < 3)) {
            modal.showError(min === max ? `Choose ${min} cards.` : `Choose ${min} to ${max} cards (a flop has three).`);
            return false;
          }
          return chosen.join('');
        },
      },
    ],
  }).result.then((v) => v ?? null);
}
