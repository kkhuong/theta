// theta app: side-by-side grids. The strategy grid of the player to act and, beside it, another
// player's range at the same node (the opponent 2-way; any player who still has a range in a
// multiway preflop spot, chosen from a menu). Hover is synchronised both ways: AKs on one grid
// outlines AKs on the other, and the hand panel follows. The toggle ("Side by side") sits in the
// main grid's toolbar; the pages switch it with V too. Remembered in this browser.
//
//   const pair = sideBySide(mainViewer)
//   pair.el                       place it where the main viewer's element would go
//   pair.set(choices, preferId)   choices: [{ id, label, weights: 169 class weights }]
//   pair.toggle()                 single <-> side by side

import { createRangeViewer } from './rangeviewer.js';
import { h, clear, store, select } from './ui.js';

/** A player whose range can stand beside. @typedef {{ id: string, label: string, [more: string]: any }} Choice (any: what draws it) */

export function sideBySide(main) {
  let on = store.get('rv.sidebyside', false);
  /** @type {Choice[]} */
  let choices = [];
  let chosen = store.get('rv.sidebyside.who', null);
  const other = createRangeViewer({ title: '', showDetail: false, onHover: (k) => main.setCursor(k) });
  main.onHover((k) => other.setCursor(k));
  const pick = h('span', { class: 'sbs-pick' });
  const right = h('div', { class: 'sbs-right' }, pick, other.el);
  const el = h('div', { class: 'sbs' }, main.el, right);
  const btn = h('button', { type: 'button', class: 'btn ghost sm', title: 'Show another player\'s range beside this grid (V)', 'aria-pressed': String(on) }, 'Side by side');
  btn.addEventListener('click', () => toggle());
  main.el.querySelector('.rv-tools')?.prepend(btn);

  function toggle() {
    on = !on;
    store.set('rv.sidebyside', on);
    btn.setAttribute('aria-pressed', String(on));
    draw();
  }
  function draw() {
    const show = on && choices.length > 0;
    el.classList.toggle('on', show);
    right.hidden = !show;
    btn.hidden = choices.length === 0;
    if (!show) return;
    const c = choices.find((x) => x.id === chosen) || choices[0];
    clear(pick, choices.length > 1 ? select(choices.map((x) => [x.id, x.label]), c.id, (v) => { chosen = v; store.set('rv.sidebyside.who', v); draw(); }, { label: 'Player shown beside' }) : null);
    other.setTitle(`${c.label} range`);
    other.setRange(c.weights, { label: `${c.label} range` });
  }
  return {
    el,
    set(list, preferId) {
      choices = list || [];
      if (preferId && !choices.some((x) => x.id === chosen)) chosen = preferId;
      draw();
    },
    toggle,
    get on() { return on; },
  };
}
