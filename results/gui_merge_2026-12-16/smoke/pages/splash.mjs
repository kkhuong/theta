// Splash pots (2026-12-20): the cash form's Splash ($) field (definition in its tooltip) reaches nash as `splash` in
// chips; a heads-up preflop solve with it shows it in the summary and in the pot; the tournament form's Splash (bb)
// (More table settings) gives chips too, and a nash `splash` fills the form back.
import { pathToFileURL } from 'node:url';
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"');
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('cash'));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input, WEB } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const sel = (label) => $$('.pane-l select').find((s) => s.getAttribute('aria-label') === label);
  const inp = (label) => $$('.pane-l input').find((s) => s.getAttribute('aria-label') === label);
  const errText = () => { const e = $('.solve-bar .err'); return e && !e.hidden ? text(e) : ''; };
  const splash = inp('Splash pot');
  check('cash form has the splash field', !!splash);
  check('its definition is a tooltip', /card room/.test(splash?.closest('label')?.getAttribute('title') || ''));
  input(sel('Players'), '2');
  await sleep(300);
  input(inp('Stack for every seat'), '60');
  click('Give everyone this stack');
  await sleep(300);
  input(inp('Splash pot'), '6');
  const b = t.button('Solve');
  b.click();
  await until(() => b.disabled || errText(), 20000);
  await until(() => !b.disabled || errText(), 120000);
  await sleep(500);
  check('a splashed heads-up cash hand solves', !errText() && $$('.act-btn').length > 0, errText());
  const saved = JSON.parse(localStorage.getItem('theta.preflop.cForm'));
  check('cash form keeps the splash', Number(saved.splash) === 6, JSON.stringify(saved.splash));
  // The table's pot: $1 + $3 blinds and the $6 splash.
  check('the pot includes the splash', /pot \$?10(\.0+)?\b/.test(text('.pane-r')) || /Pot\s*\$?10\b/.test(text('.pane-r')), text('.pane-r').match(/pot[^]{0,20}/i)?.[0]);

  const spot = await import(pathToFileURL(`${WEB}app/js/spot.js`).href);
  const args = await spot.argsOf({ ...spot.defaultForm(), players: 2, stacks: [20, 20], left: 2, model: 'chip', anteMode: 'none', splash: 3 });
  check('tournament form: 3 bb splash is 300 chips', args.splash === 300, JSON.stringify(args.splash));
  const none = await spot.argsOf({ ...spot.defaultForm(), players: 2, stacks: [20, 20], left: 2, model: 'chip', anteMode: 'none' });
  check('no splash: no argument', !('splash' in none), JSON.stringify(none));
  const form = await import(pathToFileURL(`${WEB}app/js/spotform.js`).href);
  const back = await form.formFromArgs('tournament', { stacks: [2000, 2000], big_blind: 100, small_blind: 50, splash: 250 });
  check('nash splash fills the form in bb', back.splash === 2.5, JSON.stringify(back.splash));
}
