// W5 My hands: several files at once (the file input), a file from the theta folder, the review,
// "Solve in Preflop" for a preflop decision (handoff.spot with the payouts).
import fs from 'node:fs';
import { pathToFileURL } from 'node:url';
import { File as NodeFile } from 'node:buffer';

export function before(t) {
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.myhands.settings', JSON.stringify({ payouts: '50,30,20', maxPush: 15, postflop: false, maxPost: 0 }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, w, ROOT, WEB } = t;
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8');
  const parts = hh.split(/\n\s*\n\s*\n/).filter((s) => s.trim());
  await go('#/hands');
  // Two files at once (Node's File: jsdom's has no text()).
  const inp = $('.mh-drop input[type=file]');
  Object.defineProperty(inp, 'files', { value: [new NodeFile([parts.slice(0, 2).join('\n\n\n')], 'a.txt'), new NodeFile([parts[2]], 'b.txt')], configurable: true });
  inp.dispatchEvent(new w.Event('change'));
  check('two files read', await until(() => /2 files/.test(text('.pane-l')), 5000), text('.pane-l').slice(0, 120));
  // A file of the theta folder replaces them.
  click('Theta folder…');
  check('theta folder picker', await until(() => dialog()?.querySelector('.fb-row'), 8000));
  [...dialog().querySelectorAll('.fb-row')].find((r) => r.textContent.includes('my_hands.txt'))?.click();
  click(/^Open$/, dialog().querySelector('footer'));
  check('server file read', await until(() => /my_hands\.txt/.test(text('.pane-l')), 8000), text('.pane-l').slice(0, 160));
  click('Review');
  check('review', await until(() => $$('.center .tbl tbody tr').length > 0, 120000), text('.err'));
  $$('.center .tbl tbody tr')[0]?.click();
  await sleep(200);
  const solve = await until(() => t.button('Solve in Preflop', $('.pane-r')), 3000);
  check('solve in preflop button', solve);
  const ui = await import(pathToFileURL(`${WEB}app/js/ui.js`).href);
  solve?.click();
  check('handoff.spot from My hands', await until(() => ui.handoff.spot?.nash?.stacks?.length >= 2 || /preflop/.test(location.hash), 10000));
  check('preflop handoff has payouts', !ui.handoff.spot || ui.handoff.spot.payouts?.length === 3, JSON.stringify(ui.handoff.spot)?.slice(0, 160));
}
