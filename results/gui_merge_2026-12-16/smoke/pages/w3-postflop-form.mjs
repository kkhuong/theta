// W3: the postflop form: board shorthand (K72r, J84dcs, K72m, an impossible texture), the live caps
// (max bet, raises a street) sent as postflop_solve's caps, a river spot solved with them, and the
// file keys Ctrl+O (Open) and Ctrl+S (Save) on the page.
export function before(t) {
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50,100', 'a'] }, oop: 'AA-TT,AKs-ATs,AKo', ip: 'QQ-88,AQs-ATs,KQs', maxIterations: 200, threads: 2, accuracy: 1 }));
  localStorage.setItem('theta.postflop.handle', 'null');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep, input, key, w } = t;
  await go('#/postflop');
  await sleep(800);
  const board = $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Board');
  check('board field', board);
  const typeBoard = async (v) => { board.focus(); input(board, v); board.dispatchEvent(new w.Event('change')); await sleep(200); };
  const form = () => JSON.parse(localStorage.getItem('theta.postflop.form'));
  await typeBoard('K72r');
  check('K72r = Ks7h2d', form().board === 'Ks7h2d', form().board);
  await typeBoard('J84dcs');
  check('J84dcs = Jd8c4s', form().board === 'Jd8c4s', form().board);
  await typeBoard('K72m');
  check('K72m = Ks7s2s', form().board === 'Ks7s2s', form().board);
  await typeBoard('KK2r');
  check('KK2r rainbow', form().board === 'KsKh2d', form().board);
  await typeBoard('KKKm');
  check('impossible texture refused', /no monotone board/.test(text(board.parentElement)) && board.getAttribute('aria-invalid') === 'true', text(board.parentElement).slice(-80));
  await typeBoard('Kh7d2c5s9h');
  check('plain cards kept', form().board === 'Kh7d2c5s9h', form().board);
  // caps
  const inp = (label) => $$('.pane-l input').find((x) => x.getAttribute('aria-label') === label);
  check('caps fields', inp('Max bet (bb)') || $$('.pane-l .fld-l').some((l) => /Max bet \(bb\)/.test(l.textContent)));
  const capField = (name) => $$('.pane-l label.fld').find((l) => l.querySelector('.fld-l')?.textContent === name)?.querySelector('input');
  input(capField('Max bet (bb)'), '8');
  input(capField('Raises a street'), '1');
  check('caps saved', form().maxBet === 8 && form().maxRaises === 1, JSON.stringify({ m: form().maxBet, r: form().maxRaises }));
  // the caps reach postflop_solve: its answer says the tree was capped (no size above 8)
  const realFetch = globalThis.fetch;
  let body = null;
  globalThis.fetch = w.fetch = (url, init) => { if (/postflop_solve/.test(String(url)) && init?.body && /"caps"/.test(init.body)) body = JSON.parse(init.body); return realFetch(url, init); };
  click(/^Solve/);
  check('river solve with caps', await until(() => $$('.act-btn').length > 0, 120000), text('.solve-bar .err'));
  check('caps sent', body?.caps?.max_bet === 8 && body.caps.max_raises_per_street === 1, JSON.stringify(body?.caps));
  globalThis.fetch = w.fetch = realFetch;
  // file keys
  key('o', { ctrlKey: true }, document.body);
  check('Ctrl+O opens Open', await until(() => /Open/.test(text(dialog()?.querySelector('h2'))), 5000), text(dialog()?.querySelector('h2')));
  closeDialogs();
  await sleep(200);
  key('s', { ctrlKey: true }, document.body);
  check('Ctrl+S opens Save', await until(() => /Save/.test(text(dialog()?.querySelector('h2'))), 5000), text(dialog()?.querySelector('h2')));
  closeDialogs();
}
