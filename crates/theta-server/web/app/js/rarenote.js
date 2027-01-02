// theta app: the note above a decision the solver hardly works on, on the Preflop page and the Sims screen: its mark, the hands without a
// strategy (rarespots.js has the words) and how to study the line.

import * as solver from './solve.js';
import { button, h, dialog, progressBar, toast } from './ui.js';
import { isPaused } from './paused.js';
import { aimedText, markOf, passOver, unsolvedText } from './rarespots.js';

// A pass that is over is said on whatever page is open: a phone has no line for it.
solver.on((/** @type {string} */ what) => { if (what === 'passed' && solver.current?.passed) toast(passOver(solver.current.passed)); });

/** The dialog of "How to study this line"; its button raises theta:player-model, which the page that has the models takes. @param {string} seat @param {string} taken @param {{ hook: object, how: string }} line the server's `study` */
async function study(seat, taken, { hook, how }) {
  const v = await dialog({
    title: 'How to study this line',
    body: [h('p', null, `The solution hardly ever comes here, because ${seat} almost never takes "${taken}". ${how}`)],
    buttons: [['Close', null], ['Open player models', 'model', 'primary']],
  });
  if (v !== 'model') return;
  const asked = new CustomEvent('theta:player-model', { detail: { ...hook }, cancelable: true });
  if (window.dispatchEvent(asked)) toast(`Player models: give ${seat} a model that takes "${taken}", then solve again`);
}

/** The progress of the spot being solved, with Stop. */
function progressRow() {
  const pb = progressBar();
  const row = h('div', { class: 'rare-run' }, pb.el, button('Stop', () => solver.cancel(), { kind: 'ghost sm' }));
  const draw = () => { const p = solver.current?.progress; pb.set(p?.phase === 'rare_spots' ? p.fraction : null, 'Solving this spot…'); };
  let shown = false;
  const off = solver.on(() => {
    if (row.isConnected) { shown = true; draw(); } else if (shown) off();
  });
  draw();
  return row;
}

/** The class of a note, with its mark's (`rarespots.js` markOf; null: none), and the mark in words. @param {ReturnType<typeof markOf>} mark */
export const noteClass = (mark) => `rare-note${mark ? ` rare-${mark.kind}` : ''}`;
/** @param {ReturnType<typeof markOf>} mark */
export const markLine = (mark) => (mark ? h('p', null, h('b', null, `${mark.title}. `), mark.text) : null);

/** The line that says that a save waits for the rare spots being solved now, out of sight while none does. `off`: it listens no longer. */
export function saveWaitsLine() {
  const el = h('p', { class: 'rare-note', role: 'status', hidden: true }, 'The file is saved once the rare spots being solved now are done.');
  const draw = () => { el.hidden = !(solver.busy() && solver.current?.saveWaits); };
  const off = solver.on(draw);
  draw();
  return { el, off };
}

/** The note of `node` (a decision of a view), or null. `page`: as the page names and writes things, with `labelAt(path, token)`, its name of an action, and
 *  `named`, the server's names of the seats. @param {import('./rarespots.js').RareNode & { path: string, player: number, study?: { hook: object, how: string } }} node
 *  @param {import('./rarespots.js').Page & { labelAt: (path: string, token: string) => string, named: ReadonlyArray<string> }} page */
export function rareNote(node, page) {
  const { seats, labelAt, named } = page;
  const led = node.led_off;
  const taken = led ? labelAt(led.at, led.action) : '';
  const mark = markOf(node, page, taken);
  const missing = unsolvedText(node, seats[node.player]);
  const run = solver.current;
  const aiming = run?.aiming === node.path;
  /** @type {import('./rarespots.js').Aimed | undefined} */
  const aimed = run?.aimed?.get(node.path);
  const said = !aiming ? aimedText(aimed, { from: named, to: seats }) : '';
  // (Tried to the end, it would come to the same again.)
  const again = node.solvable && (!aimed || (aimed.error === undefined && aimed.stopped)) && solver.canAim();
  if (!mark && !missing && !said && !aiming) return null;
  return h('div', { class: noteClass(mark), role: 'note' },
    markLine(mark),
    aiming ? progressRow() : null,
    said ? h('p', null, said) : null,
    missing ? h('p', null, missing) : null,
    again ? h('p', null, h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => solver.solveRareSpot(node.path) }, 'Solve this spot')) : null,
    // (The way to study it is a player model.)
    mark && led && node.study && !isPaused('playerModels') ? h('p', null, h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => study(seats[led.player], taken, /** @type {{ hook: object, how: string }} */ (node.study)) }, 'How to study this line')) : null);
}
