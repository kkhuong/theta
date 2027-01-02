// The first solve ever in a browser fails: what was typed is not solved, and Show of another solve asks before it goes. Preflop: refused while its tree is built, when
// the hand has its session already. Postflop and 3-way: a solve that had shown progress before it failed.
const RANGE = '22+,A2s+,K9s+,QTs+,JTs,A9o+,KTo+';
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, players: 3, stacks: [77, 15, 15], model: 'chip', left: 3, payouts: '', engine: 'full', bountyMode: 'none', anteMode: 'none', ante: 0, samples: 100000, solver: 'auto', postflop: false }));
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', board: 'Kh7d2c9s', pot: 33, stack: 60, oop: RANGE, ip: RANGE, oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['33', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 3, bunching: 'none', accuracyV: 2, accuracy: 0.001 }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, input, sleep, SERVER } = t;
  const answers = globalThis.fetch;
  const ask = (path, body) => answers(new URL(path, SERVER), body === undefined ? {} : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).then((answer) => answer.json());
  const kept = (key) => JSON.parse(sessionStorage.getItem(`theta.${key}`) ?? 'null');
  const line = (words) => [...(dialog()?.querySelectorAll('.run-list li') ?? [])].find((row) => words.test(text(row)));
  const top = () => $$('dialog').at(-1);
  const error = () => $$('.solve-bar .err[role="alert"]').find((shown) => !shown.hidden && text(shown));
  /** Solve, with yes to what is asked before a big tree, until the page says what is wrong. */
  async function solveFails() {
    click(/^Solve/, $('.solve-bar'));
    return until(() => { if (dialog() && !error()) dialog().querySelector('footer .primary, footer .danger')?.click(); return error(); }, 30000);
  }
  async function showAsks(what, words) {
    await until(() => !$('.bar-running').hidden, 15000);
    $('.bar-running').click();
    await until(() => line(words), 15000);
    click(/^Show$/, line(words));
    check(`${what}: Show asks before what was typed goes`, await until(() => /not solved, and goes/.test(text(top())), 5000), text(top()));
    for (const open of $$('dialog').reverse()) { open.close(); open.remove(); }
  }

  // ---------- Preflop ----------
  await go('#/preflop');
  await until(() => $('.solve-bar'), 8000);
  globalThis.fetch = (url, init) => (init?.method === 'POST' && String(url).endsWith('/api/live')
    ? answers(url, { ...init, body: JSON.stringify({ ...JSON.parse(init.body), engine: 'monte_carlo', tree: { type: 'script', source: 'no script' } }) }) : answers(url, init));
  check('Preflop: a tree that does not compile is refused', await solveFails(), text('.solve-bar'));
  globalThis.fetch = answers;
  check('and is not kept as the hand on screen', !kept('preflop.current'), JSON.stringify(kept('preflop.current')).slice(0, 200));
  const { session } = await ask('api/live', { stacks: [1200, 1200, 1200], big_blind: 100, small_blind: 50, ante: 0, tree: { type: 'push_fold' }, engine: 'monte_carlo', iterations: 0 });
  while ((await ask(`api/live/${session}`)).state === 'building') await sleep(100);
  await ask(`api/live/${session}/run`, { iterations: 2000000000 });
  await showAsks('Preflop', /3 players, 12 bb/);
  check('and the form stays', kept('preflop.tForm')?.stacks?.[0] === 77, kept('preflop.tForm')?.stacks?.join());
  await ask(`api/live/${session}/cancel`, {});
  await until(() => $('.bar-running').hidden, 30000);

  // ---------- Postflop and 3-way: failed after it had begun ----------
  /** Solves the form on screen with `change` in its question, and has the server say that it failed once it is at work. */
  async function failsLater(what, change) {
    let progress = 0;
    globalThis.fetch = async (url, init) => {
      // (Long enough to be seen at work, and never from the cache.)
      const begins = init?.method === 'POST' && /\/api\/jobs\/postflop_solve/.test(String(url));
      const answer = await answers(url, begins ? { ...init, body: JSON.stringify({ ...JSON.parse(init.body), ...change }) } : init);
      if (init?.method || !/\/api\/jobs\/\d+$/.test(String(url))) return answer;
      const status = await answer.json();
      if (status.progress?.iterations) progress++;
      const body = progress > 2 ? { job: status.job, operation: status.operation, state: 'failed', error: 'failed here' } : status;
      return new Response(JSON.stringify(body), { headers: { 'content-type': 'application/json' } });
    };
    check(`${what}: a solve that fails later is said`, /failed here/i.test(text(await solveFails())) && progress > 2, text('.solve-bar'));
    globalThis.fetch = answers;
    for (const work of (await ask('api/jobs')).jobs) if (work.kind === 'job' && work.state === 'running') await ask(`api/jobs/${work.id}/cancel`, {});
  }
  await go('#/postflop');
  await until(() => $('.solve-bar'), 8000);
  await failsLater('Postflop', { accuracy: 0.0001, max_iterations: 1000000, cache: false });
  const { job } = await ask('api/jobs/postflop_solve', { board: 'Qh9c3d7s', pot: 10, stack: 60, ante: 0, small_blind: 0.5, big_blind: 1, oop_range: RANGE, ip_range: RANGE, accuracy: 0.0001, max_iterations: 1000000, cache: false, bunching: 'none' });
  await showAsks('Postflop', /Qh9c3d7s/);
  await ask(`api/jobs/${job}/cancel`, {});
  await until(() => $('.bar-running').hidden, 15000);

  const info = await ask('api/fs/info');
  await go('#/multiway');
  await until(() => $('.solve-bar'), 8000);
  // (Its form is filled with a spot of its own.)
  const players = ['SB', 'BB', 'BTN'].map((name) => ({ name, range: 'AA-TT,AKs,AQs,KQs', stack: 30 }));
  const three = (board) => ask('api/jobs/postflop_solve_multiway', { board, pot: 9, ante: 0, small_blind: 0.5, big_blind: 1, players, target_exploitability: 0.00001, iterations: 1000000, bunching: 'none', detail_depth: 1, hand_evs: true, save: `${info.workspace}/three-${board}.theta` });
  const first = await three('Kh7d2c9s');
  await until(() => !$('.bar-running').hidden, 15000);
  $('.bar-running').click();
  await until(() => line(/Kh7d2c9s/), 15000);
  click(/^Show$/, line(/Kh7d2c9s/));
  await until(() => kept('multiway.job'), 15000);
  await ask(`api/jobs/${first.job}/cancel`, {});
  await until(() => !kept('multiway.job') && /Solved/.test(text('#main')), 30000);
  await go('#/tools');
  await go('#/multiway');
  const pot = await until(() => $$('.field, label').find((field) => /^Pot/.test(text(field)) && field.querySelector('input'))?.querySelector('input'), 8000);
  input(pot, '33');
  await failsLater('3-way', { target_exploitability: 0.00001, iterations: 1000000 });
  const other = await three('Jh8c2d5s');
  await showAsks('3-way', /Jh8c2d5s/);
  await ask(`api/jobs/${other.job}/cancel`, {});
}
