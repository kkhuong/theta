// The preflop Sims pages (js/simstourney.js, simspre.js on the Sims screen foundation): the tournament setup (the
// Quick MTT form in cards: where the table stands, players left with − / + and the stage buttons, the blinds in one
// field, each seat's player and stack, the payouts chart, live ICM; editing one input never changes another), Solve
// to the Sims screen (the spot card with cEV | ICM | Both, a seat card per decision with the player's name, the
// players still to act, the 169 cells, Hand in CSTE, Table, ICM pressure), playing the line from the strip and the
// keys, the end of the hand, cEV and Both (the chip EV solve), Lock in the full browser, Change back to the setup.
export function before() {
  localStorage.setItem('theta.preflop.kind', '"quick"');
  localStorage.setItem('theta.preflop.show', '"setup"');
  localStorage.setItem('theta.preflop.qForm', JSON.stringify({
    name: 'Smoke FT', source: '', entries: 300, left: 6, prizePool: 30000, wsop: false, flight: false, paidShare: 12.5,
    payoutMode: 'pasted', ladderText: '1\t9000\n2\t6000\n3\t4500\n4\t3500\n5\t2700\n6\t2000\n7-9\t800', payouts: [9000, 6000, 4500, 3500, 2700, 2000, 800, 800, 800],
    fieldMode: 'average', avg: 30000, fieldText: '', unit: 'chips', players: 6, stacks: [24000, 60000, 18000, 36000, 30000, 12000],
    names: ['Ann', 'Bo', 'Cy', 'Di', 'Ed', 'Flo'], sb: 500, bb: 1000, anteKind: 'bb', ante: 1000, bbOrder: 'blind_first',
  }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, input, key, sleep } = t;
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  const form = () => JSON.parse(localStorage.getItem('theta.preflop.qForm') || '{}');
  await go('#/preflop');
  check('the tournament setup', await until(() => $('.ts-page') && !$('.ts-host').hidden && $('.study').hidden, 5000));
  check('breadcrumb: Sims › Tournament setup', /Sims/.test(text('.bar-crumb')) && /Tournament setup/.test(text('.bar-crumb')), text('.bar-crumb'));
  check('where the table stands', /6\s*players left/.test(text('.ts-hero')) && /9\s*places paid/.test(text('.ts-hero')) && /\$2,000|\$2K/.test(text('.ts-hero')) && /next jump, 6th to 5th/.test(text('.ts-hero')), text('.ts-hero'));
  check('stage buttons', $$('.ts-chip').map((b) => b.textContent).join(',') === 'Bubble 10,FT bubble 7,Final table 6' && $('.ts-chip.on')?.textContent === 'Final table 6', $$('.ts-chip').map((b) => b.textContent).join(','));
  check('blinds in one field', $('.ts-blinds')?.value === '500/1000(1000)', $('.ts-blinds')?.value);
  check('seats: position, player, stack', $$('.ts-seats tbody tr').length === 6 && $$('.ts-pname')[5].value === 'Flo' && /BB/.test(text($$('.ts-seats tbody tr')[5])), text('.ts-seats'));
  check('payouts chart', $$('.ts-chart .ts-barc').length === 7 && /Share of the pool/.test(text('.ts-bands')), $$('.ts-chart .ts-barc').length);
  check('live ICM: every seat in $', await until(() => $$('.ts-eqrow').length === 6, 10000) && $$('.ts-eqrow').every((r) => /\$\d/.test(text(r))), text('.ts-icm'));
  const icm0 = text('.ts-icm');
  // Editing one input never changes another: players left keeps the stacks; the blinds keep the stacks and players.
  const stacks0 = form().stacks.join(',');
  press($$('.ts-step').find((b) => b.getAttribute('aria-label') === 'One more player'));
  await sleep(300);
  check('+: one more player left, the stacks kept', form().left === 7 && form().stacks.join(',') === stacks0 && $('.ts-left').value === '7', `${form().left} ${form().stacks}`);
  check('+: the FT bubble is on, MTT ICM after the solve', $('.ts-chip.on')?.textContent === 'FT bubble 7' && await until(() => /with the solve/.test(text('.ts-icm')), 3000), text('.ts-icm'));
  press($$('.ts-chip').find((b) => b.textContent === 'Final table 6'));
  await sleep(300);
  check('a stage button sets players left', form().left === 6 && form().stacks.join(',') === stacks0);
  check('live ICM again', await until(() => $$('.ts-eqrow').length === 6, 5000));
  input($('.ts-blinds'), '600/1.2K(1.2K)');
  await sleep(100);
  check('blinds field: the blinds and the ante, nothing else', form().sb === 600 && form().bb === 1200 && form().ante === 1200 && form().anteKind === 'bb' && form().stacks.join(',') === stacks0 && form().left === 6, `${form().sb}/${form().bb}(${form().ante}) ${form().anteKind}`);
  input($('.ts-blinds'), '600(100)/1200(100)');
  await sleep(100);
  check('blinds field: everyone antes', form().ante === 100 && form().anteKind === 'all', `${form().ante} ${form().anteKind}`);
  input($('.ts-blinds'), '600 to 1200');
  await sleep(100);
  check('blinds field: a typo is shown, the form kept', /100\/200\(200\)/.test(text('.ts-err')) && form().ante === 100 && form().bb === 1200 && $('.ts-blinds').getAttribute('aria-invalid') === 'true', text('.ts-err'));
  input($('.ts-blinds'), '500/1000(1000)');
  await sleep(100);
  input($$('.ts-stack input')[1], '90000');
  check('a stack: ICM recomputed live', await until(() => text('.ts-icm') !== icm0 && $$('.ts-eqrow').length === 6, 5000) && form().stacks[1] === 90000, text('.ts-icm').slice(0, 80));
  input($$('.ts-stack input')[1], '60000');
  input($$('.ts-pname')[0], 'Annie');
  await sleep(100);
  check('a player\'s name', form().names[0] === 'Annie' && form().stacks.join(',') === stacks0);
  // The other forms: the three panes; back to the setup.
  press($$('.ts-kinds button').find((b) => b.textContent === 'Tournament'));
  await sleep(300);
  check('Tournament form: the three panes', !$('.study').hidden && $('.ts-host').hidden && localStorage.getItem('theta.preflop.kind') === '"tournament"');
  press($$('.pane-l .seg button').find((b) => b.textContent === 'Quick MTT'));
  await sleep(200);
  press($('.pf-to-setup'));
  check('Tournament setup button: back', await until(() => !$('.ts-host').hidden && $('.study').hidden, 3000));

  // Solve: the Sims screen.
  press($$('.ts-bar button').find((b) => /^Solve/.test(b.textContent)));
  const ok = await until(() => $$('.sm-cell').length === 169 && $('.sm-strip .sm-cur') && !$('.sm-host').hidden, 90000);
  check('a solve opens the Sims screen', ok, text('.ts-bar .err'));
  if (!ok) return;
  check('spot card: name, stage, blinds, cEV | ICM | Both', /Smoke FT/.test(text('.sm-spot')) && /Left 6 of 300Paid 9/.test(text('.sm-spot')) && /500\/1000\(1000\)/.test(text('.sm-spot')) && $$('.sm-spot .sp-model button').map((b) => b.textContent).join('|') === 'cEV|ICM|Both' && $('.sm-spot .sp-model button.on')?.textContent === 'ICM', text('.sm-spot'));
  check('the first seat card: LJ first to act, its player, every action', /^LJ/.test(text('.sm-cur .sm-card-h')) && /Annie/.test(text('.sm-cur')) && $$('.sm-cur .sm-act').length >= 2 && $$('.sm-cur .sm-act').every((b) => /\d%$/.test(b.textContent)), text('.sm-cur'));
  check('all-in first, the stack in bb', /^All-in 24bb/.test($$('.sm-cur .sm-act')[0]?.textContent), $$('.sm-cur .sm-act').map((b) => b.textContent).join(' | '));
  check('the players still to act', $$('.sm-strip .sm-card.sm-next').map((c) => text(c)).join(',') === 'HJ,CO,BTN,SB,BB', $$('.sm-strip .sm-card.sm-next').map((c) => text(c)).join(','));
  check('head: pot and every stack behind by position', /Pot 2.5bb/.test(text('.sm-head')) && /LJ 24bb\s*HJ 60bb/.test(text('.sm-stacks')) && /BB 10bb/.test(text('.sm-stacks')), text('.sm-head'));
  $('.sm-page').classList.toggle('sm-phone', false);
  press($$('.sm-cell').find((b) => b.dataset.cls === 'AA'));
  await sleep(100);
  check('Hand panel in CSTE', text('.sm-p-hand h2') === 'AA' && /CSTE/.test(text('.sm-handtbl thead')) && /CSTE/.test(text('.sm-tiles')), text('.sm-p-hand').slice(0, 120));
  check('Table panel: to act, the blinds posted', /To act/.test(text('.sm-p-table')) && /Posted 0.5bb/.test(text('.sm-p-table')) && /Posted 1bb/.test(text('.sm-p-table')) && /Pot 2.5bb/.test(text('.sm-p-table')), text('.sm-p-table').slice(0, 160));
  check('ICM pressure: every pair, the actor outlined', await until(() => $$('.sp-icm tbody tr').length === 6, 15000) && $$('.sp-icm tbody tr td:not(.sp-self)').length === 30 && /^LJ/.test(text('.sp-icm tr.sp-actor th')) && /%/.test(text('.sp-icm td:not(.sp-self)')), text('.sp-icm').slice(0, 100));
  // Play the line from the strip and the keys.
  press($$('.sm-cur .sm-act').find((b) => /^Fold/.test(b.textContent)));
  check('Fold: HJ to act', await until(() => /^HJ/.test(text('.sm-cur .sm-card-h')), 10000), text('.sm-cur'));
  check('the LJ card shows the fold taken', /Fold/.test(text('.sm-strip .sm-seat.sm-past .sm-chosen')));
  check('Table: LJ folded', /Fold/.test(text($$('.sp-table tr')[0])) && $$('.sp-table tr')[0].classList.contains('sp-folded'));
  key('Backspace', {}, document.body);
  check('Backspace: LJ again', await until(() => /^LJ/.test(text('.sm-cur .sm-card-h')), 5000));
  key('ArrowRight', {}, document.body);
  check('→: HJ again', await until(() => /^HJ/.test(text('.sm-cur .sm-card-h')), 5000));
  for (const p of ['HJ', 'CO', 'BTN']) {
    await until(() => new RegExp(`^${p}`).test(text('.sm-cur .sm-card-h')), 5000);
    press($$('.sm-cur .sm-act').find((b) => /^Fold/.test(b.textContent)));
  }
  check('SB to act, only BB still to act', await until(() => /^SB/.test(text('.sm-cur .sm-card-h')), 10000) && $$('.sm-strip .sm-card.sm-next').map((c) => text(c)).join(',') === 'BB', text('.sm-strip').slice(-60));
  press($$('.sm-cur .sm-act').find((b) => /^Fold/.test(b.textContent)));
  check('everyone folds: BB wins', await until(() => /HAND OVER/.test(text('.sm-strip .sm-cur')) && /BB wins/.test(text('.sm-strip .sm-cur')), 10000), text('.sm-strip').slice(-60));
  key('Home', {}, document.body);
  check('Home: the first decision', await until(() => /^LJ/.test(text('.sm-cur .sm-card-h')), 5000));
  // cEV | ICM | Both: the same spot in chip EV.
  press($$('.sp-model button').find((b) => b.textContent === 'Both'));
  check('Both: cEV vs ICM', await until(() => $$('.sp-both tbody tr').length >= 2 && /ICM/.test(text('.sp-both thead')) && /cEV/.test(text('.sp-both thead')), 90000), text('.sm-p-both'));
  press($$('.sp-model button').find((b) => b.textContent === 'cEV'));
  check('cEV: the chip EV solve, EV in bb', await until(() => /^EV/.test(text('.sm-tiles')) && $('.sp-model button.on')?.textContent === 'cEV', 20000), text('.sm-tiles'));
  press($$('.sp-model button').find((b) => b.textContent === 'ICM'));
  check('ICM again: CSTE', await until(() => /CSTE/.test(text('.sm-tiles')), 20000), text('.sm-tiles'));
  // Lock: the full browser at this decision; Sims screen back; Change: the setup.
  press($$('.sm-cur .sm-tool').find((b) => b.textContent === 'Lock'));
  check('Lock: the full browser', await until(() => !$('.study').hidden && $$('.act-btn').length > 0, 10000));
  press($('.pf-to-sims'));
  check('Sims screen: back', await until(() => $('.study').hidden && !$('.sm-host').hidden, 5000));
  press($('.sm-spot .sm-linkbtn'));
  check('Change: the tournament setup', await until(() => !$('.ts-host').hidden && $('.sm-host').hidden, 5000) && /Tournament setup/.test(text('.bar-crumb')));
}
