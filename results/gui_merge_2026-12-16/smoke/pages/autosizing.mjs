// The Auto sizes screen (js/autosizing.js, autosizingmodel.js) against real solves: no spot, a river run (the three
// tables, the splits adding up to 100 %, EVs adding up to the pot), Open solve with the same numbers, a preset's menu and a
// custom one from it, an ICM form refused, and Stop in a flop run.
const FORM = { anteType: 'none', board: 'Kh7d2c5s9h', pot: 6, stack: 20, preset: null, bets: { flop: ['50', ''], turn: ['75', ''], river: ['75', 'a'] }, cap: 2, oop: 'AA,KK,77,22,AKs,KQs,QJs,JTs,T9s,98s', ip: 'AA,QQ,TT,AK,KQs,JTs,76s', model: 'chip', threads: 2, accuracy: 1, oopPos: 'BB', ipPos: 'BTN' };

export default async function (t) {
  const { $, $$, text, go, until, check, sleep } = t;
  const press = (el) => el?.dispatchEvent(new t.w.MouseEvent('click', { bubbles: true, cancelable: true }));
  const run = () => $('.as-bar .btn.primary');
  const open = async (form, state = null) => {
    localStorage.setItem('theta.postflop.form', JSON.stringify(form));
    localStorage.setItem('theta.autosizing.state', JSON.stringify(state));
    await go('#/tools');
    await go('#/autosizing');
    await until(() => !!run(), 5000);
  };
  // The run starts a moment after the click (who folded may be asked first).
  const done = async () => { await until(() => text(run()) !== 'Run', 2000); return until(() => text(run()) === 'Run', 120000); };
  const on = () => $$('.as-chip.on').map((c) => text(c)).join(' ');
  const numbers = (s) => (s.replace(/−/g, '-').match(/-?\d+(\.\d+)?(?=%|bb)/g) || []).map(Number);

  await open({});
  check('no spot: Run is off, a way to one', run().disabled && /Set up a spot/.test(text('.as-spot')), text('.as-page').slice(0, 120));

  await open(FORM);
  check('the spot before a run', /BB vs BTN/.test(text('.as-spot')) && /Kh7d2c5s9h/.test(text('.as-spot')), text('.as-spot'));
  press(run());
  check('a river run', await done() && $$('.as-table').length === 3, text('.as-page .err'));
  const [chosen, first, values] = $$('.as-table').map((x) => [...x.querySelectorAll('tbody tr')]);
  check('chosen: four decisions, every action', chosen.length === 4 && /Check \d+% of the time/.test(text(chosen[0])) && /Call .*Fold/.test(text(chosen[1])), text(chosen[1]));
  const sums = first.map((r) => [...r.querySelectorAll('.as-sz em')].reduce((s, e) => s + Number(text(e).replace(/[<%]/g, '')), 0));
  check('first decisions: full menu and chosen, each 100 %', sums.length === 4 && sums.every((s) => Math.abs(s - 100) < 1.2), sums.join(' '));
  const ev = values.map((r) => numbers([...r.querySelectorAll('td.num')].map((c) => text(c)).join(' ')));
  check('EV: both players share the pot', values.length === 4 && [0, 2].every((i) => [0, 1].every((k) => Math.abs(ev[i][k] + ev[i + 1][k] - 6) < 0.01)), JSON.stringify(ev));
  const root = [...first[1].querySelectorAll('.as-sz em')].map((e) => text(e));
  press($('.as-open'));
  await until(() => location.hash === '#/postflop', 3000);
  await go('#/postflop');
  check('Open solve: the Sims screen', await until(() => $$('.sm-cell').length === 169, 20000));
  const strip = text('.sm-strip .sm-cur');
  check('the same shares there', root.length > 1 && root.every((x) => numbers(strip).some((y) => Math.abs(y - parseFloat(x)) < 0.11)), `${root.join(', ')} in ${strip}`);

  await open(FORM, { preset: 'gtow_hu_60_3bp', streets: ['river'] });
  check('a preset\'s menu is not known before its run', on() === '', on());
  press(run());
  await done();
  check('after it, its own, r50 without a fixed chip too', on() === 'b20 b75 r50', on());
  press($$('.as-chip').find((c) => text(c) === 'b33'));
  check('a click makes it custom', $('.as-bar select').value === 'custom' && on() === 'b20 b33 b75 r50', on());
  press($$('.as-chip').find((c) => text(c) === 'r50'));
  check('an extra size switched off keeps its chip', on() === 'b20 b33 b75' && $$('.as-chip').some((c) => text(c) === 'r50'), on());

  await open({ ...FORM, model: 'icm', payouts: '50 30' });
  press(run());
  await until(() => text('.as-page .err'), 2000);
  check('ICM refused', /chip EV/.test(text('.as-page .err')), text('.as-page .err'));

  await open({ ...FORM, board: 'Ks7d2c', accuracy: 0.05 });
  press(run());
  check('progress: stage and round', await until(() => /Flop bets 1\/2/.test(text('.as-bar .pb-label')), 20000), text('.as-bar'));
  check('Stop', text(run()) === 'Stop');
  press(run());
  check('stopped: no result, no error', await until(() => text(run()) === 'Run', 30000) && !!$('.as-strip').closest('[hidden]') && $('.as-page .err').hidden, text('.as-page .err'));
  // Stop before the job has its number (until 2026-12-24 the cancel was lost and the run went on to its end).
  press(run());
  press(run());
  check('Stop at once', await until(() => text(run()) === 'Run', 30000) && $('.as-page .err').hidden, text('.as-bar'));
  await sleep(200);
}
