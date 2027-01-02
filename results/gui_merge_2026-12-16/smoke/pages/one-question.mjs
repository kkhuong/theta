// What a page shows and what its form says are one question, or the page says that they are two: a solve of another tab shown from the list, a file opened while
// a solve runs, a server that was restarted, a form that is edited while it solves. What was typed and never solved is not replaced without a question.
const RANGE = '22+,A2s+,K9s+,QTs+,JTs,A9o+,KTo+';
const SPOT = { anteType: 'none', board: 'Kh7d2c9s', pot: 10, stack: 60, oop: RANGE, ip: RANGE, oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['33', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 3, bunching: 'none' };
export function before() {
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.postflop.form', JSON.stringify(SPOT));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, input, sleep, toasts, toastAfter, w, SERVER } = t;
  const ask = (path, body) => fetch(new URL(path, SERVER), body === undefined ? {} : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).then((answer) => answer.json());
  const kept = (key) => JSON.parse(sessionStorage.getItem(`theta.${key}`) ?? 'null');
  const keep = (key, value) => { for (const storage of [sessionStorage, localStorage]) storage.setItem(`theta.${key}`, JSON.stringify(value)); };
  const visible = (label) => $$('button').find((shown) => label.test(text(shown)) && !shown.hidden && !shown.closest('[hidden]'));
  const stop = () => visible(/^Stop$/);
  const changed = () => $$('.solve-bar [role="status"]').some((line) => !line.hidden && /has changed since this solve/.test(text(line)));
  const form = () => { const { board, pot, stack } = kept('postflop.form') ?? {}; return `${String(board).replaceAll(' ', '')} ${pot}/${stack}`; };
  const long = { ante: 0, small_blind: 0.5, big_blind: 1, oop_range: RANGE, ip_range: RANGE, accuracy: 0.0001, max_iterations: 1000000, cache: false, seats: { oop: 'BB', ip: 'BTN' }, bunching: 'none', cap: 3, bets: { flop: ['33', 'a'], turn: ['75', 'a'], river: ['75', 'a'] } };
  const begin = async (spot) => (await ask('api/jobs/postflop_solve', { ...long, ...spot })).job;
  const end = (job) => ask(`api/jobs/${job}/cancel`, {});
  const line = (words) => [...(dialog()?.querySelectorAll('.run-list li') ?? [])].find((row) => words.test(text(row)));
  const list = async (words) => { await until(() => !$('.bar-running').hidden, 15000); $('.bar-running').click(); await until(() => line(words), 15000); return line(words); };
  const top = () => $$('dialog').at(-1);
  const fieldOf = (label) => $$('.field, label').find((field) => label.test(text(field)) && field.querySelector('input'))?.querySelector('input');

  // ---------- typed, and never solved ----------
  await go('#/postflop');
  input(fieldOf(/^Pot/), '33');
  check('the form has what was typed', form() === 'Kh7d2c9s 33/60', form());
  // A solve that the server refuses is none: what was typed is still not solved.
  const real = globalThis.fetch;
  globalThis.fetch = (url, init) => (init?.method === 'POST' && /api\/jobs\/postflop_solve$/.test(String(url)) ? Promise.resolve(new Response('{"error":"refused here"}', { status: 400 })) : real(url, init));
  click(/^Solve/, $('.solve-bar'));
  check('a refused solve is said', await until(() => /refused here/i.test(text('.solve-bar')), 10000), text('.solve-bar'));
  globalThis.fetch = real;
  let job = await begin({ board: 'Qh9c3d7s', pot: 10, stack: 60 });
  check('the list tells two solves of a board apart', /Qh9c3d7s, BB and BTN, pot 10bb, 60bb behind/.test(text(await list(/Qh9c3d7s/))), text('.run-list'));
  click(/^Show$/, line(/Qh9c3d7s/));
  check('Show asks before what was typed goes', await until(() => /not solved, and goes/.test(text(top())), 8000), text(top()));
  if (/not solved, and goes/.test(text(top()))) {
    click(/^Cancel$/, top());
    await sleep(200);
    check('Cancel keeps it', form() === 'Kh7d2c9s 33/60' && kept('postflop.job') == null, form());
    click(/^Show$/, line(/Qh9c3d7s/));
    await until(() => /not solved, and goes/.test(text(top())), 8000);
    click(/^Show$/, top());
  }
  check('Show: the form is the one of that solve', await until(() => stop() && form() === 'Qh9c3d7s 10/60', 10000), form());
  check('and nothing has changed', !changed());

  // ---------- edited while it solves ----------
  input(fieldOf(/^(Effective )?[Ss]tack/), '90');
  check('an edit while it solves is said at once', await until(changed, 6000), text('.solve-bar'));
  await go('#/tools');
  await go('#/postflop');
  check('and by the page that comes back', await until(() => stop() && changed(), 8000), text('.solve-bar'));
  check('beside the form as it was typed', form() === 'Qh9c3d7s 10/90', form());
  await list(/Qh9c3d7s/);
  click(/^Show$/, line(/Qh9c3d7s/));
  check('the list shows the solve it follows without a question', await until(() => !dialog() && stop() && changed(), 8000), text(top()));

  // ---------- a file opened while a solve runs ----------
  const { result: queens } = await ask('api/postflop_solve', { ...long, board: 'QhQdQc4s2d', pot: 8, stack: 20, accuracy: 1 });
  const info = await ask('api/fs/info');
  const file = `${info.workspace}/queens-${Date.now().toString(36)}.theta`;
  const saved = await ask('api/postflop_save', { handle: queens.handle, save: file });
  check('a file to open', !saved.error, JSON.stringify(saved).slice(0, 200));
  const open = () => keep('app.pendingOpen', { path: file, kind: 'postflop', as: 'postflop' });
  let said = toasts.length;
  open();
  w.dispatchEvent(new w.Event('theta-pending-open'));
  check('a page with a solve at work opens nothing in its place', await toastAfter(said, /Wait for the solve to finish/, 8000) && form() === 'Qh9c3d7s 10/90', toasts.at(-1));
  await go('#/tools');
  open();
  said = toasts.length;
  await go('#/postflop');
  check('a page that comes back opens it', await until(() => form() === 'QhQdQc4s2d 8/20' && $$('.act-btn').length, 15000), form());
  check('and says where the solve is', toasts.slice(said).some((words) => /The solve goes on/.test(words)), toasts.slice(said).join());
  await go('#/tools');
  await go('#/postflop');
  check('the file stays with its form', await until(() => $$('.act-btn').length, 15000) && !stop() && !changed() && form() === 'QhQdQc4s2d 8/20', text('.solve-bar'));
  await end(job);
  await sleep(1500);
  check('also when the solve ends', form() === 'QhQdQc4s2d 8/20' && !stop() && !changed(), form());

  // ---------- a server that was restarted: it has no solve of that number ----------
  await go('#/tools');
  await until(() => $('.bar-running').hidden, 15000);
  keep('postflop.job', { id: 5, own: true });
  await go('#/postflop');
  check('a solve that is gone is said to be lost', await until(() => [...toasts, text('.solve-bar')].some((words) => /is lost: Theta was restarted/.test(words)), 8000), text('.solve-bar'));
  check('and followed no more', await until(() => kept('postflop.job') == null, 3000) && !stop());
  await go('#/tools');
  keep('multiway.job', { id: 5, own: true });
  said = toasts.length;
  w.dispatchEvent(new w.Event('theta-began'));
  check('on any page', await toastAfter(said, /is lost: Theta was restarted/, 12000), toasts.slice(said).join());

  // ---------- a preflop hand ----------
  const table = { big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', equity: { model: 'chip_ev' }, tree: { type: 'push_fold' } };
  await go('#/preflop');
  keep('preflop.kind', 'tournament');
  keep('preflop.view', 'classic');
  keep('preflop.tForm', { ...kept('preflop.tForm'), players: 3, stacks: [55, 77, 66] });
  await go('#/tools');
  const { session } = await ask('api/live', { ...table, stacks: [2200, 1900, 2500], engine: 'monte_carlo', iterations: 0 });
  while ((await ask(`api/live/${session}`)).state === 'building') await sleep(100);
  await ask(`api/live/${session}/run`, { iterations: 2000000000 });
  await list(/Preflop/);
  click(/^Show$/, line(/Preflop/));
  check('Preflop: Show asks too', await until(() => /not solved, and goes/.test(text(top())), 8000), text(top()));
  if (/not solved, and goes/.test(text(top()))) click(/^Show$/, top());
  const stacks = () => kept('preflop.tForm')?.stacks?.join('/');
  check('and its form is the one of the hand', await until(() => stacks() === '22/19/25' && stop(), 15000), stacks());
  await sleep(1200);
  check('nothing has changed there', !changed());
  const first = $$('input').find((field) => field.value === '22');
  check('the stack is on screen', !!first);
  if (first) input(first, '23');
  check('an edit while it solves is said there too', await until(changed, 8000), $$('.solve-bar').map(text).join());
  await ask(`api/live/${session}/cancel`, {});
  check('nothing runs', await until(() => $('.bar-running').hidden, 30000));

  // ---------- no server ----------
  job = await begin({ board: 'Jh8c2d5s', pot: 10, stack: 60 });
  await list(/Jh8c2d5s/);
  const answers = globalThis.fetch;
  globalThis.fetch = (url, init) => (/api\/jobs/.test(String(url)) ? Promise.reject(new TypeError('no server')) : answers(url, init));
  check('a server that does not answer is said', await until(() => /Theta is not answering/.test(text('.run-list')), 8000), text('.run-list'));
  globalThis.fetch = answers;
  await end(job);
  check('and the list goes on when it does', await until(() => /Nothing is running/.test(text('.run-list')), 12000), text('.run-list'));
}
