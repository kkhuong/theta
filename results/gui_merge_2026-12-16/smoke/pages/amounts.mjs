// Amounts in big blinds or in chips, 2-way and 3-way: the switch changes what the fields show, what is typed in chips is what is asked and shown in the
// answer, another big blind leaves the chips, and back in big blinds the spot is the same.
const sent = [];
export function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ board: 'Kh7d2c5s9h', pot: 10, stack: 30, oop: '99-22,A9s-A2s', ip: 'AA-JJ,AJs-A2s', oopPos: 'BB', ipPos: 'CO', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['50', 'a'] }, threads: 2 }));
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

  await go('#/postflop');
  check('2-way starts in big blinds', field('Pot').value === '10' && !field('Big blind in chips'));
  unit('Chips');
  input(field('Big blind in chips'), '5000');
  await sleep(100);
  input(field('Pot'), '32500');
  input(field('Effective stack'), '200625');
  check('the labels say chips', /Pot and stacks \(chips\)/.test(text('.pane-l')), text('.pane-l').slice(0, 300));
  let n = toasts.length;
  click(/^Solve/, $('.solve-bar'));
  check('2-way solved', await toastAfter(n, /Solved|accurate|iterations/i, 60000), toasts.at(-1));
  await idle(); await sleep(300);
  const a = sent.at(-1);
  check('2-way: what is typed is asked', a?.pot === 32500 && a?.stack === 200625 && a?.seats?.big_blind === 5000 && a?.chip_unit === 50, JSON.stringify([a?.pot, a?.stack, a?.seats, a?.chip_unit]));
  check('2-way: the answer is in chips', /Pot 32,?500(\.0)? chips/.test(text('main') || text('body')), (text('main') || text('body')).match(/Pot [\d.,]+ \w+/g)?.join(' | '));
  await go('#/');
  await go('#/postflop');
  await until(() => $$('.act-btn').length, 10000);
  check('opened again: the same chips', field('Pot').value === '32500' && field('Effective stack').value === '200625' && field('Big blind in chips').value === '5000', field('Pot').value);
  input(field('Big blind in chips'), '2500');
  await sleep(100);
  check('another big blind leaves the chips', field('Pot').value === '32500' && field('Effective stack').value === '200625', field('Pot').value);
  input(field('Big blind in chips'), '5000');
  await sleep(100);
  unit('bb');
  await sleep(100);
  check('in big blinds without a tail', field('Pot').value === '6.5' && field('Effective stack').value === '40.125', `${field('Pot').value} ${field('Effective stack').value}`);

  await go('#/multiway');
  await until(() => field('Stack of the BB'), 8000);
  unit('Chips');
  input(field('Big blind in chips'), '5000');
  await sleep(100);
  check('3-way: the stacks in chips', field('Stack of the BB').value === '112500' && field('Pot').value === '37500', field('Stack of the BB').value);
  input(field('Stack of the BB'), '110625');
  input(field('Pot'), '45625');
  input($('input[aria-label="Max iterations"]'), '40');
  n = sent.length;
  click(/^Solve/, $('.solve-bar'));
  check('3-way solved', await until(() => $('.sm-spot') || /Solved/.test(text('.center')), 120000), text('.solve-bar'));
  const b = sent.slice(n).at(-1);
  check('3-way: what is typed is asked', b?.pot === 45625 && b?.players?.some((p) => p.stack === 110625) && same(b?.round_to, 50), JSON.stringify([b?.pot, b?.players?.map((p) => p.stack), b?.round_to]));
  check('3-way: the answer is in chips', await until(() => /45,?625 ?chips/.test(text('body')), 8000), text('body').match(/[\d.,]+ ?chips/g)?.slice(0, 6).join(' | '));
  w.fetch = globalThis.fetch = real;
}
