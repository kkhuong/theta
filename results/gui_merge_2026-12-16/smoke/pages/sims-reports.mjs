// The Sims reports (js/simsreport.js, simsreportmodel.js) of a small solve: the FLOP card's Report (the empty flop report with its flop sets), the TURN
// card's Report (every turn card read from the solve), the RIVER card's Report (every river card), going to a card from a row; then that no report is
// saved to a file or opened from one (docs/reference/reports-parked.md). The checks of a report opened from a file (data/sims_report.json: columns,
// sorting, the rank picker, textures, the line tree) are in this file's history before that; tests/sims_report_model.mjs has the numbers.

export function before() {
  localStorage.setItem('theta.postflop.handle', 'null');
  localStorage.setItem('theta.postflop.simView', 'true');
}
export default async function (t) {
  const { $, $$, text, go, until, check, sleep } = t;
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  const rows = () => $$('.sr-cols .sr-cards');
  const server = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');

  // ---------- a small solve: the reports from the strip ----------
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c', pot: 6, stack: 20, preset: null, bets: { flop: ['50', ''], turn: ['75', ''], river: ['75', ''] }, cap: 1, oop: 'AA,KK,77,22,AKs,KQs,QJs,JTs,T9s,98s', ip: 'AA,QQ,TT,AK,KQs,JTs,76s', maxIterations: 40, threads: 2, accuracy: 3, oopPos: 'BB', ipPos: 'BTN' }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/postflop');
  await sleep(1500);
  t.click(/^Solve/);
  check('solve: the Sims screen', await until(() => $$('.sm-cell').length === 169 && $('.sm-strip .sm-cur'), 120000), text('.solve-bar .err'));
  const streetTool = (name) => $$('.sm-strip .sm-street').find((c) => text(c).startsWith(name))?.querySelector('.sm-tool');
  press(streetTool('FLOP'));
  check('FLOP Report: the flop report under the strip', await until(() => !!$('.sm-page .sr-page') && /Flop report/.test(text('.sr-title h2')), 5000) && $('.sm-body').hidden);
  check('the FLOP card is open', !!$('.sm-strip .sm-street.sm-open'));
  check('no report yet: the flop sets and Solve', /Solve 13 flops/.test(text('.sr-run')) && $$('.sr-bar .sm-seg button').length === 5, text('.sr-bar'));
  press(streetTool('FLOP'));
  check('Report again closes it', await until(() => !$('.sm-page .sr-page') && !$('.sm-body').hidden, 5000));
  const act = (re) => press($$('.sm-strip .sm-cur .sm-act').find((b) => re.test(b.textContent)));
  act(/^Check/);
  await until(() => /^BTN/.test(text('.sm-cur .sm-card-h')), 10000);
  act(/^Check/);
  check('the turn card to pick', await until(() => !$('.sm-deckpick').hidden, 10000));
  press($$('.sm-deck-c:not([disabled])').find((b) => b.textContent === '4♠'));
  check('TURN card with Report', await until(() => /^Report$/.test(text(streetTool('TURN'))), 10000), text('.sm-strip').slice(-120));
  press(streetTool('TURN'));
  check('TURN Report: every turn card', await until(() => rows().length >= 40 && /Turn report/.test(text('.sr-title h2')), 60000), text('.sr-page').slice(0, 160));
  check('turn: the flop step from the line', /Flop/.test(text('.sr-step')) && /BB Check, BTN Check/.test(text('.sr-step')), text('.sr-step'));
  check('turn: the solve\'s verdict', /Not checked|Unsettled|Target/.test(text('.sr-title')) || !$('.sr-title .pill'), text('.sr-title'));
  press(rows().find((r) => /^A♠/.test(text(r))));
  check('a row: that turn card on the Sims screen', await until(() => !$('.sm-page .sr-page') && /A♠/.test(text('.sm-strip')) && $$('.sm-cell').length === 169, 10000), text('.sm-strip').slice(-80));
  act(/^Check/);
  await until(() => /^BTN/.test(text('.sm-cur .sm-card-h')), 10000);
  act(/^Check/);
  check('the river card to pick', await until(() => !$('.sm-deckpick').hidden, 10000));
  check('RIVER card with Report', await until(() => /^Report$/.test(text(streetTool('RIVER'))), 10000));
  press(streetTool('RIVER'));
  check('RIVER Report: every river card', await until(() => rows().length >= 40 && /River report/.test(text('.sr-title h2')), 90000), text('.sr-page').slice(0, 160));
  check('river: flop and turn steps', $$('.sr-step').length === 2, $$('.sr-step').map((s) => text(s)).join(' | '));
  key('Escape');
  check('Esc closes the report', await until(() => !$('.sm-page .sr-page'), 5000));


  // ---------- reports are not saved to files ----------
  press(streetTool('FLOP'));
  check('the flop report again', await until(() => !!$('.sm-page .sr-page') && /Flop report/.test(text('.sr-title h2')), 5000));
  check('no Save Report button', !$$('.sr-page button').some((b) => /save/i.test(`${b.textContent} ${b.title}`)), $$('.sr-page button').map((b) => text(b)).join(' | '));
  const info = await fetch(`${server}api/fs/info`).then((r) => r.json());
  const file = `${info.workspace}${info.separator || '/'}sims_report_smoke.theta`;
  const parked = /Theta does not save reports to a file for now\. Export the numbers as CSV/;
  for (const [op, args] of [['postflop_report_save', { path: file, flop: { flops: [] } }], ['postflop_report_load', { path: file }]]) {
    const said = await fetch(`${server}api/${op}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(args) }).then((r) => r.text());
    check(`${op}: the parked sentence`, parked.test(said) && /file_parked/.test(said), said.slice(0, 200));
  }
  const there = await fetch(`${server}api/fs/stat?path=${encodeURIComponent(file)}`).then((r) => r.json());
  check('nothing was written', there.exists === false, JSON.stringify(there));

  function key(k) { t.key(k, {}, document.body); }
}
