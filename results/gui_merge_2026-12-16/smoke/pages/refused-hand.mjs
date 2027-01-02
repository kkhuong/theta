// The dialogs of a solved full tree, every one of the Hand menu: a text that cannot be read stays and starts nothing (../refused.mjs).
import { lookingAt } from '../refused.mjs';
import { before as smallTree } from './w2-tree.mjs';

/** The longest the small tree may take, in ms. */
const SOLVE_LIMIT = 300000;

export async function before(t) {
  smallTree(t);
  await t.setPaused({ myHands: false, playerModels: false });
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, closeDialogs, dialog, input } = t;
  const { found, screen, work, act, mine, report } = lookingAt(t);
  const runs = () => $$('.solve-bar button').some((b) => /^Stop/.test(text(b)) && !b.hidden);
  const chooseFlop = () => { const board = screen.fields().find((field) => field.closest('.ht-board')); if (board) input(board, 'Kh7d2c'); };
  const openMenu = async () => { act.closeAll(); closeDialogs(); click(/^Hand ▾/); return until(() => $$('.mn .mn-item').length > 0, 3000); };

  work.letThrough = true;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  click(/^Solve/);
  check('a full tree is solved', await until(() => $$('.act-btn').length > 0 && !runs() && !$('dialog.ht-run'), SOLVE_LIMIT), text('.solve-bar'));
  // (After a raise: a decision that a branch may start at, with a pot to play after the flop.)
  $$('.act-btn').find((b) => /Raise/.test(text(b)))?.click();
  check('the next decision is shown', await until(() => $$('.line .ln-step').length >= 3, 15000), text('.line'));
  await work.quiet(800);
  work.letThrough = false;

  await openMenu();
  const names = $$('.mn .mn-item').filter((x) => !x.disabled).map((x) => text(x));
  check('the Hand menu has its tools', names.length > 10, names.join());
  for (const name of names.filter((x) => mine(x))) {
    await openMenu();
    const item = $$('.mn .mn-item').find((x) => text(x) === name);
    if (!item || item.disabled) continue;
    item.click();
    await work.quiet(300);
    if (!dialog()) continue;
    found.pressed.add(name);
    const where = `Hand / ${name}`;
    chooseFlop();
    await work.quiet(300);
    await act.lookAtDialog(where, null);
    if (!dialog()) {
      await openMenu();
      $$('.mn .mn-item').find((x) => text(x) === name)?.click();
      await work.quiet(300);
      chooseFlop();
      await act.tryUntried(where, null);
    }
    if (dialog()) await act.lookThroughMenus(where, new Set());
  }
  check('its dialogs are opened', found.pressed.size > 2, [...found.pressed].join());
  report({ fields: 5, redraws: 10, beside: 3 });
}
