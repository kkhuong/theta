// theta app: the fields of the bet sizes of a spot after the flop (betsizes.js), the same for two players and for more.
import { h, named, text } from './ui.js';
import { STREETS } from './betsizes.js';

/** @typedef {import('./betsizes.js').FormSizes} FormSizes */

const KINDS = ['bet', 'raise'];

/** A line for each street: its bets and its raises. @param {FormSizes} sizes changed in place @param {{ onChange: () => void, disabled?: boolean }} options */
export function betSizeFields(sizes, { onChange, disabled = false }) {
  const rows = [h('span'), h('span', { class: 'hdr' }, 'Bet % pot'), h('span', { class: 'hdr' }, 'Raise % pot')];
  for (const street of STREETS) {
    rows.push(h('span', { class: 'fld-l' }, street[0].toUpperCase() + street.slice(1)));
    KINDS.forEach((kind, i) => rows.push(named(`bets.${street}.${kind}`, text(sizes[street][i], { mono: true, label: `${street} ${kind} sizes`, disabled, onInput: (/** @type {string} */ v) => { sizes[street][i] = v; onChange(); } }))));
  }
  return h('div', { class: 'sizes' }, rows);
}

/** How sizes are written. */
export const SIZES_HELP = 'Comma separated, e.g. 33,75; "a" is all-in, as a bet and as a raise. Raises by level with "|": 33,55 | a raises 33 or 55% first, then re-raises only all-in (the last level repeats).';
