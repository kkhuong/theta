// The 3-way page (#/multiway, js/multiway.js): a turn solved from the form, walked to a river card on the Sims screen, saved,
// opened again from the file; a nodelock.
const SMALL = { anteType: 'none', board: 'Kh7d2c5s', pot: 9, players: [{ pos: 'BB', stack: 20, range: 'AA,KQs,QJs,76s,99', put: '' }, { pos: 'CO', stack: 25, range: 'KK,AKs,JTs,A5s', put: '' }, { pos: 'BTN', stack: 30, range: '77,AQs,T9s,KJs', put: '' }],
  bets: { flop: ['33', ''], turn: ['66', ''], river: ['66', ''] }, cap: 1, iterations: 60, bunching: 'auto', folded: null, posGuess: true };
export async function before() { localStorage.setItem('theta.multiway.form', JSON.stringify(SMALL)); }
export default async function (t) {
  const $ = (s) => document.querySelector(s);
  const btn = (text, root = document) => [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === text);
  location.hash = '#/multiway';
  await t.until(() => $('.mw-player'), 8000);
  t.check('three players, in the order they act', [...document.querySelectorAll('.mw-player select')].map((s) => s.value).join() === 'BB,CO,BTN');
  btn('Solve') ? btn('Solve').click() : $('.solve-bar .btn.primary').click();
  await t.until(() => $('dialog'), 5000);
  t.check('asks who folded, for three seats', document.querySelectorAll('dialog select').length === 4 && /U8 U7 LJ HJ SB/.test($('dialog').textContent), $('dialog')?.textContent);
  btn('Solve with these folds').click();
  await t.until(() => $('.sm-strip') || !$('.solve-bar .err').hidden, 60000);
  t.check('solved', !!$('.sm-strip'), $('.solve-bar .err')?.textContent);
  const strip = () => $('.sm-strip').textContent;
  const cur = () => $('.sm-seat.cur, .sm-cur')?.textContent || strip();
  for (let i = 0; i < 3; i++) { const n = strip().length; document.dispatchEvent(new KeyboardEvent('keydown', { key: '2', bubbles: true })); await t.until(() => strip().length !== n, 5000); await t.sleep(200); }
  await t.until(() => !$('.sm-deckpick').hidden, 5000);
  t.check('after three checks a river card is picked', !$('.sm-deckpick').hidden && /RIVER/.test(strip()), strip());
  const card = [...$('.sm-deckpick').querySelectorAll('button')].find((b) => /A.?♥|Ah/.test(b.textContent + (b.title || '') + (b.getAttribute('aria-label') || '')) && !b.disabled);
  card?.click();
  await t.until(() => $('.sm-deckpick').hidden && $('.sm-handtbl'), 8000);
  t.check('the river after Ah: BB acts', $('.sm-deckpick').hidden && /BB/.test(cur()), strip());

  // Save, then open the file: the same spot and the same first decision.
  btn('Change').click();
  btn('Save…').click();
  await t.until(() => $('dialog'), 5000);
  btn('Save', $('dialog')).click();
  await t.until(() => (store('theta.files.recent') || store('theta.app.recent') || []).some((x) => x.kind === 'multiway'), 8000);
  const saved = (store('theta.files.recent') || store('theta.app.recent') || []).find((x) => x.kind === 'multiway')?.path;
  t.check('saved into a folder that was not there', /3way-Kh7d2c5s\.theta$/.test(saved || ''), saved);
  localStorage.setItem('theta.app.pendingOpen', JSON.stringify({ path: saved, kind: 'multiway', as: 'multiway' }));
  location.hash = '#/tools';
  await t.sleep(400);
  localStorage.setItem('theta.multiway.form', 'null');
  location.hash = '#/multiway';
  await t.until(() => $('.sm-strip'), 10000);
  const form = store('theta.multiway.form');
  t.check('opened: the form is the file\'s', form.board === 'Kh7d2c5s' && form.players.map((p) => `${p.pos}${p.stack}`).join() === 'BB20,CO25,BTN30' && !form.posGuess && form.bunching === 'auto', JSON.stringify(form).slice(0, 300));

  // A nodelock from the decision on screen: the spot is solved again with it.
  btn('Nodelock').click();
  await t.until(() => $('dialog'), 5000);
  // A typing error in one of the ranges: it is named, and the dialog keeps every range.
  const boxes = [...$('dialog').querySelectorAll('input.mono')];
  const ranges = boxes.map((x) => x.value);
  boxes[0].value = `${ranges[0]},foo`;
  btn('Nodelock and solve').click();
  await t.until(() => $('dialog .dlg-err') && !$('dialog .dlg-err').hidden, 5000);
  t.check('a range with a typing error: named, and nothing typed is lost', /foo/.test($('dialog .dlg-err')?.textContent || '') && [...$('dialog').querySelectorAll('input.mono')].map((x) => x.value).join('|') === [`${ranges[0]},foo`, ...ranges.slice(1)].join('|'), $('dialog .dlg-err')?.textContent);
  boxes[0].value = ranges[0];
  btn('Nodelock and solve').click();
  await t.until(() => store('theta.multiway.last')?.args?.locks?.length, 60000);
  const l = store('theta.multiway.last').args.locks[0];
  t.check('the nodelock is part of the solve', l.player === 'BB' && l.line === '' && Object.keys(l.strategy).length > 0, JSON.stringify(l).slice(0, 200));

  // A file another window shows too stays when this one solves on; one that nobody else shows goes.
  const there = async (file) => (await fetch(`${t.SERVER}api/fs/stat?path=${encodeURIComponent(file)}`).then((r) => r.json())).exists;
  const again = async (other) => {
    const last = store('theta.multiway.last');
    const all = store('theta.holders') || {};
    if (other) localStorage.setItem('theta.holders', JSON.stringify({ ...all, [`file:${last.file}`]: [...(all[`file:${last.file}`] || []), other] }));
    location.hash = '#/tools';
    await t.sleep(300);
    location.hash = '#/multiway';
    await t.until(() => /Solved:/.test($('.acc-line')?.textContent || ''), 10000);
    document.querySelector('.solve-bar .btn.primary').click();
    await t.until(() => store('theta.multiway.last')?.file !== last.file, 60000);
    await t.sleep(300);
    return there(last.file);
  };
  t.check('another window\'s file stays', await again('another'));
  t.check('one\'s own work file goes with the next solve', !(await again()));
}
const store = (k) => JSON.parse(localStorage.getItem(k) || 'null');
