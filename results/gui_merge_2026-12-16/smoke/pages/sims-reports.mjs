// The Sims reports (js/simsreport.js, simsreportmodel.js): a report file (theta's six-flop report with Th9h6c
// unsettled, the K72 turn and river reports: data/sims_report.json) opened on its own page: the columns by suits,
// the Unsettled badges, EV / EQ / EQR, sorting by board, value and action, the rank picker, Pairing, Textures, the line
// tree (BB's check to BTN's decision, BTN's b20 to the turn report, b55 to the river report, the steps back), Close;
// then a small solve: the FLOP card's Report (the empty flop report with its flop sets), the TURN card's Report (every
// turn card read from the solve), the RIVER card's Report (every river card), going to a card from a row.
import fs from 'node:fs';
import path from 'node:path';

export function before() {
  localStorage.setItem('theta.postflop.handle', 'null');
  localStorage.setItem('theta.postflop.simView', 'true');
}
export default async function (t) {
  const { $, $$, text, go, until, check, sleep, ROOT: root } = t;
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  const pick = (sel, value) => { sel.value = value; sel.dispatchEvent(new t.w.Event('change', { bubbles: true })); };
  const rows = () => $$('.sr-cols .sr-cards');
  const cols = () => $$('.sr-col-h').map((c) => text(c));
  const grp = () => $$('.sr-tbl tbody tr').map((r) => text(r.firstChild));
  const server = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');

  // ---------- a small solve: the reports from the strip ----------
  localStorage.setItem('theta.postflop.form', JSON.stringify({ bunching: 'none', board: 'Kh7d2c', pot: 6, stack: 20, preset: null, bets: { flop: ['50', ''], turn: ['75', ''], river: ['75', ''] }, cap: 1, oop: 'AA,KK,77,22,AKs,KQs,QJs,JTs,T9s,98s', ip: 'AA,QQ,TT,AK,KQs,JTs,76s', maxIterations: 40, threads: 2, accuracy: 3, oopPos: 'BB', ipPos: 'BTN' }));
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


  // ---------- a report file ----------
  const doc = JSON.parse(fs.readFileSync(path.join(root, 'results/gui_merge_2026-12-16/smoke/data/sims_report.json'), 'utf8'));
  const info = await fetch(`${server}api/fs/info`).then((r) => r.json());
  const file = `${info.workspace}${info.separator || '/'}sims_report_smoke.theta`;
  const saved = await fetch(`${server}api/postflop_report_save`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ...doc, path: file, overwrite: true }) }).then((r) => r.json());
  check('the report file is saved', saved.result?.turn_reports === 1 && saved.result?.river_reports === 1, JSON.stringify(saved).slice(0, 200));
  localStorage.setItem('theta.app.pendingOpen', JSON.stringify({ path: file, kind: 'postflop', as: 'report' }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/');
  await go('#/postflop');
  check('the file opens the flop report page', await until(() => rows().length === 6, 15000), text('.sr-page').slice(0, 200));
  check('on its own page (the file\'s flops are not the solved one)', !$('.sr-host').hidden && $('.study').hidden && $('.sm-host:not(.sr-host)').hidden);
  check('title, 1 unsettled, BB first', /Flop report/.test(text('.sr-title h2')) && /1 unsettled/.test(text('.sr-title')) && /BB first to act/.test(text('.sr-sub')), text('.sr-title'));
  check('units with no space', /37\.7bb/.test(text('.sr-sub')) && /6 flops/.test(text('.sr-sub')), text('.sr-sub'));
  check('columns by suits', /Rainbow flops \(4\)/.test(cols()[0]) && /Two-tone flops \(1\)/.test(cols()[1]) && /Monotone flops \(1\)/.test(cols()[2]), cols().join(' | '));
  check('Th9h6c carries the unsettled mark', /10♥9♥6♣!/.test(text($$('.sr-col')[1])) && $$('.sr-col')[1].querySelectorAll('.sr-warnv').length === 2, text($$('.sr-col')[1]));
  check('chips most aggressive first', $$('.sr-col')[0].querySelectorAll('.sr-chip').length === 3 && /^All-in/.test(text($$('.sr-col')[0].querySelector('.sr-chip'))), text($$('.sr-col')[0].querySelector('.sr-chips')));
  const vals = () => [...$$('.sr-col')[0].querySelectorAll('.sr-num')].slice(1).map((e) => text(e));
  check('EV in bb', vals().every((x) => /^−?\d+\.\d\dbb$/.test(x)), vals().join(' '));
  press($$('.sr-head-r .sm-seg button').find((b) => b.textContent === 'EQ'));
  check('EQ in %', vals().every((x) => /^\d+\.\d%$/.test(x)), vals().join(' '));
  press($$('.sr-head-r .sm-seg button').find((b) => b.textContent === 'EV'));
  const firstFlop = () => text($$('.sr-col')[0].querySelector('.sr-cards'));
  check('sorted by board: A-high first', /^A♥/.test(firstFlop()), firstFlop());
  press($$('.sr-col')[0].querySelector('.sr-sort.sr-num'));
  check('sorted by EV: 6d5c4h first (BB 3.02bb)', /^6♦/.test(firstFlop()), firstFlop());
  press($$('.sr-col')[0].querySelector('.sr-sort.sr-num'));
  check('EV the other way: A-high last first', /^A♥/.test(firstFlop()), firstFlop());
  press([...$$('.sr-col')[0].querySelectorAll('.sr-chip')].find((b) => b.textContent === 'Check'));
  check('sorted by Check: Ah9d4c first', /^A♥/.test(firstFlop()), firstFlop());
  pick($$('.sr-slot')[0], 'Q');
  check('rank picker: Q', rows().length === 2, rows().map((r) => text(r)).join(' '));
  pick($$('.sr-slot')[1], 'Q');
  check('rank picker: Q Q', rows().length === 1, rows().map((r) => text(r)).join(' '));
  pick($$('.sr-slot')[0], ''); pick($$('.sr-slot')[1], '');
  pick($$('.sr-sel select')[1], 'connected');
  check('Connectivity: connected', rows().length === 2, rows().map((r) => text(r)).join(' '));
  pick($$('.sr-sel select')[1], 'all');
  pick($$('.sr-sel select')[0], 'paired');
  check('Pairing: paired', rows().length === 1, rows().map((r) => text(r)).join(' '));
  pick($$('.sr-sel select')[0], 'all');
  press($$('.sr-tabs button')[1]);
  check('Textures: the groups', grp()[0].startsWith('All flops') && grp().includes('Paired') && grp().includes('Connected!') && grp().includes('Monotone'), grp().join(' | '));
  check('Textures: BB and BTN EV / EQ / EQR', /BB/.test(text('.sr-th1')) && /BTN/.test(text('.sr-th1')) && $$('.sr-tbl thead tr')[1].querySelectorAll('th').length === 3 + 3 + 6, text('.sr-tbl thead'));
  check('Textures: the average with the unsettled flop is flagged', $$('.sr-tbl tbody tr')[0].querySelectorAll('.sr-warnv').length === 6);
  press($$('.sr-tabs button')[0]);
  // The tree: BB's check -> BTN's decision; BTN's b20 -> the turn report the file keeps.
  press($$('.sr-act').find((b) => /^Check/.test(b.textContent)));
  check('the tree: BTN after the check', $$('.sr-node').length === 2 && /BTN after BB checks/.test(text('.sr-sub')) && $$('.sr-col')[0].querySelectorAll('.sr-chip').length === 5, text('.sr-sub'));
  press($$('.sr-act').find((b) => /^b20/.test(b.textContent)));
  check('b20: the turn report', await until(() => /Turn report/.test(text('.sr-title h2')), 5000), text('.sr-title'));
  check('turn: 49 cards in groups', new Set(rows().map((r) => text(r))).size === 49 && /Overcards \(4\)/.test(cols()[0]) && /Blanks \(36\)/.test(cols().slice(-1)[0]), cols().join(' | '));
  check('turn: the flop as a step', /Flop/.test(text('.sr-step')) && /BB Check · BTN b20 · BB Call/.test(text('.sr-step')), text('.sr-step'));
  check('turn: Not checked (solved without the settle check)', /Not checked/.test(text('.sr-title')));
  pick($$('.sr-slot')[0], 'A');
  check('turn: one rank slot', $$('.sr-slot').length === 1 && rows().length === 4);
  pick($$('.sr-slot')[0], '');
  press($$('.sr-tabs button')[1]);
  check('turn: Groups', grp().join('|') === 'All cards|Overcards|Pairs the top card|Pairs a lower card|Blanks', grp().join('|'));
  press($$('.sr-tabs button')[0]);
  press($$('.sr-act').find((b) => /^Check/.test(b.textContent)));
  press($$('.sr-act').find((b) => /^b55/.test(b.textContent)));
  check('b55: the river report: 48 cards', await until(() => /River report/.test(text('.sr-title h2')), 5000) && new Set(rows().map((r) => text(r))).size === 48, text('.sr-title'));
  check('river: flop and turn steps', $$('.sr-step').length === 2 && /Turn/.test(text($$('.sr-step')[1])) && /BB Check · BTN b55 · BB Call/.test(text($$('.sr-step')[1])), $$('.sr-step').map((s) => text(s)).join(' | '));
  check('river: straight cards', cols().some((c) => /Straight cards/.test(c)), cols().join(' | '));
  press($$('.sr-step')[1]);
  check('the turn step: back to the turn report, BTN', await until(() => /Turn report/.test(text('.sr-title h2')) && /BTN after BB checks/.test(text('.sr-sub')), 5000), text('.sr-title'));
  press($$('.sr-step')[0]);
  check('the flop step: back to the flop report', await until(() => /Flop report/.test(text('.sr-title h2')), 5000));
  press($('.sr-close'));
  check('Close: the setup', await until(() => $('.sr-host').hidden && !$('.study').hidden, 5000));

  function key(k) { t.key(k, {}, document.body); }
}
