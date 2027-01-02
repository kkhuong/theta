// Run by tests/quiz.rs: the quiz from hand to hand with the keys alone (web/app/js/trainer.js). argv[2] = web/app/js.
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { Node } from './small_page.mjs';

// A browser gives a key to what has the focus and to what holds it. What is taken off the page loses the focus.
Node.prototype.focus = function focus() { document.activeElement = this; };
Node.prototype.showModal = function showModal() { this.focus(); };
Node.prototype.querySelector = function querySelector(classes) { return this.all().find((x) => classes.slice(1).split('.').every((c) => x.className.split(' ').includes(c))) ?? null; };
const settled = () => new Promise((done) => { setTimeout(done, 20); });
const press = async (dialog, key) => {
  if (!dialog.all().includes(document.activeElement)) return;
  dialog.on.keydown.forEach((hears) => hears({ key, preventDefault() {} }));
  await settled();
};

const graded = [
  { verdict: 'mistake', words: 'Mistake', frequency: 0, best: 1, ev_loss: 2, ev_loss_pct_pot: 20, without_ev: null },
  { verdict: 'not_judged', words: 'Not judged', frequency: 1, best: null, ev_loss: null, ev_loss_pct_pot: null, without_ev: 0 },
  { verdict: 'best', words: 'Best', frequency: 1, best: 1, ev_loss: 0, ev_loss_pct_pot: 0, without_ev: null },
];
const chosen = [];
globalThis.fetch = async (_, { body }) => {
  const result = graded[chosen.length];
  chosen.push(JSON.parse(body).action);
  return { ok: true, status: 200, json: async () => ({ result, text: '' }) };
};
const { openTrainer } = await import(pathToFileURL(path.join(process.argv[2], 'trainer.js')).href);
const bad = [];
const says = (what, text, want) => { if (!text.includes(want)) bad.push(`${what}: no "${want}" in "${text}"`); };

let dealt = 0;
openTrainer({
  title: 'Quiz', sampled: true,
  deal: () => ({ label: `hand ${++dealt}`, cards: null, note: '', strategy: [0, 1], aev: [null, 3], pot: 10, actions: [{ index: 0, label: 'Fold', color: 'blue' }, { index: 1, label: 'Call', color: 'green' }] }),
});
const dialog = document.body.kids.at(-1);
await press(dialog, '1');
says('the first hand', dialog.textContent, 'Mistake, EV loss 2');
says('a Monte Carlo solve says what its EVs are', dialog.textContent, 'These EVs are sampled');
says('the action worth most has its mark', dialog.textContent, 'Callbest EV');
await press(dialog, ' ');
says('Space deals the next', dialog.textContent, 'hand 2');
await press(dialog, '2');
says('and its keys work', dialog.textContent, 'Not judged: Fold has no EV in this solve');
says('what is not judged is in no score', dialog.textContent, '1 hand,');
if (dialog.textContent.includes('best EV')) bad.push('no action is the best where the choice is not judged');
await press(dialog, 'Enter');
await press(dialog, '2');
says('a third', dialog.textContent, 'Best, no EV lost');
if (String(chosen) !== '0,1,1') bad.push(`chosen: ${chosen}`);
bad.forEach((fault) => console.error(fault));
process.exit(bad.length ? 1 : 0);
