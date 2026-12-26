// The flop report dialog (the report page's Settings…): a quick report on 13 flops, group by hand class; the report
// page shows it when it finishes; Turn cards on a turn spot.
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ bunching: 'none', board: 'Kh7d2c', pot: 10, stack: 12, preset: 'simple', bets: { flop: ['50', ''], turn: ['', ''], river: ['', ''] }, cap: 1, oop: 'AA-TT,AK,AQ,KQs', ip: 'AA-99,AK,AQs,KQs,QJs', maxIterations: 60, threads: 2, accuracy: 3 }));
  localStorage.setItem('theta.report.settings', JSON.stringify({ flops: 'quick', sizes: 'spot', accuracy: 3, iterations: 40 }));
  localStorage.setItem('theta.postflop.handle', 'null');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep } = t;
  await go('#/postflop');
  await sleep(500);
  click('Flop report');
  await sleep(500);
  // The report page (simsreport.js); its Settings… is the report dialog.
  check('the report page', /Flop report/.test(text('.sr-title h2')) && /Solve 13 flops/.test(text('.sr-run')), text('.sr-page').slice(0, 120));
  click('Settings…');
  await sleep(300);
  const runBtn = () => $$('dialog button').find((b) => /Run report|Add to queue/.test(b.textContent));
  check('report dialog', runBtn());
  runBtn()?.click();
  check('report done', await until(() => /By texture/.test(text('dialog .rp-results')) && runBtn()?.textContent === 'Run report', 300000), text('dialog .rp-results').slice(0, 100));
  check('report EQR columns', /OOP EQR/.test(text('dialog .rp-results')) && /IP EQR/.test(text('dialog .rp-results')));
  check('report EQR values', $$('dialog .rp-tbl tbody tr').some((tr) => /\d%/.test(tr.children[4]?.textContent || '')));
  $$('dialog .seg button').find((b) => b.textContent === 'By hand class')?.click();
  await sleep(300);
  check('by hand class', $$('dialog .rp-tbl').length > 0);
  closeDialogs();
  check('the report page shows the finished report', await until(() => $$('.sr-cols .sr-cards').length === 13, 5000), text('.sr-page').slice(0, 160));

  localStorage.setItem('theta.postflop.form', JSON.stringify({ bunching: 'none', board: '9h8h4c', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', ''], turn: ['75', ''], river: ['75', ''] }, cap: 1, oop: 'AA,KK,99,88,44,AhKh,QhJh,T7s,65s', ip: 'AA,QQ,TT,AK,JTs,76s', maxIterations: 30, threads: 2, accuracy: 5 }));
  await go('#/');
  await go('#/postflop');
  await sleep(500);
  click(/^Solve/);
  check('turn spot solve', await until(() => $$('.act-btn').length > 0, 120000));
  $$('.act-btn')[0]?.click();
  await until(() => /IP/.test(text('.line .current')), 20000);
  $$('.act-btn')[0]?.click();
  check('turn card after the flop', await until(() => t.button('Turn cards…'), 30000), text('.line'));
  click('Turn cards…');
  check('turn cards groups', await until(() => $$('dialog .rp-tbl tbody tr').length > 0, 60000));
  closeDialogs();
}
