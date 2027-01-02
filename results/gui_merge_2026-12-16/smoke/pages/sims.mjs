// The Sims screen on a postflop solve (js/simscreen.js, simspost.js): a solve opens it; the strip (‹ Sims, the spot
// card with positions, the street card, the current card with every action and its frequency), the 169 cells, the
// grid's views and cell options, the Hand panel, Equity, Insights; playing an action from the strip, going back with
// Backspace, a past card, a branch; Change to the setup, "Sims screen" back, Lock in the full browser; a turn spot's
// chance node (the card picker) and Runout hotness.
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 20, preset: 'simple', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['50', 'a'] }, oop: 'AA-22,AKs-A2s,AKo-ATo', ip: 'QQ-22,AQs-A2s,AQo-ATo', maxIterations: 150, threads: 2, accuracy: 1, oopPos: 'BB', ipPos: 'BTN' }));
  localStorage.setItem('theta.postflop.handle', 'null');
  localStorage.setItem('theta.postflop.simView', 'true');
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, key, sleep } = t;
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  await go('#/postflop');
  await sleep(1500);
  click(/^Solve/);
  const ok = await until(() => $$('.sm-cell').length === 169 && $('.sm-strip .sm-cur'), 90000);
  check('a solve opens the Sims screen', ok, text('.solve-bar .err'));
  if (!ok) return;
  check('the setup is hidden', $('.study').hidden && !$('.sm-host').hidden);
  check('strip: back, spot card with positions and cEV', !!$('.sm-back') && /BTN vs BB\s*20bb/.test(text('.sm-spot')) && /cEV/.test(text('.sm-spot .sm-tag')), text('.sm-spot'));
  check('strip: RIVER card with the board', /RIVER/.test(text('.sm-strip .sm-street')) && $$('.sm-strip .sm-cards > span').length === 5, text('.sm-strip .sm-card.sm-street'));
  const curActs = () => $$('.sm-strip .sm-cur .sm-act').map((b) => b.textContent);
  check('current card: BB, every action with its frequency', /^BB/.test(text('.sm-cur .sm-card-h')) && curActs().length >= 2 && curActs().every((x) => /\d%$/.test(x)), curActs().join(' | '));
  check('actions most aggressive first, bNN', /^All-in/.test(curActs()[0]) && curActs().some((x) => /^b50 \(5bb\)/.test(x)) && /^Check/.test(curActs().slice(-1)[0]), curActs().join(' | '));
  check('the next card', !!$('.sm-strip .sm-card.sm-next'));
  check('head: pot, SPR, stacks by position', /Pot 10bb/.test(text('.sm-head')) && /SPR 2/.test(text('.sm-head')) && /BB 20bb\s*BTN 20bb/.test(text('.sm-stacks')), text('.sm-head'));
  check('legend: at X% frequency', $$('.sm-head .sm-legend > span').every((s) => / at [\d.<]+% frequency$/.test(s.title)));
  check('grid views', ['EV', 'Equity', 'EQR', 'Strategy'].every((x) => $$('.sm-ctrl button').some((b) => b.textContent === x)));
  const nums = () => $$('.sm-cell .sm-cnum').map((e) => e.textContent).filter(Boolean);
  // jsdom's 520px window is the phone layout: names only in the cells; the desktop layout from here on.
  check('phone: hand names only, the action bar', $('.sm-page').classList.contains('sm-phone') && nums().length === 0 && !!$('.sm-actbar button'));
  $('.sm-page').classList.toggle('sm-phone', false);
  press($$('.sm-ctrl button').find((b) => b.textContent === 'EV'));
  check('EV in the cells', nums().length > 10 && nums().every((x) => /^−?\d+\.\d\d$/.test(x)), nums().slice(0, 4).join(' '));
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Equity'));
  check('Equity in the cells', nums().every((x) => /^\d+\.\d$/.test(x)), nums().slice(0, 4).join(' '));
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Strategy'));
  check('Strategy: no numbers', nums().length === 0);
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Range height'));
  check('Range height', $$('.sm-cell .sm-fill').some((f) => f.style.height && f.style.height !== '100%'));
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Horizontal'));
  check('Horizontal: one bar per combo', $$('.sm-cell .sm-bar').length > 20);
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Normalized'));
  press($$('.sm-ctrl button').find((b) => b.textContent === 'Vertical'));
  press($$('.sm-ctrl button').find((b) => b.textContent === 'EV'));
  check('the views are remembered', localStorage.getItem('theta.sims.view') === '"ev"' && localStorage.getItem('theta.sims.layout') === '"vert"');
  // A cell: the Hand panel.
  press($$('.sm-cell').find((b) => b.dataset.cls === 'AKs'));
  await sleep(100);
  check('Hand panel: the class', text('.sm-p-hand h2') === 'AKs' && /combos/.test(text('.sm-hand-h')), text('.sm-hand-h'));
  check('Hand panel: Action / Frequency / EV', /Action/.test(text('.sm-handtbl thead')) && /Frequency/.test(text('.sm-handtbl thead')) && $$('.sm-handtbl tbody tr').length === curActs().length);
  check('Hand panel: EV / EQ / EQR tiles', /EV/.test(text('.sm-tiles')) && /EQ/.test(text('.sm-tiles')), text('.sm-tiles'));
  check('Hand panel: each combo', $$('.sm-ctab .sm-ct-c').length >= 1, $$('.sm-ctab .sm-ct-c').length);
  check('Equity panel', await until(() => $('.sm-p-equity .sm-eq') && /BB/.test(text('.sm-eqtbl')) && /BTN/.test(text('.sm-eqtbl')), 20000), text('.sm-p-equity'));
  check('Insights panel', await until(() => /Value/.test(text('.sm-p-insights')) && /Gain/.test(text('.sm-p-insights')), 30000), text('.sm-p-insights').slice(0, 120));
  check('no Runout hotness on the river', !$('.sm-p-runouts'));
  // Play from the strip: the check; BTN acts; Backspace back; the past card's other action branches.
  press($$('.sm-strip .sm-cur .sm-act').find((b) => /^Check/.test(b.textContent)));
  check('play: BTN to act', await until(() => /^BTN/.test(text('.sm-cur .sm-card-h')), 10000), text('.sm-cur'));
  check('the BB card shows the check taken', /Check/.test(text('.sm-strip .sm-seat.sm-past .sm-chosen')), text('.sm-strip .sm-seat.sm-past'));
  key('Backspace', {}, document.body);
  check('Backspace: BB again, the line kept', await until(() => /^BB/.test(text('.sm-cur .sm-card-h')) && $$('.sm-strip .sm-seat').length === 2, 5000), text('.sm-strip'));
  key('ArrowRight', {}, document.body);
  check('→: BTN again', await until(() => /^BTN/.test(text('.sm-cur .sm-card-h')), 5000));
  press($$('.sm-strip .sm-seat.sm-past .sm-act').find((b) => /^b50/.test(b.textContent)));
  check('a past card\'s other action: BTN facing b50', await until(() => /^BTN/.test(text('.sm-cur .sm-card-h')) && $$('.sm-cur .sm-act').some((b) => /^Fold/.test(b.textContent)), 10000), text('.sm-cur'));
  // The Fold view: the best action is the best of all of them, not of call and fold alone.
  press($$('.sm-cell').find((b) => b.dataset.cls === 'AA' && !b.disabled) || $$('.sm-cell').find((b) => !b.disabled));
  press($$('.sm-p-insights button').find((b) => b.textContent === 'Fold'));
  const cls = () => $$('.sm-cell').find((b) => b.classList.contains('sm-sel'))?.dataset.cls;
  const bestTile = () => text('.sm-fold-facts').match(/Best action\s*(.*?)\s*Fold, call/)?.[1];
  check('Fold view: a best action', await until(() => bestTile() && bestTile() !== '–', 20000), text('.sm-p-insights').slice(0, 200));
  const facing = await fetch(`${t.SERVER}api/postflop_exploit`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ handle: JSON.parse(localStorage.getItem('theta.postflop.handle')), line: 'r:0:b5', hands: false }) }).then((r) => r.json());
  const shortOf = { f: 'Fold', c: 'Call' };
  const order = ['All-in', 'Call', 'Fold'];
  const wanted = (facing.result ?? facing).grid?.[cls()]?.best_actions?.map((x) => shortOf[x] ?? 'All-in').sort((a, b) => order.indexOf(a) - order.indexOf(b)).join(', ');
  check('Fold view: it is the server\'s, of all actions', bestTile() === wanted, `${cls()}: ${bestTile()}, not ${wanted}`);
  key('1', {}, document.body);
  check('key 1 plays the first action', await until(() => /HAND OVER|BB/.test(text('.sm-strip .sm-cur')) || $$('.sm-strip .sm-seat').length >= 3, 10000), text('.sm-strip').slice(-120));
  // Change: the setup; "Sims screen" back; Lock: the full browser at that node.
  press($('.sm-spot .sm-linkbtn'));
  check('Change: the setup', !$('.study').hidden && $('.sm-host').hidden);
  press($('.pf-to-sims'));
  check('Sims screen: back', await until(() => $('.study').hidden && !$('.sm-host').hidden, 5000));
  key('Home', {}, document.body);
  await sleep(500);
  press($$('.sm-cur .sm-tool').find((b) => b.textContent === 'Lock'));
  check('Lock: the full browser at the node', await until(() => !$('.study').hidden && $$('.act-btn').length > 0, 10000));
  press($('.pf-to-sims'));
  await sleep(300);

  // A turn spot: Runout hotness (every river card) and the card picker at the chance node.
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', bunching: 'none', board: 'Kh7d2c5s', pot: 10, stack: 20, preset: null, bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['a', 'a'] }, cap: 2, oop: 'AA-99,AKs-ATs', ip: 'QQ-88,AQs-ATs', maxIterations: 100, threads: 2, accuracy: 1, oopPos: 'SB', ipPos: 'BB' }));
  localStorage.setItem('theta.postflop.handle', 'null');
  await go('#/');
  await go('#/postflop');
  await sleep(800);
  click(/^Solve/);
  check('turn solve', await until(() => $$('.sm-cell').length === 169 && /TURN/.test(text('.sm-strip')), 90000));
  check('positions: SB out of position', /BB vs SB/.test(text('.sm-spot')) && /^SB/.test(text('.sm-cur .sm-card-h')), text('.sm-spot'));
  check('Runout hotness: every river card', await until(() => $$('.sm-p-runouts .sm-run:not(.sm-run-dead)').length >= 40, 60000), $$('.sm-p-runouts .sm-run').length);
  check('Runout hotness: if both check', /If both check/.test(text('.sm-p-runouts')));
  press($$('.sm-strip .sm-cur .sm-act').find((b) => /^Check/.test(b.textContent)));
  await until(() => /^BB/.test(text('.sm-cur .sm-card-h')), 10000);
  press($$('.sm-strip .sm-cur .sm-act').find((b) => /^Check/.test(b.textContent)));
  check('chance node: pick the river', await until(() => !$('.sm-deckpick').hidden && $$('.sm-deck-c:not([disabled])').length >= 40, 10000), text('.sm-deckpick').slice(0, 60));
  check('the RIVER card waits for its card', /RIVER/.test(text('.sm-strip .sm-cur')) && !!$('.sm-strip .sm-cur .sm-card-empty'));
  press($$('.sm-deck-c:not([disabled])')[0]);
  check('a river card: SB to act on the river', await until(() => /^SB/.test(text('.sm-cur .sm-card-h')) && $$('.sm-cell').length === 169, 10000), text('.sm-strip').slice(-80));
}
