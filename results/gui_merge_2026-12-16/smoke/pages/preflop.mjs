// Preflop (#/preflop): a final-table push/fold ICM solve, walk the line, lock a frequency,
// replies before/after, Backspace and Home, the quiz.
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  click('Final table', $('.presets'));
  await sleep(200);
  check('memory line', await until(() => /Memory/.test(text('.pf-mem')), 10000), text('.pf-mem'));
  click('Solve');
  const ok = await until(() => $$('.act-btn').length > 0, 90000);
  check('solve shows actions', ok, text('.solve-bar .err') || text('.center'));
  if (!ok) return;
  check('line', /to act/.test(text('.line')), text('.line'));
  check('legend', $$('.rv-act').length > 0);
  const acts = $$('.act-btn');
  acts[acts.length - 1].click();
  await sleep(1500);
  check('fold walks on', $$('.line .ln-step').length >= 2, text('.line'));
  click('Set a frequency');
  await sleep(300);
  const dlg = dialog();
  check('lock dialog', dlg);
  if (dlg) {
    dlg.querySelector('input[type=number]').value = '20';
    click(/^Lock/, dlg.querySelector('footer') || dlg);
    check('lock solves again', await until(() => /lock/.test(text('.pane-r .tbl thead')), 60000), text('.pane-r').slice(0, 120));
  }
  key('Backspace', {}, document.body);
  await sleep(1200);
  key('Home', {}, document.body);
  await sleep(1200);
  check('home key', $$('.line .ln-step').length === 2, text('.line'));
  key('q', {}, document.body);
  await sleep(500);
  check('quiz opens', /Quiz/.test(text(dialog())), text(dialog()).slice(0, 60));
  closeDialogs();
}
