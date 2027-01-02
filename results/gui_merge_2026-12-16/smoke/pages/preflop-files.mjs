// Preflop files: a push / fold spot in chip EV with a BB ante, saved into a folder that is not there yet and opened again. It is
// the tournament it was: big blinds, not dollars, and its ante goes into the next solve. A big blind shorter than its blind posts
// what it has.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [10, 14, 18], sb: 0.5, ante: 1, anteMode: 'bb', model: 'chip', left: 3, payouts: '50, 30, 20', bountyMode: 'none', engine: 'pushfold', preset: null, name: 'Chips' }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input, dialog, toasts, SERVER } = t;
  const info = await fetch(`${SERVER}api/fs/info`).then((r) => r.json());
  const solved = () => until(() => $$('.act-btn').length > 0 && /iterations/.test(text('.pf-conv')) && !$('.solve-bar .btn.primary').disabled, 60000);
  await go('#/preflop');
  click('Solve');
  check('solved', await solved(), text('.solve-bar'));
  check('in big blinds', /Pot 2\.5 bb/.test(text('.node-info')), text('.node-info'));

  const file = `${info.workspace}/new-${Date.now().toString(36)}/chips.json`;
  click('Save…', $('.pane-l'));
  await until(() => dialog()?.querySelector('input[aria-label="File name"]'), 5000);
  input(dialog().querySelector('input[aria-label="File name"]'), file);
  let n = toasts.length;
  click('Save', dialog().querySelector('footer'));
  await until(() => toasts.length > n, 10000);
  check('a save makes the folder of its name', /^Saved/.test(toasts.at(-1)), toasts.at(-1));

  click('Open…', $('.pane-l'));
  await until(() => dialog()?.querySelector('input[aria-label=File]'), 8000);
  input(dialog().querySelector('input[aria-label=File]'), file);
  $$('.act-btn').forEach((b) => b.remove());
  click('Open', dialog().querySelector('footer'));
  check('opened and solved', await solved(), text('.solve-bar'));
  await sleep(300);
  check('still in big blinds', /Pot 2\.5 bb/.test(text('.node-info')) && !/\$/.test(text('.node-info')), text('.node-info'));
  check('the tournament form', JSON.parse(localStorage.getItem('theta.preflop.kind')) === 'tournament', localStorage.getItem('theta.preflop.kind'));
  const f = JSON.parse(localStorage.getItem('theta.preflop.tForm') || '{}');
  check('its ante is in the form', f.ante === 1 && f.anteMode === 'bb', `${f.ante} ${f.anteMode}`);

  // The Sims screen's table: the BB has 0.8bb, an ante of 0.125bb from everyone, so 0.675bb go in as its blind.
  localStorage.setItem('theta.preflop.view', '"sims"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [3, 8, 0.8], sb: 0.5, ante: 0.125, anteMode: 'all', model: 'chip', left: 3, payouts: '50, 30, 20', bountyMode: 'none', engine: 'pushfold', preset: null, name: 'Short' }));
  localStorage.setItem('theta.preflop.show', '"setup"');
  await go('#/');
  await go('#/preflop');
  if ($('.sm-host') && !$('.sm-host').hidden) click('Change');
  await sleep(200);
  click('Solve', $('.solve-bar'));
  check('the short blind as posted', await until(() => /Posted 0\.675bb/.test(text('.sp-table')), 60000), text('.sp-table'));
}
