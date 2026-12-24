// W6 dialogs (2026-12-17): a click outside a modal dialog (on its backdrop) closes it as Escape does; a press inside
// that is released outside (a drag, painting the range grid) does not; a dialog holding work asks "Discard changes?"
// in the app first (the range editor by its range, a form like Settings by a field the user edited), an option-only
// one (Quick analyze) never asks; a dialog that keeps Escape from closing it (a run in progress) stays open; a
// bespoke <dialog> gets the same.
import fs from 'node:fs';
import { pathToFileURL } from 'node:url';

export function before(t) { globalThis.Element = t.w.Element; }

export default async function (t) {
  const { $, $$, text, go, until, check, click, key, input, sleep, w, WEB, ROOT } = t;
  const top = () => $$('dialog').filter((d) => d.open).pop() || null;
  // jsdom puts every box at 0..520 px: a point at 900, 900 is outside any dialog, on its backdrop.
  const ev = (type, target, x, y) => target.dispatchEvent(new w.MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }));
  const backdrop = (d) => { ev('pointerdown', d, 900, 900); ev('pointerup', d, 900, 900); ev('click', d, 900, 900); };
  const titled = (re) => $$('dialog').filter((d) => d.open).find((d) => re.test(text(d.querySelector('header h2'))));
  await go('#/');

  // The shared dialog(): a click on the backdrop closes it.
  key('?', {}, document.body);
  let d = await until(() => titled(/Keyboard shortcuts/), 3000);
  check('shortcuts dialog open', d);
  if (d) { backdrop(d); await sleep(100); check('backdrop click closes it', !d.open && !d.isConnected); }

  // A press inside released outside (a drag) does not close it; nor a press outside released inside.
  key('?', {}, document.body);
  d = await until(() => titled(/Keyboard shortcuts/), 3000);
  if (d) {
    const inner = d.querySelector('.dlg-body');
    ev('pointerdown', inner, 100, 100); ev('pointerup', d, 900, 900); ev('click', d, 900, 900);
    await sleep(100);
    check('a drag from inside to outside keeps it open', d.open);
    ev('pointerdown', d, 900, 900); ev('pointerup', inner, 100, 100); ev('click', inner, 100, 100);
    await sleep(100);
    check('a press outside released inside keeps it open', d.open);
    key('Escape', {}, d);
    d.dispatchEvent(new w.Event('cancel', { cancelable: true }));
    await sleep(100);
  }
  check('no dialog left', !top());

  // A bespoke <dialog>: one that keeps Escape out (a run in progress) stays open; a plain one closes.
  const busy = document.createElement('dialog');
  busy.addEventListener('cancel', (e) => e.preventDefault());
  document.body.append(busy);
  busy.showModal();
  backdrop(busy);
  await sleep(100);
  check('a dialog that refuses Escape stays open', busy.open);
  busy.close(); busy.remove();
  const plain = document.createElement('dialog');
  document.body.append(plain);
  plain.showModal();
  backdrop(plain);
  await sleep(100);
  check('a bespoke dialog closes on a backdrop click', !plain.open);
  plain.remove();

  // The range editor in a dialog: untouched it closes at once; painted, it asks first.
  const editor = await import(pathToFileURL(`${WEB}app/js/editor.js`).href);
  let result = 'open';
  editor.openRangeEditor({ title: 'Edit range', initial: null }).then((r) => { result = r; });
  d = await until(() => titled(/Edit range/), 3000);
  check('range editor dialog open', d);
  if (d) { backdrop(d); await sleep(150); check('an untouched editor closes on a backdrop click', !d.open && result === null, result); }

  result = 'open';
  editor.openRangeEditor({ title: 'Edit range', initial: null }).then((r) => { result = r; });
  d = await until(() => titled(/Edit range/), 3000);
  if (d) {
    // Paint AA by dragging on the grid and let go outside the dialog: the drag paints, the dialog stays.
    const canvas = d.querySelector('.re-grid canvas');
    ev('pointerdown', canvas, 10, 10); ev('pointermove', canvas, 12, 12); ev('pointerup', d, 900, 900); ev('click', d, 900, 900);
    await sleep(150);
    check('painting and letting go outside keeps the editor open', d.open, text(d.querySelector('.rv-stats')));
    check('the drag painted', /[1-9]/.test(text(d.querySelector('.rv-stats'))), text(d.querySelector('.rv-stats')));
    backdrop(d);
    const ask = await until(() => titled(/Discard changes/), 3000);
    check('a changed range asks Discard changes? in the app', ask && d.open);
    if (ask) {
      click('Keep editing', ask.querySelector('footer'));
      await sleep(150);
      check('Keep editing keeps the editor', d.open && !titled(/Discard changes/) && result === 'open');
      backdrop(ask.isConnected ? ask : d);
      const ask2 = await until(() => titled(/Discard changes/), 3000);
      if (ask2) {
        // A click outside the question itself is Keep editing, too.
        backdrop(ask2);
        await sleep(150);
        check('a backdrop click on the question keeps editing', d.open && !titled(/Discard changes/));
        backdrop(d);
        const ask3 = await until(() => titled(/Discard changes/), 3000);
        click('Discard changes', ask3?.querySelector('footer'));
        await sleep(150);
        check('Discard changes closes the editor without a range', !d.open && result === null, result);
      } else check('the question again', false);
    }
  }

  // A form (Settings): a field the user changed makes a backdrop click ask first.
  key(',', { metaKey: true }, document.body);
  d = await until(() => titled(/Settings/), 5000);
  check('settings dialog open', d);
  if (d) {
    const field = d.querySelector('.dlg-body input[type=number], .dlg-body input[type=text]');
    input(field, '7');
    backdrop(d);
    const ask = await until(() => titled(/Discard changes/), 3000);
    check('an edited form asks first', ask && d.open);
    click('Discard changes', ask?.querySelector('footer'));
    await sleep(150);
    check('then closes', !d.open);
  }

  // An option-only dialog (Import's Quick analyze): edited, a click outside closes it without the question (the owner,
  // 2026-12-17: only the range editor and forms whose fields are the work ask).
  await go('#/import');
  input(await until(() => $('textarea[aria-label="Pasted hand histories"]'), 5000), fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8'));
  click('Import the pasted text');
  await until(() => $$('.im-hand').length > 0, 20000);
  key('a', { altKey: true }, document.body);
  d = await until(() => titled(/Quick analyze/), 5000);
  check('Quick analyze open', d);
  if (d) {
    input(d.querySelector('input[aria-label="Max effective BB"]'), 25);
    backdrop(d);
    await sleep(200);
    check('an option-only dialog closes on a click outside without asking', !d.open && !titled(/Discard changes/));
  }
  check('no dialog left at the end', !top());
}
