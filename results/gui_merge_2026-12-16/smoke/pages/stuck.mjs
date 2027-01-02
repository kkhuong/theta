// Nothing leaves a person stuck: a file is renamed, moved and deleted in Files, Theta's own files are out of sight, Back closes a dialog, a running solve is
// found again by a page that comes back, shown and stopped from the list of what runs.
const RANGE = '22+,A2s+,K9s+,QTs+,JTs,A9o+,KTo+';
const SPOT = { anteType: 'none', board: 'Ks8h4d', pot: 10, stack: 60, oop: RANGE, ip: RANGE, oopPos: 'BB', ipPos: 'BTN', bets: { flop: ['33,75', 'a'], turn: ['75', 'a'], river: ['75,a', 'a'] }, cap: 3, bunching: 'none', accuracyV: 3 };
export function before(t) {
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.postflop.form', JSON.stringify(SPOT));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, input, sleep, w, SERVER } = t;
  const stamp = Date.now().toString(36);
  const visible = (re, root) => $$('button', root).find((b) => re.test(text(b)) && !b.hidden && !b.closest('[hidden]'));
  const put = (path) => fetch(new URL(`/api/fs/upload?path=${encodeURIComponent(path)}`, SERVER), { method: 'POST', body: 'x' });
  const foot = () => dialog().querySelector('footer');

  // ---------- Files ----------
  await put(`note-${stamp}.json`);
  await fetch(new URL(`/api/fs/upload?name=own-${stamp}.txt`, SERVER), { method: 'POST', body: 'x' });
  await go('#/files');
  const row = (name) => $$('.fp-row').find((r) => text(r).includes(name));
  await until(() => row(`note-${stamp}`), 10000);
  check('own files are out of sight', !row(`own-${stamp}`));
  const own = $('.fp-tools input[type=checkbox]');
  own.click();
  check('and shown when asked for', await until(() => row(`own-${stamp}`), 3000));
  own.click();
  const more = async (name, what) => {
    row(name).querySelector('button[aria-label^="More"]').click();
    await sleep(50);
    click(what, $('.mn'));
    await until(() => dialog(), 3000);
  };
  await more(`note-${stamp}`, /^Rename/);
  input(dialog().querySelector('input'), `Final ${stamp} 12.5bb`);
  click(/^Rename$/, foot());
  check('renamed, with its dots and its ending', await until(() => row(`Final ${stamp} 12.5bb.json`), 8000), text('.fp-list').slice(0, 200));
  await put(`taken-${stamp}.json`);
  await more(`Final ${stamp}`, /^Rename/);
  input(dialog().querySelector('input'), `taken-${stamp}`);
  click(/^Rename$/, foot());
  check('a name that is taken is refused in the dialog', await until(() => /there already/.test(text(dialog()?.querySelector('.dlg-err'))), 5000));
  click(/^Cancel$/, foot());
  await more(`Final ${stamp}`, /^Move/);
  input(dialog().querySelector('input'), `study-${stamp}`);
  click(/^Move$/, foot());
  check('moved into a new folder', await until(() => text(row(`Final ${stamp}`)).includes(`study-${stamp}`), 8000));
  await more(`Final ${stamp}`, /^Delete/);
  click(/^Keep it$/, foot());
  await sleep(300);
  check('delete asks', row(`Final ${stamp}`));
  await more(`Final ${stamp}`, /^Delete/);
  click(/^Delete$/, foot());
  check('deleted', await until(() => !row(`Final ${stamp}`), 8000));

  // ---------- Back ----------
  await go('#/tools');
  await go('#/files');
  $('.bar-keys').click();
  await until(() => dialog(), 3000);
  w.history.back();
  check('Back closes the dialog', await until(() => !dialog(), 3000));
  await sleep(300);
  check('and the page stays', /files/.test(w.location.hash) && $('.fp-list'), w.location.hash);
  w.history.back();
  check('Back again goes back', await until(() => /tools/.test(w.location.hash), 3000), w.location.hash);

  // ---------- the import from a tracker ----------
  await go('#/import');
  check('no import from a tracker yet', !visible(/tracker/i));

  // ---------- a solve belongs to the server ----------
  const stop = () => visible(/^Stop/, $('.solve-bar'));
  await go('#/postflop');
  click(/^Solve/, $('.solve-bar'));
  await until(() => visible(/^Solve anyway/) || stop(), 10000);
  visible(/^Solve anyway/)?.click();
  check('the top bar says that it runs', await until(() => /1 running/.test(text('.bar-running')) && !$('.bar-running').hidden, 15000), text('.bar-running'));
  await go('#/tools');
  check('on every page', !$('.bar-running').hidden);
  await go('#/postflop');
  check('the page that comes back has its Stop', await until(stop, 8000));
  check('and begins no second solve', visible(/^Solve/, $('.solve-bar'))?.disabled !== false);
  await go('#/tools');
  const listed = async () => { $('.bar-running').click(); return until(() => dialog()?.querySelector('.run-list li button') && dialog(), 5000); };
  let list = await listed();
  const line = (re) => [...(dialog()?.querySelectorAll('.run-list li') ?? [])].find((x) => re.test(text(x)));
  check('the list says what it solves and how far it is', await until(() => /Postflop solve\s*Ks8h4d.*\d iterations/.test(text(line(/Ks8h4d/))), 8000), text(list));
  click(/^Show$/, list);
  check('Show opens its page', await until(() => /postflop/.test(w.location.hash) && stop(), 8000));
  await listed();
  await until(() => line(/Ks8h4d/), 5000);
  click(/^Stop$/, line(/Ks8h4d/));
  click(/^Close$/, foot());
  check('Stop ends it, and its page shows what it has', await until(() => !stop() && !/No solve yet/.test(text('#main')), 60000), text('#main').slice(0, 160));
  check('nothing runs', await until(() => $('.bar-running').hidden, 12000));

  // ---------- solves that somebody else began on the same server ----------
  const post = (path, body) => fetch(new URL(path, SERVER), { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }).then((r) => r.json());
  const long = { pot: 10, stack: 60, ante: 0, oop_range: RANGE, ip_range: RANGE, accuracy: 0.0001, max_iterations: 1000000, cache: false };
  await go('#/tools');
  const { job } = await post('/api/jobs/postflop_solve', { ...long, board: 'Qh9c3d7s', small_blind: 0.5, big_blind: 1, seats: { oop: 'SB', ip: 'CO' } });
  const waited = post('/api/postflop_solve', { ...long, board: 'Jh8c2d5s' });
  check('both are counted', await until(() => /2 running/.test(text('.bar-running')), 15000), text('.bar-running'));
  list = await listed();
  check('another one\'s solve is there, with its seats', await until(() => /SB and CO.*% of the pot/.test(text(line(/Qh9c3d7s/))), 20000), text(list));
  const names = (li) => [...li.querySelectorAll('button')].map(text).join();
  await until(() => line(/Jh8c2d5s/), 8000);
  check('one that somebody waits for has Stop alone', names(line(/Jh8c2d5s/)) === 'Stop' && names(line(/Qh9c3d7s/)) === 'Show,Stop', text(list));
  click(/^Stop$/, line(/Jh8c2d5s/));
  check('and Stop gives them what it has', (await waited).result?.exploitability_pct > 0);
  click(/^Show$/, line(/Qh9c3d7s/));
  check('Show follows it: its board, its seats and its Stop', await until(() => stop() && /Qh ?9c ?3d ?7s/.test($('[aria-label="Board"]')?.value ?? ''), 10000), $('[aria-label="Board"]')?.value);
  check('no second solve was begun', (await fetch(new URL('/api/jobs', SERVER)).then((r) => r.json())).jobs.filter((work) => work.state === 'running' && !work.caller_waits).map((work) => work.id).join() === String(job));
  stop().click();
  check('and its answer is shown', await until(() => !stop() && $$('.act-btn').length > 0, 60000), text('#main').slice(0, 160));

  // A preflop hand kept by the server.
  const { session } = await post('/api/live', { stacks: [1500, 1500, 1500], big_blind: 100, small_blind: 50, ante: 100, ante_type: 'bb_blind_first', tree: { type: 'push_fold' }, engine: 'monte_carlo', iterations: 0 });
  while ((await fetch(new URL(`/api/live/${session}`, SERVER)).then((r) => r.json())).state === 'building') await sleep(100);
  await post(`/api/live/${session}/run`, { iterations: 2000000000 });
  await until(() => /1 running/.test(text('.bar-running')), 15000);
  list = await listed();
  check('a preflop hand says its players and stacks', await until(() => /Preflop solve\s*3 players, 15 bb/.test(text(line(/Preflop/))), 8000), text(list));
  click(/^Show$/, line(/Preflop/));
  check('and is shown on the Preflop page', await until(() => /preflop/.test(w.location.hash) && stop(), 15000), w.location.hash);
  stop().click();
  check('nothing runs at the end', await until(() => $('.bar-running').hidden, 30000), text('.bar-running'));
}
