// Preflop cash (heads-up 300 bb... in $): solve, follow the open, "Flop after Call" hands the
// spot to Postflop, which solves it.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  localStorage.setItem('theta.preflop.kind', JSON.stringify('cash'));
  localStorage.setItem('theta.preflop.cForm', JSON.stringify({ players: 2, stacks: [300, 300] }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep } = t;
  await go('#/preflop');
  await sleep(300);
  click('Solve');
  const ok = await until(() => $$('.act-btn').length > 0, 120000);
  check('cash solve', ok, text('.solve-bar .err'));
  if (!ok) return;
  const raise = $$('.act-btn').find((b) => /Raise/.test(b.textContent));
  check('open raise', raise);
  raise?.click();
  await sleep(1500);
  const flop = $$('.acts button').find((b) => b.textContent.startsWith('Flop after'));
  check('flop after call button', flop, $$('.acts button').map((b) => b.textContent).join('|'));
  flop?.click();
  await sleep(1500);
  check('postflop gets the spot', /postflop/.test(location.hash), location.hash);
  // Heads-up BB acts first and the button has the small blind: on the river, which solves at once.
  const form = JSON.parse(localStorage.getItem('theta.postflop.form'));
  check('two dealt in: BB against the button', form.oopPos === 'BB' && ['SB', 'BTN'].includes(form.ipPos), `${form.oopPos} ${form.ipPos}`);
  localStorage.setItem('theta.postflop.form', JSON.stringify({ ...form, board: 'Kh7d2c5s9h', maxIterations: 20 }));
  await go('#/');
  await go('#/postflop');
  await until(() => /Tree ≈/.test(text('.solve-bar')), 20000);
  click(/^Solve/);
  check('the spot of a heads-up hand solves', await until(() => $$('.act-btn').length > 0, 90000), text('.solve-bar .err') || text('.solve-bar'));
}
