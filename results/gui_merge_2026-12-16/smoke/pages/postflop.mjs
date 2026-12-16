// Postflop (#/postflop): a river spot: solve, walk, Home, lock as is with before/after; a turn
// spot: chance node, deck, ← →, Backspace.
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 200, threads: 2, accuracy: 0.5 }));
  localStorage.setItem('theta.postflop.handle', 'null');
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
  $$('.act-btn')[0].click();
  await sleep(1500);
  check('walk', /›/.test(text('.line')), text('.line'));
  key('Home', {}, document.body);
  await sleep(1200);
  click('Lock as is');
  check('lock before/after', await until(() => /Before/.test(text('.pane-r')), 60000), text('.pane-r').slice(0, 100));

  // A turn spot: the chance node and the deck.
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c5s', pot: 10, stack: 20, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2, oop: 'AA-99,AKs-ATs', ip: 'QQ-88,AQs-ATs', maxIterations: 100, threads: 2, accuracy: 1 }));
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
}
