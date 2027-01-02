// The server is away for a moment while a solve runs: each page says so, goes on following when it answers again, and its Stop is heard. A solve that a restart
// took away is said to be lost. Preflop (begun here, and found again), Postflop and 3-way.
const RANGE = '22+,A2s+,K9s+,QTs+,JTs,A9o+,KTo+';
export function before() {
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.preflop.view', '"classic"');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, toasts, toastAfter, SERVER } = t;
  const answers = globalThis.fetch;
  const ask = (path, body, method = body === undefined ? 'GET' : 'POST') => answers(new URL(path, SERVER), { method, ...(body === undefined ? {} : { headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }) }).then((answer) => answer.json());
  const away = () => { globalThis.fetch = () => Promise.reject(new TypeError('no server')); };
  const back = () => { globalThis.fetch = answers; };
  const stop = () => $$('.solve-bar button').find((shown) => /^Stop$/.test(text(shown)) && !shown.hidden);
  const bar = () => text('.solve-bar');
  const line = (words) => [...(dialog()?.querySelectorAll('.run-list li') ?? [])].find((row) => words.test(text(row)));
  const asks = () => /^Show this solve instead/.test(text($$('dialog').at(-1)));
  const show = async (words) => { await until(() => !$('.bar-running').hidden, 15000); $('.bar-running').click(); await until(() => line(words), 15000); click(/^Show$/, line(words)); await until(() => stop() || asks(), 15000); if (asks()) click(/^Show$/, $$('dialog').at(-1)); await until(() => stop(), 15000); };
  const runs = async (id) => (await ask('api/jobs')).jobs.find((work) => work.id === id)?.state === 'running';

  /** A solve that is followed: silence, and on again; then a Stop that nobody hears at first. */
  async function gap(what, id) {
    await until(() => /\d/.test(bar()) && !/not answering/.test(bar()), 15000);
    away();
    check(`${what}: the silence is said`, await until(() => /Theta is not answering. Trying again/.test(bar()), 8000), bar());
    await sleep(1500);
    check(`${what}: and its Stop stays`, stop());
    back();
    check(`${what}: it goes on`, await until(() => stop() && !/not answering/.test(bar()), 8000) && await runs(id), bar());
    away();
    await until(() => /not answering/.test(bar()), 8000);
    stop()?.click();
    await sleep(300);
    back();
    check(`${what}: a Stop that nobody heard is told again`, await until(() => !stop(), 30000) && !await runs(id), bar());
  }

  // ---------- Preflop ----------
  const table = { stacks: [1500, 1500, 1500], big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', equity: { model: 'chip_ev' }, tree: { type: 'push_fold' } };
  const hand = async () => {
    const { session } = await ask('api/live', { ...table, engine: 'monte_carlo', iterations: 0 });
    while ((await ask(`api/live/${session}`)).state === 'building') await sleep(100);
    await ask(`api/live/${session}/run`, { iterations: 2000000000 });
    return session;
  };
  await go('#/tools');
  let session = await hand();
  await show(/Preflop/);
  await gap('Preflop', session);
  await until(() => $('.bar-running').hidden, 15000);
  await go('#/tools');
  session = await hand();
  await show(/Preflop/);
  let said = toasts.length;
  // (As after a restart: the server has no such hand.)
  await ask(`api/live/${session}`, undefined, 'DELETE');
  check('Preflop: a hand that is lost is said', await until(() => /Theta was restarted/.test(toasts.slice(said).join() + bar()), 10000), toasts.slice(said).join());
  check('and the page is free again', await until(() => !stop() && $$('.solve-bar button').some((shown) => /^Solve/.test(text(shown)) && !shown.disabled), 5000), bar());

  // ---------- Postflop ----------
  const spot = { board: 'Qh9c3d7s', pot: 10, ante: 0, small_blind: 0.5, big_blind: 1, accuracy: 0.0001, cache: false, bunching: 'none' };
  await go('#/tools');
  const { job } = await ask('api/jobs/postflop_solve', { ...spot, stack: 60, oop_range: RANGE, ip_range: RANGE, max_iterations: 1000000, seats: { oop: 'BB', ip: 'BTN' } });
  await show(/Qh9c3d7s/);
  await gap('Postflop', job);

  // ---------- a page that is left watches no more ----------
  await go('#/tools');
  const next = (await ask('api/jobs/postflop_solve', { ...spot, board: 'Jh8c2d5s', stack: 60, oop_range: RANGE, ip_range: RANGE, max_iterations: 1000000, seats: { oop: 'BB', ip: 'BTN' } })).job;
  await show(/Jh8c2d5s/);
  for (let times = 0; times < 3; times++) { await go('#/tools'); await go('#/postflop'); await until(() => stop(), 8000); }
  await sleep(1500);
  let questions = 0;
  globalThis.fetch = (url, init) => { if (String(url).endsWith(`/api/jobs/${next}`)) questions++; return answers(url, init); };
  await sleep(3000);
  check('after three returns one page asks', questions >= 3 && questions <= 8, questions);
  await go('#/tools');
  await sleep(700);
  questions = 0;
  await sleep(1500);
  check('a page that is left asks no more', questions === 0, questions);
  await ask(`api/jobs/${next}/cancel`, {});
  await sleep(2000);
  back();
  check('and leaves nothing in the top bar', !/Postflop \d/.test(text('header') + text('.bar')), text('.bar'));
  await go('#/postflop');
  check('the page that comes back shows the answer', await until(() => $$('.act-btn').length, 20000) && !stop());

  // ---------- 3-way ----------
  await go('#/tools');
  const info = await ask('api/fs/info');
  const players = ['SB', 'BB', 'BTN'].map((name) => ({ name, range: 'AA-TT,AKs,AQs,KQs', stack: 30 }));
  const begun = await ask('api/jobs/postflop_solve_multiway', { board: 'Qh9c3d7s', pot: 9, ante: 0, small_blind: 0.5, big_blind: 1, players, target_exploitability: 0.00001, iterations: 1000000, bunching: 'none', detail_depth: 1, hand_evs: true, save: `${info.workspace}/three-${Date.now().toString(36)}.theta` });
  await show(/SB, BB and BTN/);
  await gap('3-way', begun.job);
}
