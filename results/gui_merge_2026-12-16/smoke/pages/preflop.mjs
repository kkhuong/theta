// Preflop (#/preflop): a final-table push/fold ICM solve, walk the line, lock a frequency,
// replies before/after, Backspace and Home, the quiz.
export function before() {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep } = t;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  click('Final table', $('.presets'));
  await sleep(200);
  // (No preset says an ante, and the form takes none for granted.)
  click('Solve');
  check('the ante is asked', await until(() => /Nobody is said to post the ante/.test(text('.solve-bar')), 5000), text('.solve-bar').slice(0, 200));
  click('BB ante', $('.pane-l .seg[aria-label="Ante"]'));
  await sleep(200);
  t.input($$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Ante'), '1');
  check('memory line', await until(() => /Memory/.test(text('.pf-mem')), 10000), text('.pf-mem'));
  // BB ante order (2026-12-16): a BB ante is posted blind first by default, ante first one click away.
  const order = $('.pane-l .seg[aria-label="Big blind ante order"]');
  const pressed = (seg) => [...(seg?.querySelectorAll('button') || [])].find((b) => b.getAttribute('aria-checked') === 'true')?.textContent;
  check('BB ante order defaults to blind first', pressed(order) === 'Blind first' && /after the blind/.test(text('.pane-l')), `${pressed(order)} | ${text('.pane-l').match(/Big blind ante:[^.]*/)?.[0]}`);
  check('ante first is an option', [...(order?.querySelectorAll('button') || [])].some((b) => b.textContent === 'Ante first'));
  const bodies = [];
  const fetch0 = globalThis.fetch;
  globalThis.fetch = t.w.fetch = (u, init) => { if (init?.body) bodies.push(String(init.body)); return fetch0(u, init); };
  click('Solve');
  const ok = await until(() => $$('.act-btn').length > 0, 90000);
  check('solve shows actions', ok, text('.solve-bar .err') || text('.center'));
  const solveBody = bodies.find((b) => /"stacks"/.test(b) && /"ante_type"/.test(b)) || '';
  check('the request posts the blind first', /"ante_type":"bb_blind_first"/.test(solveBody), solveBody.match(/"ante_type":"[a-z_]+"/)?.[0] || bodies.length);
  if (!ok) return;
  check('line', /to act/.test(text('.line')), text('.line'));
  check('legend', $$('.rv-act').length > 0);
  const acts = $$('.act-btn');
  acts[acts.length - 1].click();
  await sleep(1500);
  check('fold walks on', $$('.line .ln-step').length >= 2, text('.line'));
  click('Frequency lock…');
  await sleep(300);
  const dlg = dialog();
  check('lock dialog', dlg);
  if (dlg) {
    dlg.querySelector('input.num-in').value = '20';
    click(/^Lock/, dlg.querySelector('footer') || dlg);
    check('lock solves again', await until(() => /lock/.test(text('.pane-r .tbl thead')), 120000), text('.pane-r').slice(0, 120));
  }
  // What the server refuses is said, and is not listed as set.
  {
    const listed = () => $$('.pane-r ul li').filter((row) => /Frequency lock set/.test(row.textContent)).length;
    const before = listed();
    click('Frequency lock…');
    await sleep(300);
    const inputs = [...(dialog()?.querySelectorAll('input.num-in') || [])];
    for (const field of inputs) t.input(field, '60');
    click(/^Lock$/, dialog()?.querySelector('footer'));
    const said = await until(() => $$('.toast, [role=alert], [role=status]').some((x) => /between 0|0% and 100%|adding up|frequency/i.test(x.textContent) && !/lock set/.test(x.textContent)), 60000);
    check('a refused lock is said', said && inputs.length === 2, $$('.toast').map((x) => x.textContent).join(' | '));
    check('and not listed as set', listed() === before, `${before} before, ${listed()} after`);
    // Every box empty takes the nodelock away, and its line in the list.
    click('Frequency lock…');
    await sleep(300);
    click(/^Lock$/, dialog()?.querySelector('footer'));
    check('a removed lock leaves the list', before > 0 && await until(() => $$('.pane-r ul li').filter((row) => /Frequency lock/.test(row.textContent)).length === 0, 120000), text('.pane-r').slice(0, 300));
  }
  key('Backspace', {}, document.body);
  await sleep(1200);
  key('Home', {}, document.body);
  await sleep(1200);
  check('home key', $$('.line .ln-step').length === 2, text('.line'));
  key('q', {}, document.body);
  await sleep(500);
  check('quiz opens', /Quiz/.test(text(dialog())), text(dialog()).slice(0, 60));
  // The server judges the choice.
  dialog()?.querySelector('.tr-acts .act-btn')?.click();
  check('quiz verdict', await until(() => dialog()?.querySelector('.tr-verdict'), 10000), text(dialog()).slice(0, 160));
  closeDialogs();
}
