// theta app: "Bonus…" beside the nodelocks (operation postflop_incentives): a bonus in bb on the actions of a decision while
// it is solved, so the range takes them more (or less, below 0) without fixing a frequency. The EVs shown never have it in.
//
//   bonusArgs(handle, line, values, all)      the operation's arguments; throws a readable error (values: text per action)
//   bonusText(list)                           "2 decisions have a bonus", '' for none
//   openBonus({ handle, path, actions, solve }) the dialog; solve() solves again; resolves when something changed
import { run } from './api.js';
import { viewNow } from './answerunit.js';
import { amountUnit } from './simsmodel.js';
import { h, clear, button, dialog, field, num, toast } from './ui.js';

/** @import { Answers } from '#types/operations' */

/** @param {string} handle @param {string} line @param {Array<string | number | null | undefined>} values */
export function bonusArgs(handle, line, values, all = false) {
  const xs = values.map((v) => (String(v ?? '').trim() === '' ? 0 : Number(v)));
  if (xs.some((x) => !Number.isFinite(x))) throw new Error(`A bonus is a number in ${amountUnit()}, like 0.5 or -0.2.`);
  if (!xs.some((x) => x !== 0)) throw new Error('Enter a bonus for at least one action.');
  // (In the unit shown; prize money under payouts.)
  const { per, payouts } = viewNow();
  return { handle, line, incentives: payouts ? xs : xs.map((x) => x * per), ...(all ? { all_runouts: true } : {}) };
}
/** @param {unknown[] | null | undefined} list */
export const bonusText = (list) => { const n = (list || []).length; return n ? `${n} decision${n === 1 ? ' has' : 's have'} a bonus` : ''; };
/** @param {string} handle */
export const listBonuses = (handle) => run('postflop_incentives', { handle }).then((r) => r.incentives || []);

/** @param {{ handle: string, path: string, actions: Array<{ label: string }>, laterStreet?: boolean, solve: () => unknown }} options */
export async function openBonus({ handle, path, actions, laterStreet = false, solve }) {
  /** @type {Answers['postflop_incentives']['incentives']} */
  let list = [];
  try { list = await listBonuses(handle); } catch (e) { toast(e, 'error'); return false; }
  const own = list.find((x) => x.path === path)?.incentives || [];
  const inputs = actions.map((a, i) => num(own[i] || '', { step: 0.1, label: `Bonus for ${a.label}`, placeholder: '0' }));
  const all = h('input', { type: 'checkbox' });
  const others = h('div', { class: 'small' });
  let changed = false;
  const drawOthers = () => clear(others, list.length ? [h('span', null, `${bonusText(list)}. `), button('Take all away', async () => {
    try { await run('postflop_incentives', { handle, clear: true }); list = []; changed = true; for (const x of inputs) x.value = ''; drawOthers(); } catch (e) { toast(e, 'error'); }
  }, { kind: 'ghost sm' })] : null);
  drawOthers();
  const ok = await dialog({
    title: 'Bonus on an action', width: 460,
    body: [h('p', { class: 'small muted' }, 'Counted while solving only: the range takes an action more with a bonus above 0, less below 0. The EVs shown never include it.'),
      h('div', { class: 'grid2' }, actions.map((a, i) => field(`${a.label} (${amountUnit()})`, inputs[i]))),
      laterStreet ? h('label', { class: 'chk small' }, all, ' The same on every turn and river card') : null, others],
    buttons: /** @type {Array<[string, string | null, string?]>} */ ([['Cancel', null], ...(own.some((x) => x) ? [['Take it away', 'clear']] : []), ['Set and solve again', 'set', 'primary']]),
  });
  try {
    if (ok === 'clear') { await run('postflop_incentives', { handle, line: path, clear: true, ...(all.checked ? { all_runouts: true } : {}) }); changed = true; }
    if (ok === 'set') { await run('postflop_incentives', bonusArgs(handle, path, inputs.map((x) => x.value), all.checked)); changed = true; }
  } catch (e) { toast(e, 'error'); }
  if (changed) await solve();
  return changed;
}
