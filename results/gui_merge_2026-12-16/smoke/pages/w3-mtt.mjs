// W3: MTT stacks: typed mode, Generate (players, average, randomize, seed, shape), the summary with
// the server's figures, the distribution chart, players left from the typed stacks, Copy / Clear /
// Paste; a push/fold MTT ICM spot with the typed stacks is solved.
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ anteMode: 'bb', ante: 1, preset: null, players: 6, stacks: [20, 15, 30, 12, 25, 18], model: 'icm', left: 30, payouts: '300, 200, 150, 100, 80, 70, 60, 50, 40', engine: 'pushfold', bountyMode: 'none', avgStack: 20 }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input, clipboard } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const sec = () => $$('.pane-l details').find((d) => /MTT stacks/.test(d.querySelector('summary').textContent));
  check('MTT stacks section', sec());
  sec().open = true;
  click('Typed stacks', sec());
  await sleep(300);
  check('typed mode', sec().querySelector('textarea'));
  click('Generate…', sec());
  await sleep(200);
  const d = dialog();
  check('generate dialog', /Generate the stacks/.test(text(d)));
  const nums = [...d.querySelectorAll('input.num-in')];
  input(nums[1], '30');
  input(nums[2], '20');
  d.querySelector('input[type=checkbox]').click(); // randomize
  const auto = [...d.querySelectorAll('label.check')].find((l) => /Auto shape/.test(l.textContent)).querySelector('input');
  auto.click();
  const shape = d.querySelector('input[type=range]');
  check('shape enabled without auto', !shape.disabled);
  input(shape, '0.8');
  click('Generate', d.querySelector('footer'));
  const filled = await until(() => sec().querySelector('textarea').value.split('\n').filter(Boolean).length === 24, 15000);
  check('24 stacks generated', filled, sec().querySelector('textarea').value.split('\n').length);
  check('summary table', await until(() => /Other tables/.test(text(sec())) && /Total/.test(text(sec())), 10000), text(sec()).slice(0, 120));
  check('distribution chart', sec().querySelectorAll('circle').length === 30, sec().querySelectorAll('circle').length);
  const left = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Players left');
  click('Copy', sec());
  await sleep(100);
  check('copy', clipboard.text.split('\n').length === 24);
  click('Clear', sec());
  await sleep(300);
  check('clear', sec().querySelector('textarea').value === '');
  clipboard.text = '25\n18\n12\n40\n9\n22\n31\n15\n20\n16\n14\n27';
  click('Paste', sec());
  check('paste', await until(() => sec().querySelector('textarea').value.split('\n').length === 12, 5000));
  check('summary after paste', await until(() => /Other tables/.test(text(sec())), 10000));
  // redraw (players left follows the typed stacks)
  input($$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Name of this spot'), 'MTT smoke');
  for (const model of ['Chip EV', 'ICM']) click(model, $('.pane-l .seg[aria-label="Payout model"]'));
  await sleep(300);
  const leftNow = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Players left');
  check('players left = table + typed', leftNow?.disabled && Number(leftNow.value) === 18, leftNow?.value);
  click('Solve');
  await until(() => $$('.act-btn').length > 0 || text('.solve-bar .err'), 120000);
  check('MTT ICM solve with typed stacks', $$('.act-btn').length > 0, text('.solve-bar .err'));
  check('summary says MTT ICM', /MTT ICM/.test(text('.pane-r')), text('.pane-r').match(/\d-handed[^]*?(push|full)/)?.[0]);
  check('mtt_stacks was asked', t.requests.some((r) => /mtt_stacks/.test(r)));
}
