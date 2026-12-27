// The blinds and amounts of the 2-way and 3-way pages: the spot is in the game's own chips or dollars, "bb" and "Chips" are two ways to type and see
// it; a solve goes out in chips with its blinds, and its answer follows the switch, also when that is used while it runs; a cash preset fills its blinds.
const sent = [];
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', board: 'Kh7d2c5s9h', pot: 10, stack: 30, oop: '99-22,A9s-A2s', ip: 'AA-JJ,AJs-A2s', oopPos: 'BB', ipPos: 'CO', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['50', 'a'] }, threads: 2 }));
  localStorage.setItem('theta.postflop.handle', 'null');
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.multiway.form', 'null');
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input, toasts, toastAfter, w } = t;
  const real = w.fetch;
  w.fetch = globalThis.fetch = (url, init) => {
    if (/postflop_solve/.test(String(url?.href ?? url)) && init?.body) { const a = JSON.parse(init.body); if (!(a.args ?? a).estimate_only) sent.push(a.args ?? a); }
    return real(url, init);
  };
  const field = (label) => $(`input[aria-label="${label}"]`);
  const unit = (name) => $$('.amount-unit [role=radio]').find((b) => b.textContent === name).click();
  const same = (a, b) => Math.abs(a - b) < 1e-9;
  const idle = () => until(() => !$('.solve-bar .btn.primary').disabled, 60000);

  const close = (el, x) => Math.abs(Number(el.value) - x) < 1e-4;
  const main = () => text('main') || text('body');

  await go('#/postflop');
  check('2-way starts in big blinds at 0.5 / 1', field('Pot').value === '10' && field('Small blind').value === '0.5' && field('Big blind').value === '1');
  // $1/$3, a pot of $20 and $300 behind.
  unit('Chips');
  input(field('Big blind'), '3');
  await sleep(100);
  input(field('Small blind'), '1');
  await sleep(100);
  input(field('Pot'), '20');
  input(field('Effective stack'), '300');
  check('the labels say chips', /Pot and stacks \(chips\)/.test(text('.pane-l')), text('.pane-l').slice(0, 300));
  let n = toasts.length;
  click(/^Solve/, $('.solve-bar'));
  await sleep(50);
  unit('bb'); // while it runs
  check('2-way solved', await toastAfter(n, /Solved|accurate|iterations/i, 60000), toasts.at(-1));
  await idle(); await sleep(500);
  const a = sent.at(-1);
  check('2-way: what is typed is asked', a?.pot === 20 && a?.stack === 300 && a?.small_blind === 1 && a?.big_blind === 3, JSON.stringify([a?.pot, a?.stack, a?.small_blind, a?.big_blind, a?.chip_unit]));
  check('switched while it ran: the answer is in big blinds', /Pot 6\.7 bb/.test(main()), main().match(/Pot [\d.,]+ \w+/g)?.join(' | '));
  check('and so are the fields', close(field('Pot'), 6.666667) && close(field('Effective stack'), 100), field('Pot').value);
  unit('Chips');
  check('in chips again: the answer too', await until(() => /Pot 20(\.0)? chips/.test(main()), 8000), main().match(/Pot [\d.,]+ \w+/g)?.join(' | '));
  await go('#/');
  await go('#/postflop');
  await until(() => $$('.act-btn').length, 10000);
  check('opened again: the same', field('Pot').value === '20' && field('Big blind').value === '3' && /Pot 20(\.0)? chips/.test(main()), field('Pot').value);
  input(field('Big blind'), '5');
  await sleep(100);
  check('another big blind leaves the chips', field('Pot').value === '20' && field('Effective stack').value === '300', field('Pot').value);
  unit('bb');
  await sleep(600);
  check('the open answer goes by its own big blind', field('Pot').value === '4' && /Pot 6\.7 bb/.test(main()), `${field('Pot').value} ${main().match(/Pot [\d.,]+ \w+/g)?.join(' | ')}`);
  // A cash preset: its blinds, step and limits.
  const preset = () => $$('select').find((x) => [...x.options].some((o) => o.value === 'wa-3-5-10'));
  const pick = (v) => { const x = preset(); x.value = [...x.options].find((o) => o.value === v).value; x.dispatchEvent(new Event('change', { bubbles: true })); };
  pick('wa-3-5-10');
  await sleep(200);
  check('a cash preset fills the blinds', field('Small blind').value === '3' && field('Big blind').value === '5', `${field('Small blind').value}/${field('Big blind').value}`);
  n = toasts.length;
  click(/^Solve/, $('.solve-bar'));
  await toastAfter(n, /Solved|accurate|iterations/i, 60000);
  await idle();
  const c = sent.at(-1);
  check('the preset goes out in dollars', c?.small_blind === 3 && c?.big_blind === 5 && c?.chip_unit === 5 && c?.rake?.cap === 6 && c?.caps?.min_bet === 10 && c?.caps?.max_bet === 300, JSON.stringify([c?.small_blind, c?.big_blind, c?.chip_unit, c?.rake, c?.caps]));

  // FGS plays the next hands: their ante is asked for, never assumed; so it is under ICM, whose answer is kept in a file.
  const choose = (label, v) => { const x = $(`select[aria-label="${label}"]`); x.value = v; x.dispatchEvent(new Event('change', { bubbles: true })); return sleep(200); };
  pick('');
  await sleep(200);
  await choose('Payout model', 'icm');
  check('ICM: the ante is asked for', $('select[aria-label="Ante"]')?.selectedOptions[0].textContent === 'Choose' && /needed: every solve is kept with it/.test(text('.pane-l')));
  await choose('Payout model', 'fgs');
  input(field('Payouts, 1st first'), '60, 40');
  check('FGS: the ante is not chosen', $('select[aria-label="Ante"]')?.value === '' && !field('Big blind ante'));
  n = sent.length;
  click(/^Solve/, $('.solve-bar'));
  await sleep(800);
  check('FGS: asked before the solve', /does not say their ante/.test(text('.solve-bar')) && sent.length === n, text('.solve-bar').slice(0, 300));
  await choose('Ante', 'bb_blind_first');
  input(field('Big blind ante'), '1');
  click(/^Solve/, $('.solve-bar'));
  await until(() => sent.length > n, 20000);
  await idle();
  check('FGS: the ante goes out in dollars', sent.at(-1)?.ante === 5 && sent.at(-1)?.ante_type === 'bb_blind_first', JSON.stringify([sent.at(-1)?.ante, sent.at(-1)?.ante_type]));
  check('FGS: the answer says its blinds and ante', /next hands 3\/5 \(5\)/.test(text('body')), text('.acc-line').slice(0, 300));

  // None now, an ante at the next level: who pays it is asked.
  await choose('Ante', 'none');
  const level = async (label, v) => { input(field(label), v); await sleep(50); };
  await level('Blinds go up in (hands)', '1');
  await level('SB', '1'); await level('BB', '2');
  await choose('Raised ante from', '');
  await level('Raised ante', '2');
  n = sent.length;
  click(/^Solve/, $('.solve-bar'));
  await sleep(800);
  check('the raised ante: who pays it is asked', /nobody is said to pay/.test(text('.solve-bar')) && sent.length === n, text('.solve-bar').slice(0, 200));
  await choose('Raised ante from', 'bb_blind_first');
  click(/^Solve/, $('.solve-bar'));
  await until(() => sent.length > n, 20000);
  await idle();
  check('and goes out', sent.at(-1)?.ante === 0 && sent.at(-1)?.ante_type === 'bb_blind_first' && sent.at(-1)?.equity?.next_level?.ante === 10, JSON.stringify([sent.at(-1)?.ante, sent.at(-1)?.ante_type, sent.at(-1)?.equity?.next_level]));
  await choose('Ante', 'bb_blind_first');
  input(field('Big blind ante'), '1');
  // What goes out is what is on the form, under every model.
  await choose('Payout model', 'chip');
  check('chip EV: the ante stays in sight', field('Big blind ante')?.value === '1');

  await go('#/multiway');
  await until(() => field('Stack of the BB'), 8000);
  unit('Chips');
  input(field('Big blind'), '5000');
  await sleep(100);
  check('3-way: the stacks in chips', field('Stack of the BB').value === '112500' && field('Pot').value === '37500' && field('Small blind').value === '2500', field('Stack of the BB').value);
  input(field('Stack of the BB'), '110625');
  input(field('Pot'), '45625');
  input($('input[aria-label="Max iterations"]'), '40');
  n = sent.length;
  click(/^Solve/, $('.solve-bar'));
  await sleep(800);
  check('3-way: the ante is asked for', /does not say the ante/.test(text('.solve-bar')) && sent.length === n, text('.solve-bar').slice(0, 200));
  await choose('Ante', 'none');
  click(/^Solve/, $('.solve-bar'));
  check('3-way solved', await until(() => $('.sm-spot') || /Solved/.test(text('.center')), 120000), text('.solve-bar'));
  const b = sent.slice(n).at(-1);
  check('3-way: what is typed is asked', b?.pot === 45625 && b?.players?.some((p) => p.stack === 110625) && same(b?.round_to, 50) && b?.big_blind === 5000 && b?.small_blind === 2500, JSON.stringify([b?.pot, b?.players?.map((p) => p.stack), b?.round_to, b?.big_blind]));
  check('3-way: the answer is in chips', await until(() => /45,?625 ?chips/.test(text('body')), 8000), text('body').match(/[\d.,]+ ?chips/g)?.slice(0, 6).join(' | '));
  w.fetch = globalThis.fetch = real;
}
