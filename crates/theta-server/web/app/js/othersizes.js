// theta app: "Try a size" on the Sims screen: other bet sizes at this decision, solved from here on beside the tree's. Nothing in the spot changes.
// The words and rows: othersizesmodel.js.

import { h, clear, dialog, runJob, problemEl } from './ui.js';
import { APP } from './defaults.js';
import { pct } from './simsmodel.js';
import { markHere } from './fromheremodel.js';
import { markLine } from './rarenote.js';
import { typedSizes, sizeRows, worthText } from './othersizesmodel.js';

/**
 * The dialog of one decision.
 * @param {{ handle: string, node: import('./simsmodel.js').DecisionNode, amount: (ev: number) => string, before: <A>(question: () => Promise<A>) => Promise<A> }} o
 *   node: simsmodel.js postflopNode; amount: writes an EV; before: asks ahead of the spot's slow questions (slowquestions.js)
 */
export async function tryOtherSizes({ handle, node, amount, before }) {
  /** @type {{ cancel: () => unknown } | null} */
  let job = null;
  const stop = () => job?.cancel();
  const raise = node.toCall > 0;
  const input = h('input', { type: 'text', class: 'mono', value: raise ? APP.otherRaises : APP.otherBets, 'aria-label': 'Sizes, % of the pot', autocomplete: 'off' });
  const go = h('button', { type: 'submit', class: 'btn primary' }, 'Try');
  const out = h('div', { class: 'os-out', role: 'status' });

  /** @param {import('./othersizesmodel.js').Tried} r */
  function show(r) {
    const cells = (/** @type {{ freq: number, ev: number } | null} */ x) => [h('td', null, x ? pct(x.freq) : '–'), h('td', null, x ? amount(x.ev) : '–')];
    clear(out,
      r.read_as.map((t) => h('p', null, t)),
      h('p', null, worthText(r, node.actor, amount)),
      h('table', { class: 'sm-tbl' },
        h('thead', null,
          h('tr', null, h('th', null), h('th', { colspan: 2 }, 'In the tree'), h('th', { colspan: 2 }, 'With new sizes')),
          h('tr', null, h('th', null, 'Action'), h('th', null, 'Freq'), h('th', null, 'EV'), h('th', null, 'Freq'), h('th', null, 'EV'))),
        h('tbody', null, sizeRows(r, node.behind[node.actorKey]).map((a) => h('tr', { class: a.isNew ? 'os-new' : '' },
          h('td', null, h('i', { class: 'sm-dot', style: { background: a.color } }), a.label, a.isNew ? ' (new)' : ''), cells(a.tree), cells(a.tried))))),
      markLine(markHere(r.here)),
      r.solved.map((t) => h('p', null, t)),
      r.notes.map((t) => h('p', null, t)));
  }

  /** @param {Event} e */
  async function run(e) {
    e.preventDefault();
    if (job) { job.cancel(); return; }
    const typed = typedSizes(input.value);
    if (!typed.sizes) { clear(out, h('p', { class: 'warn-text' }, typed.problem)); return; }
    const solve = runJob('postflop_other_sizes', { handle, line: node.path, sizes: typed.sizes });
    job = solve;
    go.textContent = 'Stop';
    clear(out, h('p', null, node.street === 'flop' ? 'Solving from here on, twice. On a flop this takes about as long as the whole hand did…' : 'Solving from here on, twice…'));
    try { show(await before(() => solve.promise)); } catch (err) { clear(out, problemEl(err, { small: true })); }
    job = null;
    go.textContent = 'Try';
  }

  await dialog({
    title: `Try another ${raise ? 'raise' : 'bet'} size here`, width: 560,
    body: [
      h('p', null, `${node.actor} gets these sizes at this decision beside those of the tree. The spot itself stays as it is.`),
      h('form', { class: 'os-form', onsubmit: run }, h('label', null, raise ? 'Raises, % of the pot after the call' : 'Bets, % of the pot', input), go),
      out,
    ],
  });
  stop();
}
