// What a user made stays his: a stopped full tree goes on, a file's name keeps its dots, a refused name stays in the dialog, a shorter table loses its first
// seats, an ante typed first keeps its size, a nodelock stays when the spot is solved again.
const SPOT = { anteType: 'none', board: 'Ks8h4d2c7s', pot: 10, stack: 20, oop: 'AA,KQs,QJs,76s,99', ip: 'KK,AKs,JTs,A5s,T9s', oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['', ''], turn: ['', ''], river: ['75,a', 'a'] }, cap: 2, bunching: 'none', maxIterations: 100, accuracyV: 3 };
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [15, 15, 15], sb: 0.5, ante: 1, anteMode: 'bb', model: 'chip', left: 3, bountyMode: 'none', engine: 'full', samples: 50000000, postflop: false, preset: null, name: 'Stopped 12.5bb' }));
  localStorage.setItem('theta.postflop.form', JSON.stringify(SPOT));
  localStorage.setItem('theta.postflop.simView', 'false');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, input, sleep, w } = t;
  const visible = (re, root) => $$('button', root).find((b) => re.test(text(b)) && !b.hidden && !b.closest('[hidden]'));
  const kept = (key) => JSON.parse(localStorage.getItem(`theta.${key}`) || 'null');
  const samples = () => Number(/([\d.]+) million samples/.exec(text('.pf-conv'))?.[1] ?? 0);

  // ---------- Stop, then more samples ----------
  await go('#/preflop');
  click(/^Solve/, $('.solve-bar'));
  await until(() => /samples/i.test(text('.solve-bar')) && visible(/^Stop$/), 20000);
  await sleep(2500);
  click(visible(/^Stop$/));
  await until(() => !visible(/^Stop$/) && samples() > 0, 30000);
  const had = samples();
  click(visible(/^Run options/));
  const d = await until(() => dialog(), 3000);
  input(d.querySelector('select'), '0');
  input(d.querySelectorAll('input.num-in')[0], 2000000);
  click(/^Sample$/, d.querySelector('footer'));
  await sleep(500);
  await until(() => !visible(/^Stop$/) && samples() > had, 60000);
  check('a stopped full tree samples on', samples() >= had + 1.9, `${had} to ${samples()} million`);

  // ---------- its file ----------
  click(visible(/^Save…$/));
  await until(() => dialog(), 3000);
  const name = () => dialog()?.querySelector('input[aria-label="File name"]');
  check('the name proposed keeps its dots', name().value === 'hands/Stopped 12.5bb.theta' || name().value === 'Stopped 12.5bb.theta', name().value);
  input(name(), '/nowhere/A 12.5bb');
  click(/^Save$/, dialog().querySelector('footer'));
  const said = await until(() => dialog() && $$('.dlg-err', dialog()).find((x) => !x.hidden), 5000);
  check('a refused place: the dialog stays with what was typed', !!said && name()?.value === '/nowhere/A 12.5bb', `${said && text(said)} ${name()?.value}`);
  input(name(), 'A 12.5bb');
  click(/^Save$/, dialog().querySelector('footer'));
  await until(() => !dialog(), 8000);
  check('saved as A 12.5bb.theta', /A 12\.5bb\.theta$/.test(kept('app.recent')?.[0]?.path || ''), kept('app.recent')?.[0]?.path);

  // ---------- the table and the ante of the tournament form ----------
  click($$('.preset').find((x) => text(x) === 'Final table'));
  const before = kept('preflop.tForm').stacks;
  const seats = $$('select[aria-label="Players at the table"]').find((x) => !x.closest('[hidden]'));
  seats.value = '8'; seats.dispatchEvent(new w.Event('change', { bubbles: true }));
  check('a seat less: the first one goes', kept('preflop.tForm').stacks.join() === before.slice(1).join(), kept('preflop.tForm').stacks.join());
  const payer = (l) => click($$('[role=radio]').find((x) => text(x) === l && !x.closest('[hidden]')));
  payer('None');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ ...kept('preflop.tForm'), anteMode: '', ante: '' }));
  await go('#/tools'); await go('#/preflop');
  input(await until(() => $$('input[aria-label="Ante"]').find((x) => !x.closest('[hidden]')), 3000), '1.5');
  payer('BB ante');
  check('an ante typed before its payer keeps its size', kept('preflop.tForm').ante === 1.5 && kept('preflop.tForm').anteMode === 'bb', JSON.stringify([kept('preflop.tForm').ante, kept('preflop.tForm').anteMode]));

  // ---------- a nodelock, and Solve again ----------
  const call = (op, args) => fetch(`${t.SERVER}api/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) }).then((r) => r.json());
  const lines = async () => (await call('postflop_locks', { handle: kept('postflop.handle') })).result?.details?.map((x) => x.path).join();
  await go('#/postflop');
  await until(() => $('.rin'), 5000);
  const solve = async () => { const was = kept('postflop.handle'); click($$('.solve-bar button').find((x) => /^Solve/.test(text(x)))); await until(() => kept('postflop.handle') !== was && !visible(/^Stop$/) && !$$('.solve-bar .btn.primary')[0].disabled, 30000); await sleep(300); };
  await solve();
  await call('postflop_lock', { handle: kept('postflop.handle'), line: 'r:0:c', strategy: { all: [0, 0, 1] }, max_iterations: 50 });
  const mark = t.toasts.length;
  await solve();
  check('the nodelock is in the new solve too, and it is said', await lines() === 'r:0:c' && t.toasts.slice(mark).some((x) => /Solved with your 1 nodelock/.test(x)), `${await lines()} ${t.toasts.slice(mark).join(' | ')}`);
  // The all-in is another number at another stack, and the same action.
  const stack = $$('.field, label').find((field) => /^(Effective )?[Ss]tack/.test(text(field)) && field.querySelector('input')).querySelector('input');
  input(stack, '30');
  const deeper = t.toasts.length;
  await solve();
  check('and at another stack', await lines() === 'r:0:c' && t.toasts.slice(deeper).some((said) => /Solved with your 1 nodelock/.test(said)), t.toasts.slice(deeper).join(' | '));
}
