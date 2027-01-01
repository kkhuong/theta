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
  await put(`work/uploads/own-${stamp}.txt`);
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
  const list = await listed();
  check('the list names it', /Postflop solve/.test(text(list)), text(list));
  click(/^Show$/, list);
  check('Show opens its page', await until(() => /postflop/.test(w.location.hash) && stop(), 8000));
  click(/^Stop$/, await listed());
  click(/^Close$/, foot());
  check('Stop ends it, and its page shows what it has', await until(() => !stop() && !/No solve yet/.test(text('#main')), 60000), text('#main').slice(0, 160));
  check('nothing runs', await until(() => $('.bar-running').hidden, 12000));
}
