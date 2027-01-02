// W4: the Tools page: tabs and the address; ICM (payouts, typical curve, use my tournament spot,
// satellite, bubble grid switch, folding into a seat); bubble factors (KO / PKO, multi-table ICM,
// copies, export to a file, from a saved hand); equity (two and three ranges, outcomes, grid, copy
// report, saved / edit); API console (filter, run, ⌘↵, bad JSON).
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 4, stacks: [10, 25, 18, 30], model: 'icm', payouts: '50, 30, 20', left: 6, avgStack: 20 }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, input, clipboard, w } = t;
  await go('#/tools?tool=icm');
  check('tools page', await until(() => /Tools/.test(text('h1')), 5000));
  // ---- ICM
  check('icm equities', await until(() => /ICM equity/.test(text('.tl-out')), 20000), text('.tl-out').slice(0, 120));
  check('bubble grid at the table', $$('.heat-tbl td.heat-c').length > 0);
  click('Risk premiums', $('.tl-out'));
  await sleep(200);
  check('risk premiums shown', /%/.test(text('.heat-tbl tbody')), text('.heat-tbl tbody').slice(0, 60));
  check('folding into a seat', /Busts/.test(text('.tl-out')));
  const pick = (label) => $$('.tl-out select').find((x) => x.closest('label')?.textContent.includes(label));
  const bustTable = () => $$('.tl-out table').pop();
  input(pick('You are'), '1');
  await sleep(200);
  check('folding: hero changes', /BTN|SB|BB|CO|HJ/.test(text('.tl-out')));
  // Three players with 10bb, 50/30/20: one busts and somebody has the chips (by hand: 33.33 now, 36.67 then, 43.33 with the chips).
  input($('.tl-form select'), '3');
  for (let i = 0; i < 3; i++) input($$('.tl-form .seats input')[i], '10');
  input($('.tl-form textarea'), '50, 30, 20');
  click('Calculate', $('.tl-form'));
  const gains = (rows, want) => until(() => { const found = [...bustTable().querySelectorAll('tbody tr')]; return found.length === rows && found.every((x) => text(x).endsWith(want)); }, 10000);
  check('folding: the chips go to one other player', await gains(2, '+3.33'), text(bustTable()));
  input(pick('You are'), '0');
  const winners = () => [...bustTable().querySelectorAll('tbody tr')].map((x) => `${text(x.cells[0])} to ${text(x.cells[2])}`).join();
  check('folding: who has the chips is said', await until(() => winners() === 'SB to BB,BB to SB', 5000), winners());
  input(pick('Their chips go to'), 'player');
  check('folding: you have the chips', await gains(2, '+10.00'), text(bustTable()));
  input(pick('Their chips go to'), 'others');
  check('folding: shared by the others', await gains(2, '+3.33'), text(bustTable()));
  input(pick('Their chips go to'), '2');
  check('folding: a player of your choice', await gains(1, '+3.33'), text(bustTable()));
  input(pick('Their chips go to'), 'biggest');
  click('Typical curve…');
  await sleep(200);
  let d = dialog();
  check('typical dialog', d);
  if (d) { input(d.querySelectorAll('input')[0], '4'); input(d.querySelectorAll('input')[1], '1000'); click('Fill', d.querySelector('footer')); }
  await sleep(200);
  check('typical curve fills payouts', /,/.test($('.tl-form textarea')?.value || ''), $('.tl-form textarea')?.value);
  click('Use my tournament spot');
  await sleep(300);
  check('use my spot: 4 seats', $$('.tl-form .seats input').length === 4, $$('.tl-form .seats input').length);
  key('Enter', { metaKey: true }, document.body);
  check('cmd-enter calculates with the field', await until(() => /Field 1/.test(text('.tl-out')), 20000), text('.tl-out').slice(0, 100));
  click('Satellite seats');
  await sleep(200);
  input($$('.tl-form input.num-in').find((x) => x.closest('label')?.textContent.includes('Seats awarded')), '3');
  click('Calculate', $('.tl-form'));
  check('satellite seat chances', await until(() => /Seat chance/.test(text('.tl-out')), 20000), text('.tl-out').slice(0, 100));
  click('Payout list');
  await sleep(200);
  click('Pick a structure…');
  check('structure picker', await until(() => dialog() && /Pick a structure/.test(text(dialog())), 10000));
  d = dialog();
  if (d) {
    const f = d.querySelector('input[type=search]');
    input(f, '50/30/20');
    await sleep(200);
    check('picker filters', d.querySelectorAll('[role=option]').length >= 1, d.querySelectorAll('[role=option]').length);
    click('Use this structure', d.querySelector('footer'));
    await sleep(300);
    check('structure fills payouts', /50, 30, 20/.test($('.tl-form textarea')?.value || ''), $('.tl-form textarea')?.value);
  }

  // ---- Bubble factors
  click('Bubble factors', $('.tl-top'));
  check('bubble grid', await until(() => $$('.heat-tbl td.heat-c').length > 0, 20000));
  const sel = $$('.tl-form select').find((s) => [...s.options].some((o) => o.value === 'pko'));
  input(sel, 'ko');
  await sleep(200);
  check('ko field', /Bounty per player/.test(text('.tl-form')));
  input(sel, 'pko');
  await sleep(200);
  const bInput = $$('.tl-form input[type=text]').find((x) => x.closest('label')?.textContent.includes('Bounty on each'));
  if (bInput) input(bInput, '10, 10, 10, 10');
  click('Multi-table ICM');
  await sleep(200);
  const other = $$('.tl-form textarea')[0];
  if (other) input(other, '2000, 3500');
  click('Calculate', $('.tl-form'));
  check('pko + mtt icm grid', await until(() => $$('.heat-tbl td.heat-c').length > 0, 10000), text('.tl-form .err'));
  click('Copy BF as CSV');
  check('copy bf csv', await until(() => /PLAYER/.test(clipboard.text), 5000), clipboard.text.slice(0, 40));
  click('Copy as JSON');
  check('copy json', await until(() => clipboard.text.startsWith('{') || clipboard.text.startsWith('['), 5000), clipboard.text.slice(0, 40));
  click('Export…');
  await sleep(200);
  d = dialog();
  if (d) { input(d.querySelector('input'), 'smoke-bf.csv'); click('Export', d.querySelector('footer')); }
  check('export to a file', await until(() => /Exported/.test(text('.toasts')), 5000), text('.toasts'));
  click('From a saved hand…');
  await sleep(200);
  d = dialog();
  if (d) { input(d.querySelector('input'), 'nope/missing.hrcz'); click('Use', d.querySelector('footer')); }
  check('saved hand path error shown', await until(() => $('.tl-form .err') && !$('.tl-form .err').hidden, 10000), text('.tl-form .err'));
  click('Type them instead');
  await sleep(200);

  // ---- Equity
  click('Equity', $('.tl-top'));
  check('equity two-way', await until(() => /Hero equity/.test(text('.tl-eq')) && /Win/.test(text('.tl-eq')), 20000), text('.tl-eq').slice(0, 100));
  check('equity by hand grid', $$('.hg .hg-c:not(.off)').length > 0);
  click('Copy report');
  check('copy report', await until(() => /Range equity/.test(clipboard.text), 5000));
  const three = $$('label.check').find((l) => /Three players/.test(l.textContent))?.querySelector('input');
  three.checked = true; three.dispatchEvent(new w.Event('change'));
  check('three-way outcomes', await until(() => /Third equity/.test(text('.tl-eq')) && /Outcome/.test(text('.tl-eq')), 120000), text('.tl-eq').slice(0, 100));
  three.checked = false; three.dispatchEvent(new w.Event('change'));
  const ta = $$('.tl-rp textarea')[1];
  input(ta, 'AA, KK, AAA');
  check('a range with something unread is refused by name', await until(() => $$('.tl-rp .err').some((x) => /AAA/.test(text(x))), 5000), $$('.tl-rp').map((x) => text(x).slice(0, 200)).join(' | '));
  click('Edit…', $$('.tl-rp')[0]);
  check('edit opens the range editor', await until(() => dialog() && /Hero/.test(text(dialog().querySelector('h2'))), 5000));
  closeDialogs();
  await sleep(200);

  // ---- API console
  click('API console', $('.tl-top'));
  check('operations listed', await until(() => $$('.tl-ops option').length > 50, 10000), $$('.tl-ops option').length);
  const search = $('.tl-opsbox input');
  input(search, 'icm');
  await sleep(100);
  const opSel = $('.tl-ops');
  input(opSel, 'icm');
  await sleep(100);
  const args = $$('textarea').find((x) => x.getAttribute('aria-label') === 'Arguments (JSON)');
  input(args, '{"stacks":[5000,3000,2000],"payouts":[50,30,20]}');
  args.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true }));
  check('console runs', await until(() => /equities/.test(text('.tl-json')), 10000), text('.tl-out').slice(0, 80));
  input(args, '{oops');
  click('Run');
  await sleep(200);
  check('bad json message', /not valid JSON/.test(text('.tl-right .err')), text('.tl-right .err'));

  // ---- bubbleDialog (the Hand menu's): a hand's nash arguments
  const { bubbleDialog } = await import(new URL('app/js/bubble.js', `file://${t.WEB}`).href);
  const p = bubbleDialog({ args: { stacks: [1500, 3000, 2500, 2000], big_blind: 100, small_blind: 50, equity: { model: 'icm', payouts: [50, 30, 20] } } });
  check('bubble dialog grid', await until(() => dialog() && dialog().querySelectorAll('.heat-tbl td.heat-c').length === 12, 10000));
  click('Close', dialog().querySelector('footer'));
  check('bubble dialog closes', await Promise.race([p.then(() => true), new Promise((r) => setTimeout(() => r(false), 3000))]));
}
