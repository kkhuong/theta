// theta app: the Turn cards view (operation postflop_turn_cards). A turn decision read by what the
// turn card did to the flop: overcard, pairs the top card, pairs a lower card, flush card (3rd or
// 4th of a suit), straight card (a straight becomes possible), blank. A card can be in two groups.
// One row per group: how many cards, the player's action frequencies (weighted by the combos the
// player holds after each card), EV and equity; click a group for its cards, a card to go there.
// The idea comes from GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0); theta's own code.
//
//   openTurnCards({ handle, path, onPick(path) })   path: a Pio path at or after the turn card's chance node

import { run } from './api.js';
import { decorate } from './actions.js';
import { h, clear, fmt, icon, ICONS, toast, problemEl } from './ui.js';

const CARD = /^[2-9TJQKA][cdhs]$/i;

/** Splits a Pio path into the flop line up to the turn card and the turn actions after it. @param {string} path @param {boolean} isChance */
export function turnSplit(path, isChance) {
  const t = String(path || '').split(':');
  if (isChance) return { line: t.join(':'), after: '' };
  // The first card token after the root ("r:0") is the turn card.
  const k = t.findIndex((x, i) => i >= 2 && CARD.test(x));
  if (k < 0) return null;
  return { line: t.slice(0, k).join(':'), after: t.slice(k + 1).join(':'), card: t[k] };
}

/** @param {{ handle: string, path: string, isChance?: boolean, onPick?: (card: string) => void }} options */
export async function openTurnCards({ handle, path, isChance = false, onPick }) {
  const split = turnSplit(path, isChance);
  if (!split) { toast('Walk the action to the turn first', 'error'); return; }
  const d = h('dialog', { class: 'dlg', style: { width: 'min(980px, calc(100vw - 32px))' } });
  const body = h('div', { class: 'dlg-body rp' }, h('p', { class: 'small muted' }, 'Reading every turn card…'));
  const close = () => { d.close(); d.remove(); };
  d.append(h('header', null, h('h2', null, 'Turn cards'), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))), body);
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();
  let r;
  try { r = await run('postflop_turn_cards', { handle, line: split.line, after: split.after }); } catch (e) { clear(body, problemEl(e)); return; }
  /** @type {Array<{ key: string, label: string }>} */
  const keys = [];
  for (const g of r.groups || []) for (const a of g.actions || []) if (!keys.some((k) => k.key === a.key)) keys.push({ key: a.key, label: a.label });
  const deco = decorate(keys.map((k) => ({ ...k, kind: k.key === 'allin' ? 'allin' : k.key.split(' ')[0], size: Number(k.key.split(' ')[1]) || 1e9 })));
  /** @param {Array<{ key: string, frequency: number }> | null | undefined} list @param {string} key */
  const freq = (list, key) => list?.find((a) => a.key === key)?.frequency ?? 0;
  /** @param {Array<{ key: string, frequency: number }> | null | undefined} list */
  const bar = (list) => h('span', { class: 'st-strat', title: deco.map((a) => `${a.label} ${fmt.pct(freq(list, a.key))}`).join('\n') }, deco.map((a) => h('span', { style: { width: `${freq(list, a.key) * 100}%`, background: a.color } })));
  const cardsEl = h('div', { class: 'rp-scroll' });
  /** @param {NonNullable<import('#types/operations').Answers['postflop_turn_cards']['groups']>[number]} g */
  const showCards = (g) => {
    const list = (r.cards || []).filter((c) => (c.groups || []).includes(g.group));
    clear(cardsEl, h('h3', { class: 'sec-t' }, `${g.label}: ${list.length} cards`),
      h('table', { class: 'tbl rp-tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Card'), h('th', null, 'Also'), h('th', { class: 'num' }, 'Combos'), h('th', { class: 'num' }, 'EV'), h('th', { class: 'num' }, 'Equity'), h('th', null, r.player), deco.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))))),
        h('tbody', null, list.map((c) => {
          const tr = h('tr', { class: 'st-row', tabindex: 0, title: 'Go to this turn card' },
            h('td', { class: 'mono' }, c.card), h('td', { class: 'small muted' }, (c.groups || []).filter((x) => x !== g.group).join(', ')),
            h('td', { class: 'num' }, fmt.combos(c.combos)), h('td', { class: 'num' }, fmt.num(c.ev, 2)), h('td', { class: 'num' }, fmt.pct1(c.equity)),
            h('td', { class: 'rp-barcell' }, bar(c.actions)), deco.map((a) => h('td', { class: 'num' }, fmt.pct(freq(c.actions, a.key)))));
          tr.addEventListener('click', () => { const p = [split.line, c.card, split.after].filter(Boolean).join(':'); close(); onPick?.(p); });
          return tr;
        }))));
  };
  const legend = h('div', { class: 'rp-legend small' }, h('b', null, r.player), deco.map((a) => h('span', null, h('span', { class: 'sw', style: { background: a.color } }), a.label)));
  clear(body,
    h('p', { class: 'small muted' }, `${r.player} on the turn of ${r.board}${split.after ? ` after ${split.after}` : ''}: each kind of turn card, weighted by the combos ${r.player} holds after it. A card can be in two groups.`),
    legend,
    h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Turn card'), h('th', { class: 'num' }, 'Cards'), h('th', { class: 'num' }, 'EV'), h('th', { class: 'num' }, 'Equity'), h('th', null, r.player), deco.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))))),
      h('tbody', null, (r.groups || []).map((g) => {
        const tr = h('tr', { class: 'st-row', tabindex: 0, title: `The ${g.cards} cards: ${(g.card_list || []).join(' ')}` },
          h('td', null, g.label), h('td', { class: 'num' }, g.cards), h('td', { class: 'num' }, fmt.num(g.ev, 2)), h('td', { class: 'num' }, fmt.pct1(g.equity)),
          h('td', { class: 'rp-barcell' }, bar(g.actions)), deco.map((a) => h('td', { class: 'num' }, fmt.pct(freq(g.actions, a.key)))));
        tr.addEventListener('click', () => showCards(g));
        tr.addEventListener('keydown', (e) => { if (e.key === 'Enter') showCards(g); });
        return tr;
      })))),
    cardsEl);
}
