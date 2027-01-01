// theta app: the note above a decision the solver hardly works on, on the Preflop page and the Sims screen: its mark, the hands without a
// strategy (rarespots.js has the words) and how to study the line.

import { h, dialog, toast } from './ui.js';
import { markOf, unsolvedText } from './rarespots.js';

/** The dialog of "How to study this line"; its button raises theta:player-model, which the page that has the models takes.
 *  @param {string} seat @param {string} taken @param {object} hook */
async function study(seat, taken, hook) {
  const v = await dialog({
    title: 'How to study this line',
    body: [h('p', null, `The solution hardly ever comes here, because ${seat} almost never takes "${taken}". To play against somebody who does, give ${seat} a player model that takes it there and solve again. The answer is then how to play against that player, not the equilibrium of this game.`)],
    buttons: [['Close', null], ['Open player models', 'model', 'primary']],
  });
  if (v !== 'model') return;
  const asked = new CustomEvent('theta:player-model', { detail: { ...hook }, cancelable: true });
  if (window.dispatchEvent(asked)) toast(`Player models: give ${seat} a model that takes "${taken}", then solve again`);
}

/** The class of a note, with its mark's (`rarespots.js` markOf; null: none), and the mark in words. @param {ReturnType<typeof markOf>} mark */
export const noteClass = (mark) => `rare-note${mark ? ` rare-${mark.kind}` : ''}`;
/** @param {ReturnType<typeof markOf>} mark */
export const markLine = (mark) => (mark ? h('p', null, h('b', null, `${mark.title}. `), mark.text) : null);

/** The note of `node` (a decision of a view), or null. `seats`: the page's names by the server's seat number; `labelAt(path, token)`: the page's name of an action.
 *  @param {import('./rarespots.js').Marked & { player: number, study?: { hook: object } }} node @param {import('./rarespots.js').SeatNames} seats
 *  @param {(path: string, token: string) => string} labelAt */
export function rareNote(node, seats, labelAt) {
  const led = node.led_off;
  const taken = led ? labelAt(led.at, led.action) : '';
  const mark = markOf(node, seats, taken);
  const missing = unsolvedText(node, seats[node.player]);
  const hook = node.study?.hook;
  if (!mark && !missing) return null;
  return h('div', { class: noteClass(mark), role: 'note' },
    markLine(mark),
    missing ? h('p', null, missing) : null,
    mark && led && hook ? h('p', null, h('button', { type: 'button', class: 'rare-btn', onclick: () => study(seats[led.player], taken, hook) }, 'How to study this line')) : null);
}
