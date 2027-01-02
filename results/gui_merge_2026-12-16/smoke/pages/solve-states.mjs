// In every state of a solve the page, the top bar and the list of what runs say the same: nothing asked, asked, at work, silent, told to stop, done, failed, lost.
// Postflop and 3-way. And a page that is left while the spot before is still being closed follows its solve when it is opened again.
const RANGE = '22+,A2s+,K9s+,QTs+,JTs,A9o+,KTo+';
export function before() {
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', board: 'Kh7d2c9s', pot: 10, stack: 60, oop: RANGE, ip: RANGE, oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['33', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 3, bunching: 'none' }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, key, sleep, toasts, toastAfter, w, SERVER } = t;
  const answers = globalThis.fetch;
  const back = () => { globalThis.fetch = answers; };
  const ask = (path, body) => answers(new URL(path, SERVER), body === undefined ? {} : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).then((answer) => answer.json());
  const button = (label) => $$('.solve-bar button').find((shown) => label.test(text(shown)));
  const line = (words) => [...(dialog()?.querySelectorAll('.run-list li') ?? [])].find((row) => words.test(text(row)));
  const error = () => $$('.solve-bar .err[role="alert"]').find((shown) => !shown.hidden && text(shown));
  const name = { '#/postflop': /Postflop \d/, '#/multiway': /3-way/ };

  /** What each place says: is a solve at work? */
  const says = (page) => ({
    solve: button(/^Solve/).disabled, stop: !button(/^Stop/).hidden, progress: !$('.solve-bar .pb').hidden, top: name[page].test(text('.bar-status')), list: !$('.bar-running').hidden,
  });
  /** All of them, once the list has had its time to look. `but`: who is not asked (the top bar has nothing to say before the first report). */
  async function agree(what, page, is_at_work, but = []) {
    const right = () => Object.entries(says(page)).every(([who, said]) => but.includes(who) || said === is_at_work);
    check(what, await until(right, 14000), JSON.stringify(says(page)));
  }
  /** Asks the server with `change` in the question of the page's own solve. */
  const asking = (change) => {
    globalThis.fetch = (url, init) => (init?.method === 'POST' && /\/api\/jobs\/postflop_solve/.test(String(url))
      ? answers(url, { ...init, body: JSON.stringify({ ...JSON.parse(init.body), ...change }) }) : answers(url, init));
  };
  /** Solve, with yes to what is asked before a big tree. */
  async function pressSolve() {
    click(/^Solve/, $('.solve-bar'));
    await until(() => { if (dialog() && !button(/^Solve/).disabled) dialog().querySelector('footer .primary, footer .danger')?.click(); return button(/^Solve/).disabled || error(); }, 20000);
  }

  async function everyState(what, page, long) {
    await agree(`${what}: nothing asked`, page, false);
    asking(long);
    await pressSolve();
    check(`${what}: asked, the page is at work at once`, says(page).solve && says(page).stop && says(page).progress, JSON.stringify(says(page)));
    await agree(`${what}: at work`, page, true);
    // The server is away: the page waits, and the list leaves what it knew.
    globalThis.fetch = () => Promise.reject(new TypeError('no server'));
    await until(() => /not answering/.test(text('.solve-bar')), 8000);
    await agree(`${what}: silent`, page, true);
    back();
    await until(() => !/not answering/.test(text('.solve-bar')), 8000);
    // Told to stop, and not at its next look yet: the word of it is held back.
    let isHeld = true;
    globalThis.fetch = async (url, init) => { if (/\/cancel$/.test(String(url))) while (isHeld) await sleep(50); return answers(url, init); };
    button(/^Stop/).click();
    await sleep(700);
    await agree(`${what}: told to stop, and still at work`, page, true);
    isHeld = false;
    await agree(`${what}: done`, page, false);
    back();
    // Failed: the server's own word after it had begun.
    asking(long);
    await pressSolve();
    await agree(`${what}: at work again`, page, true);
    const { jobs } = await ask('api/jobs');
    const { id } = jobs.find((work) => work.kind === 'job' && work.state === 'running' && !work.caller_waits);
    globalThis.fetch = async (url, init) => (!init?.method && String(url).endsWith(`/api/jobs/${id}`)
      ? new Response(JSON.stringify({ job: id, state: 'failed', error: 'failed here' }), { headers: { 'content-type': 'application/json' } }) : answers(url, init));
    await until(error, 8000);
    await ask(`api/jobs/${id}/cancel`, {});
    check(`${what}: failed, and it is said`, /failed here/i.test(text(error())), text('.solve-bar'));
    await agree(`${what}: failed`, page, false);
    back();
  }

  await go('#/postflop');
  await until(() => $('.solve-bar'), 8000);
  await everyState('Postflop', '#/postflop', { accuracy: 0.0001, max_iterations: 1000000, settle: false, cache: false });

  // ---------- opened while the server is away ----------
  asking({ accuracy: 0.0001, max_iterations: 1000000, settle: false, cache: false });
  await pressSolve();
  await agree('at work, to be left', '#/postflop', true);
  globalThis.fetch = () => Promise.reject(new TypeError('no server'));
  await go('#/tools');
  await go('#/postflop');
  check('a page opened while the server is away waits for its solve', await until(() => /not answering/.test(text('.solve-bar')), 8000) && says('#/postflop').solve && says('#/postflop').stop, text('.solve-bar'));
  back();
  await agree('and follows it when it answers', '#/postflop', true);
  check('no second solve was begun', (await ask('api/jobs')).jobs.filter((work) => work.state === 'running' && !work.caller_waits).length === 1);
  button(/^Stop/).click();
  await agree('and stops it', '#/postflop', false);

  // ---------- one work at a time ----------
  await until(() => $$('.act-btn').length, 20000);
  globalThis.fetch = (url, init) => (init?.method === 'POST' && /\/api\/jobs\/postflop_lock/.test(String(url))
    ? answers(url, { ...init, body: JSON.stringify({ ...JSON.parse(init.body), accuracy: 0.0001, max_iterations: 1000000 }) }) : answers(url, init));
  const locksAtWork = async () => (await ask('api/jobs')).jobs.filter((work) => work.operation === 'postflop_lock' && work.state === 'running').length;
  key('l', {}, w.document.body);
  await until(() => says('#/postflop').stop, 8000);
  await sleep(1200);
  const said = toasts.length;
  key('l', {}, w.document.body);
  await toastAfter(said, /Wait for the solve to finish/, 5000);
  check('a nodelock while one solves is refused, and it is said', toasts.slice(said).some((words) => /Wait for the solve to finish/.test(words)) && await locksAtWork() === 1, `${toasts.slice(said).join()} ${await locksAtWork()}`);
  button(/^Stop/).click();
  await agree('Stop ends all there is', '#/postflop', false);
  await sleep(1500);
  check('and nothing begins after it', await locksAtWork() === 0 && !says('#/postflop').stop);
  back();

  // ---------- left while the spot before is being closed ----------
  // (A spot has to be open: a short one.)
  asking({ accuracy: 5, cache: false });
  await pressSolve();
  await until(() => !button(/^Solve/).disabled && $$('.act-btn').length, 30000);
  let closing = false;
  globalThis.fetch = async (url, init) => {
    if (/postflop_close/.test(String(url))) { closing = true; await sleep(1500); }
    return answers(url, init?.method === 'POST' && /\/api\/jobs\/postflop_solve$/.test(String(url)) ? { ...init, body: JSON.stringify({ ...JSON.parse(init.body), accuracy: 0.0001, max_iterations: 1000000, settle: false, cache: false }) } : init);
  };
  await pressSolve();
  await until(() => closing, 5000);
  await go('#/tools');
  await go('#/postflop');
  check('a page left while the spot before is being closed follows its solve', await until(() => closing && !button(/^Stop/)?.hidden && button(/^Solve/)?.disabled, 8000), text('.solve-bar'));
  await agree('and all say so', '#/postflop', true);
  check('there is one solve', (await ask('api/jobs')).jobs.filter((work) => work.state === 'running' && !work.caller_waits).length === 1);
  button(/^Stop/).click();
  await agree('and its end', '#/postflop', false);
  back();

  // ---------- 3-way, with a spot of its own in the form ----------
  await go('#/multiway');
  await until(() => $('.solve-bar'), 8000);
  const info = await ask('api/fs/info');
  const players = ['SB', 'BB', 'BTN'].map((seat) => ({ name: seat, range: 'AA-TT,AKs,AQs,KQs', stack: 30 }));
  const { job } = await ask('api/jobs/postflop_solve_multiway', { board: 'Kh7d2c9s', pot: 9, ante: 0, small_blind: 0.5, big_blind: 1, players, target_exploitability: 0.00001, iterations: 1000000, bunching: 'none', detail_depth: 1, hand_evs: true, save: `${info.workspace}/states.theta` });
  await until(() => !$('.bar-running').hidden, 15000);
  $('.bar-running').click();
  await until(() => line(/Kh7d2c9s/), 15000);
  click(/^Show$/, line(/Kh7d2c9s/));
  await until(() => !button(/^Stop/)?.hidden, 15000);
  await agree('3-way: shown from the list', '#/multiway', true);
  await ask(`api/jobs/${job}/cancel`, {});
  await until(() => /Solved/.test(text('#main')), 30000);
  await go('#/tools');
  await go('#/multiway');
  await until(() => $('.solve-bar'), 8000);
  await everyState('3-way', '#/multiway', { target_exploitability: 0.00001, iterations: 1000000 });
  w.dispatchEvent(new w.Event('theta-began'));
}
