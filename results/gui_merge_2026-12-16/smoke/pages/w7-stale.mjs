// W7 (2026-12-17 audit fixes, results/pack_ranges_fix_2026-12-17): the result on screen against the form
// (app/js/stale.js, operation spot_fingerprint). A river spot solved; the pot edited: the page marks the result
// stale (data-stale and the line under the Solve bar); the pot back: current again; only the accuracy changed: still
// current (it is not the spot). Preflop: a final-table push/fold solve, then the Cash form: stale.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-TT,AKs-ATs,AKo', ip: 'QQ-88,AQs-ATs,KQs', maxIterations: 200, threads: 2, accuracy: 1 }));
  localStorage.setItem('theta.postflop.handle', 'null');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input } = t;
  await go('#/postflop');
  await sleep(800);
  click(/^Solve/);
  check('river solve', await until(() => $$('.act-btn').length > 0, 90000), text('.solve-bar .err'));
  const page = () => $('.study');
  const field = (name) => $$('.pane-l label.fld').find((l) => l.querySelector('.fld-l')?.textContent === name)?.querySelector('input');
  await sleep(1500);
  check('a fresh result is current', page()?.dataset.stale !== 'true', page()?.dataset.stale);
  input(field('Pot'), '12');
  check('pot edited: stale', await until(() => page()?.dataset.stale === 'true', 8000), page()?.dataset.stale);
  check('the stale line', /has changed since this solve/.test(text('.pane-l .solve-bar')), text('.pane-l .solve-bar').slice(-120));
  input(field('Pot'), '10');
  check('pot back: current', await until(() => page()?.dataset.stale === 'false', 8000), page()?.dataset.stale);
  const acc = $$('.pane-l label.fld').filter((l) => l.querySelector('.fld-l')?.textContent === '% of pot').map((l) => l.querySelector('input')).find(Boolean);
  if (acc) input(acc, '0.7');
  await sleep(2000);
  check('accuracy changed: still current', page()?.dataset.stale !== 'true', page()?.dataset.stale);

  // Preflop: the audit's case, the Cash form beside the Final table's result.
  await go('#/preflop');
  await until(() => t.button('Solve'));
  click('Final table', $('.presets'));
  await sleep(200);
  click('BB ante', $('.pane-l .seg[aria-label="Ante"]'));
  await sleep(200);
  t.input($$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Ante'), '1');
  await sleep(300);
  click('Solve');
  check('preflop solve', await until(() => $$('.act-btn').length > 0, 90000), text('.solve-bar .err'));
  await sleep(1500);
  check('preflop: a fresh result is current', page()?.dataset.stale !== 'true', page()?.dataset.stale);
  click('Cash', $('.pane-sub'));
  check('preflop: the Cash form: stale', await until(() => page()?.dataset.stale === 'true', 10000), page()?.dataset.stale);
  check('preflop: the stale line', /has changed since this solve/.test(text('.pane-l .solve-bar')), text('.pane-l .solve-bar').slice(-120));
}
