// W3: the cash form: In BB column, one stack for every seat, third blind, button straddle, bet
// steps and smallest bet, advanced sizes, Preflop exact / Full hand (Monte Carlo) with samples;
// a heads-up full hand (1M samples, hands grouped by class after the flop) is solved. Then a spot
// handed over in handoff.spot (an imported hand's nash arguments) fills the tournament form.
import { pathToFileURL } from 'node:url';
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('cash'));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input, WEB } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const sel = (label) => $$('.pane-l select').find((s) => s.getAttribute('aria-label') === label);
  const inp = (label) => $$('.pane-l input').find((s) => s.getAttribute('aria-label') === label);
  const errText = () => { const e = $('.solve-bar .err'); return e && !e.hidden ? text(e) : ''; };
  check('In BB column', /In BB/.test(text('.st-seats')));
  input(sel('Players'), '2');
  await sleep(300);
  input(inp('Stack for every seat'), '240');
  click('Give everyone this stack');
  await sleep(300);
  check('every seat 240', $$('.st-seats input').filter((x) => /stack$/.test(x.getAttribute('aria-label'))).every((x) => Number(x.value) === 240));
  check('80 bb shown', /80\.0/.test(text('.st-seats')), text('.st-seats'));
  // third blind with a button straddle: refused
  $$('.pane-l label.check').find((l) => /Third blind/.test(l.textContent)).querySelector('input').click();
  await sleep(300);
  input(sel('Straddle'), 'button');
  click('Solve');
  check('third blind needs 4 players / no button straddle', await until(() => /third blind/i.test(errText()), 10000), errText());
  $$('.pane-l label.check').find((l) => /Third blind/.test(l.textContent)).querySelector('input').click();
  await sleep(300);
  input(sel('Straddle'), 'off');
  check('bet steps and smallest bet', inp('Bet steps') && inp('Smallest bet'));
  input(inp('Bet steps'), '1');
  input(inp('Smallest bet'), '3');
  // advanced sizes
  const adv = $$('.pane-l details').find((d) => /Advanced sizes/.test(d.querySelector('summary').textContent));
  adv.open = true;
  input(inp('Opens (BB)'), '3');
  // full hand, 1M samples
  click('Full hand (Monte Carlo)');
  await sleep(300);
  input(sel('Samples'), '1000000');
  check('postflop size field', inp('Postflop bet size'));
  const bt = $$('.pane-l details').find((d) => /Betting tree/.test(d.querySelector('summary').textContent));
  bt.open = true;
  await until(() => $$('label.check', bt).some((l) => /preflop class/.test(l.textContent)), 10000);
  $$('label.check', bt).find((l) => /preflop class/.test(l.textContent)).querySelector('input').click();
  await sleep(200);
  const b = t.button('Solve');
  b.click();
  await until(() => b.disabled || errText(), 20000);
  await until(() => !b.disabled || errText(), 300000);
  await sleep(1000);
  check('cash full hand solves', !errText() && $$('.act-btn').length > 0, errText());
  check('summary: Monte Carlo', /Monte Carlo/.test(text('.pane-r')), text('.pane-r').match(/2-handed[^]{0,100}/)?.[0]);
  const saved = JSON.parse(localStorage.getItem('theta.preflop.cForm'));
  check('cash form kept', saved.engine === 'full' && saved.increment === 1 && saved.adv.open === '3' && saved.bet.byClass, JSON.stringify({ e: saved.engine, i: saved.increment, a: saved.adv, c: saved.bet?.byClass }));
  // a spot handed over by the Import page
  const ui = await import(pathToFileURL(`${WEB}app/js/ui.js`).href);
  ui.handoff.spot = { name: 'imported hand', nash: { stacks: [1500, 2500, 800, 3200], big_blind: 100, small_blind: 50, ante: 12, ante_type: 'regular', moving_button: true, equity: { model: 'icm', payouts: [50, 30, 20] } } };
  await go('#/');
  await go('#/preflop');
  check('handoff fills the tournament form', await until(() => $$('.st-seats .seat-n').length === 4 && /Tournament/.test(text('.pane-l .seg [aria-checked=true]')), 10000), text('.pane-l .seg [aria-checked=true]'));
  const tf = JSON.parse(localStorage.getItem('theta.preflop.tForm'));
  check('stacks in bb from the handoff', tf.stacks.join(',') === '15,25,8,32' && tf.anteMode === 'all' && tf.movingButton && tf.payouts === '50, 30, 20', JSON.stringify({ s: tf.stacks, a: tf.anteMode, m: tf.movingButton, p: tf.payouts }));
  check('handoff consumed', ui.handoff.spot === null);
}
