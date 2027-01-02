// theta app: the cards of a decision strip (simsmodel.js stripCards), for every page that walks a hand by its actions:
// a street card, a seat with its actions, the seats that folded as one card, the end of the hand.
//
//   stripCard(card, does) -> Node
//   keepInView(strip)          scrolls the strip sideways to the card it stands on
//
// does: {
//   goTo(index)                opens the decision of a card
//   play(index, token)         takes an action there
//   openFolds(index)           shows a run of folds one by one
//   canGo(index), openStreet   optional: which street cards lead somewhere; the street whose page is open
//   amount(x)                  optional: how the page writes a pot or a stack (bb of simsmodel.js)
//   streetTools(card), cardTools(card)   optional: [{ label, title, run, off }] under a street card, under the current card
// }

/** @typedef {import('./simsmodel.js').StripCard | import('./simsmodel.js').FoldsCard} Card */
/** @typedef {{ label: string, title?: string, run: () => unknown, off?: string | null | false, key?: string }} CardTool */
/**
 * @typedef {{ goTo: (index: number) => unknown, play: (index: number, token: string) => unknown, openFolds: (index: number) => unknown, canGo?: (index: number) => boolean, openStreet?: string | null,
 *   amount?: (x: import('./ui.js').Num) => string, streetTools?: (c: import('./simsmodel.js').StreetCard) => CardTool[] | undefined, cardTools?: (c: import('./simsmodel.js').SeatCard) => CardTool[] | undefined }} Does
 */

import { h, icon, toast, ICONS } from './ui.js';
import { ACTION_COLORS } from './actions.js';
import { bb, cardText, pct } from './simsmodel.js';

/** A playing card in the four-colour deck: white text on the suit's colour. @param {string} id @param {string} [cls] */
export function cardChip(id, cls = 'sm-card') {
  const c = cardText(id);
  return h('span', { class: cls, style: { background: c.color } }, c.t);
}

const swatch = (/** @type {string} */ color) => h('span', { class: 'sm-sw', style: { background: color }, 'aria-hidden': 'true' });
const tools = (/** @type {CardTool[]} */ list = []) => list.map((t) => h('button', { type: 'button', class: 'sm-tool', 'aria-disabled': t.off ? 'true' : null, title: t.off || t.title || '', onclick: t.off ? () => toast(t.off) : t.run }, t.label));

/** @param {import('./simsmodel.js').StreetCard} c @param {string} cls @param {Does} does */
function streetCard(c, cls, does) {
  const go = c.index != null && (does.canGo?.(c.index) ?? true) ? () => does.goTo(c.index) : null;
  return h('div', { class: cls },
    h('button', { type: 'button', class: 'sm-card-h', title: go ? `Go to the ${c.street.toLowerCase()}` : '', onclick: go || (() => {}) },
      h('span', { class: 'sm-street' }, c.street), h('span', { class: 'sm-pot' }, c.pot != null ? (does.amount ?? bb)(c.pot) : '')),
    h('div', { class: 'sm-cards' }, c.cards.map((id) => cardChip(id)), c.empty ? h('span', { class: 'sm-card-empty', title: 'Pick the card' }) : null),
    tools(does.streetTools?.(c)));
}

/** @param {import('./simsmodel.js').FoldsCard} c @param {string} cls @param {Does} does */
function foldsCard(c, cls, does) {
  return h('div', { class: cls },
    h('button', { type: 'button', class: 'sm-card-h', title: `Show ${c.from}–${c.to} one by one`, 'aria-label': `${c.from} to ${c.to} fold: show each seat`, onclick: () => does.openFolds(c.index) },
      h('span', { class: 'sm-pos' }, `${c.from}–${c.to}`)),
    h('span', { class: 'sm-act sm-chosen', title: `All ${c.count} fold at ${pct(c.freq)}` }, swatch(ACTION_COLORS.fold), h('span', { class: 'sm-act-t' }, `Fold ×${c.count}`), h('b', null, pct(c.freq))));
}

/** @param {import('./simsmodel.js').SeatCard} c @param {string} cls @param {Does} does */
function seatCard(c, cls, does) {
  const isCur = c.status === 'cur';
  const acts = c.acts.length ? c.acts.map((a) => h('button', {
    type: 'button', class: `sm-act${a.chosen && !isCur ? ' sm-chosen' : ''}${isCur ? ' sm-play' : ''}${!a.freq ? ' sm-zero' : ''}`,
    title: isCur ? `Play ${a.label} (at ${pct(a.freq)} frequency)` : a.chosen ? 'Follow the line' : `Take ${a.label} here instead`,
    onclick: (e) => { e.stopPropagation(); does.play(c.index, a.token); },
  }, swatch(a.color), h('span', { class: 'sm-act-t' }, a.label), h('b', null, pct(a.freq)))) : [h('span', { class: 'sm-act sm-chosen' }, swatch('#D0D0D0'), 'to act')];
  return h('div', { class: cls },
    h('button', { type: 'button', class: 'sm-card-h', title: `Open ${c.pos}'s decision`, onclick: () => does.goTo(c.index) },
      h('span', { class: 'sm-pos' }, c.pos), c.locked ? h('span', { class: 'sm-locked', title: 'Nodelocked: not the solved strategy' }, icon(ICONS.lock, 11)) : null, c.stack == null ? null : h('span', { class: 'sm-stack' }, (does.amount ?? bb)(c.stack))),
    c.name ? h('span', { class: 'sm-name' }, c.name) : null,
    acts,
    isCur && does.cardTools ? h('div', { class: 'sm-tools' }, tools(does.cardTools(c))) : null);
}

/** @param {Card} c @param {Does} does */
export function stripCard(c, does) {
  const open = c.kind === 'street' && does.openStreet != null && c.street === does.openStreet;
  const cls = `sm-card sm-${c.kind} sm-${c.status}${c.status === 'cur' ? ' sm-cur' : ''}${open ? ' sm-open' : ''}`;
  switch (c.kind) {
    case 'street': return streetCard(c, cls, does);
    case 'folds': return foldsCard(c, cls, does);
    case 'end': return h('div', { class: cls }, h('span', { class: 'sm-street' }, 'HAND OVER'), h('span', { class: 'sm-pot' }, c.text));
    case 'next': return h('div', { class: cls }, h('span', { class: 'sm-street' }, c.text || ''), h('span', { class: 'sm-card-empty' }));
    default: return seatCard(c, cls, does);
  }
}

/** @param {HTMLElement} strip */
export function keepInView(strip) {
  const c = /** @type {HTMLElement | null} */ (strip.querySelector('.sm-cur'));
  if (!c) return;
  const left = c.offsetLeft - strip.offsetLeft;
  const right = left + c.offsetWidth;
  if (right > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = right - strip.clientWidth + 8;
  else if (left < strip.scrollLeft) strip.scrollLeft = Math.max(0, left - 8);
}
