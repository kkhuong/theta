// Postflop (#/postflop): a river spot: solve, walk, Home, lock as is with before/after; a turn
// spot: chance node, deck, ← →, Backspace.
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 200, threads: 2, accuracy: 0.5 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  // The full browser (the Sims screen has its own page, sims.mjs).
  localStorage.setItem('theta.postflop.simView', 'false');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, key, sleep } = t;
  await go('#/postflop');
  await sleep(1500);
  check('memory shown', await until(() => /Tree ≈/.test(text('.solve-bar')), 20000), text('.solve-bar').slice(0, 80));
  click(/^Solve/);
  const ok = await until(() => $$('.act-btn').length > 0, 90000);
  check('river solve', ok, text('.solve-bar .err'));
  if (!ok) return;
  check('combo table', $$('.tbl tbody tr').length > 0);
  // EV / EQ / EQR (postflop_node's values, class_values, eqr): the combo table, the ranges, the hand panel, the grid.
  const comboTbl = $$('.center .tbl').find((tb) => [...tb.querySelectorAll('thead th')].some((x) => x.textContent === 'Weight'));
  const heads = comboTbl ? [...comboTbl.querySelectorAll('thead th')].map((x) => x.textContent) : [];
  check('combo table EQ / EV / EQR', ['EQ', 'EV', 'EQR'].every((x) => heads.includes(x)), heads.join(' '));
  check('combo table EQR numbers', [...(comboTbl?.querySelectorAll('tbody tr') || [])].some((tr) => /\d%$/.test(tr.children[heads.indexOf('EQR')]?.textContent || '')));
  const rangeLines = () => $$('.pane-r .ranges-row p').map((p) => p.textContent);
  check('ranges EV · EQ · EQR', rangeLines().filter((x) => /EV .*, EQ .*%, EQR \d/.test(x)).length === 2, rangeLines().join(' | '));
  // From the grid's first cell (AA) two steps down the diagonal: QQ, in both ranges.
  for (const k of ['ArrowDown', 'ArrowRight', 'ArrowDown', 'ArrowRight', 'Enter']) key(k, {}, $('.center .rv-canvas'));
  await sleep(300);
  check('hand panel EQ and EQR', /EQ \d.*EQR/.test(text('.pane-r .hd-eq')), text('.pane-r .rv-detail').slice(0, 160));
  check('hand panel: the other player', /^(IP|BTN) QQ\s*EV [+−]?\d.*EQ \d.*EQR \d/.test(text('.pane-r .hd-eq.opp')), text('.pane-r .hd-eq.opp'));
  const disp = $('.center .rv-display');
  check('EQR display', [...(disp?.options || [])].some((o) => o.value === 'eqr'));
  if (disp) { disp.value = 'eqr'; disp.dispatchEvent(new t.w.Event('change')); disp.value = 'strategy'; disp.dispatchEvent(new t.w.Event('change')); }
  check('help topic link', $$('.pane-r a.help-q').some((a) => /topic=eqr/.test(a.getAttribute('href'))));
  $$('.act-btn')[0].click();
  await sleep(1500);
  check('walk', /›/.test(text('.line')), text('.line'));
  key('Home', {}, document.body);
  await sleep(1200);
  click('Nodelock as is');
  check('lock before/after', await until(() => /Before/.test(text('.pane-r')), 60000), text('.pane-r').slice(0, 100));

  // A turn spot: the chance node and the deck.
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s', pot: 10, stack: 20, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2, oop: 'AA-99,AKs-ATs', ip: 'QQ-88,AQs-ATs', maxIterations: 100, threads: 2, accuracy: 1 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/');
  await go('#/postflop');
  await sleep(800);
  click(/^Solve/);
  check('turn solve', await until(() => $$('.act-btn').length > 0 && /Kh7d2c5s/.test(text('.center').replace(/\s/g, '')) || $$('.act-btn').length > 0, 90000));
  const checkBtn = () => $$('.act-btn').find((b) => b.textContent.startsWith('Check'));
  checkBtn()?.click();
  await until(() => /IP/.test(text('.line .current')), 10000);
  checkBtn()?.click();
  const chance = await until(() => /next card/.test(text('.line')), 10000);
  check('chance node', chance, text('.line'));
  const cards = $$('.center .deck button:not([disabled])');
  check('deck cards', cards.length > 10, cards.length);
  cards[0]?.click();
  await until(() => $$('.act-btn').length > 0, 10000);
  const river = text('.line');
  key('ArrowRight', {}, document.body);
  await sleep(1500);
  check('→ next card', text('.line') !== river, text('.line'));
  key('Backspace', {}, document.body);
  await sleep(1000);
  check('backspace', text('.line') !== river, text('.line'));

  // ICM: EV in $, EQR from chip EV (shown beside it in bb).
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 150, threads: 2, accuracy: 0.5, model: 'icm', payouts: '50,30,20', others: '30' }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/');
  await go('#/postflop');
  await sleep(800);
  click(/^Solve/);
  check('ICM river solve', await until(() => $$('.act-btn').length > 0, 90000), text('.solve-bar .err'));
  const icmTbl = $$('.center .tbl').find((tb) => [...tb.querySelectorAll('thead th')].some((x) => x.textContent === 'Weight'));
  const icmHeads = [...(icmTbl?.querySelectorAll('thead th') || [])].map((x) => x.textContent);
  check('ICM combo table: EV $, Chip EV, EQR', ['EV $', 'Chip EV', 'EQR'].every((x) => icmHeads.includes(x)), icmHeads.join(' '));
  const icmRanges = $$('.pane-r .ranges-row p').map((p) => p.textContent);
  check('ICM ranges: chip EV and EQR', icmRanges.some((x) => /chip EV .* bb\), EQ .*, EQR \d/.test(x)), icmRanges.join(' | '));
}
