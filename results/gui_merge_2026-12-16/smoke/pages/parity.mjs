// The Postflop form's payout models, bunching and Advanced section on the page (js/payoutform.js, bunchingform.js,
// advanced.js): the seats, the question about the folds, what is changed and what is greyed out, the solve's "Solved with".
export async function before() {
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', board: 'Kh7d2c5s9h', pot: 6, stack: 20, preset: null, bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2, oop: 'AA-TT,AKs-ATs,AKo', ip: 'QQ-88,AQs-ATs,KQs', oopPos: 'BB', ipPos: 'CO', accuracyV: 3, posGuess: true }));
  localStorage.setItem('theta.postflop.simView', 'false');
}
export default async function (t) {
  const $ = (s) => document.querySelector(s);
  const put = (el, v) => { el.value = v; el.dispatchEvent(new Event('input', { bubbles: true })); };
  const pick = (el, v) => { el.value = v; el.dispatchEvent(new Event('change', { bubbles: true })); };
  const form = () => JSON.parse(localStorage.getItem('theta.postflop.form'));
  location.hash = '#/postflop';
  await t.until(() => $('.bf-line'), 8000);
  t.check('typed ranges: the folds are not known', /not known/.test($('.bf-line').textContent), $('.bf-line').textContent);

  // ICM by seat, a progressive KO: a stack and a bounty a seat.
  pick($('[data-arg="equity.model"]'), 'icm');
  put($('input[aria-label="Payouts, 1st first"]'), '50, 30, 20');
  put($('input[aria-label="Others at the table"]'), '12, 45, 8');
  $('.seg[aria-label="Stacks"] [data-value="seat"]').click();
  await t.sleep(50);
  t.check('five seats, the two players in theirs', form().table === '12, 20, 45, 8, 20' && document.querySelectorAll('.po-seats tbody tr').length === 5, form().table);
  pick($('select[aria-label="Bounties"]'), 'pko');
  await t.sleep(50);
  [...document.querySelectorAll('input[aria-label^="Bounty of"]')].forEach((x, i) => put(x, String(i + 1)));
  t.check('a bounty a seat', form().bounties === '1, 2, 3, 4, 5', form().bounties);

  // Advanced: closed, counts, greys out with the reason, goes back.
  const adv = $('.adv');
  t.check('Advanced is closed', !adv.open);
  adv.open = true;
  pick($('select[aria-label="Storage"]'), 'f32');
  put($('input[aria-label="Time limit (seconds)"]'), '30');
  t.check('2 changed', adv.querySelector('.pill.accent').textContent === '2 changed', adv.querySelector('summary').textContent);
  const limit = $('input[aria-label="Time limit (seconds)"]');
  put(limit, '1,5');
  limit.closest('.adv-f').querySelector('.adv-back').click();
  t.check('Default takes a refused number away, and what was said of it', limit.value === '' && !limit.hasAttribute('aria-invalid') && !limit.closest('.adv-f').querySelector('.unread'), limit.closest('.adv-f').textContent);
  put(limit, '30');
  const algo = $('select[aria-label="Algorithm"]');
  t.check('Pio\'s algorithms: greyed out under ICM, with the reason', algo.disabled && /tournament payouts/.test(algo.closest('.adv-f').textContent), algo.closest('.adv-f').textContent);
  put($('input[type="search"][placeholder="Find a setting"]'), 'spike');
  t.check('search', [...adv.querySelectorAll('.adv-f')].filter((x) => !x.hidden).length === 2);
  [...adv.querySelectorAll('button')].find((b) => b.textContent === 'Back to defaults').click();
  t.check('back to defaults', adv.querySelector('.pill.accent').hidden && form().storage === 'auto');

  // Solve: the form asks who folded, and solves with it.
  $('.solve-bar .btn.primary').click();
  await t.until(() => $('dialog'), 5000);
  t.check('asks who folded', /Who folded/.test($('dialog').textContent) && /Folded: HJ BTN SB. 5-handed/.test($('dialog').textContent), $('dialog')?.textContent);
  [...document.querySelectorAll('dialog button')].find((b) => b.textContent === 'Solve with these folds').click();
  await t.until(() => $('.used') || !$('.solve-bar .err').hidden, 30000);
  const used = $('.used')?.textContent || $('.solve-bar .err').textContent;
  t.check('Solved with: the payouts and the folds', /ICM, 5 left, 3 paid, progressive KO/.test(used) && /On, marginal/.test(used), used);

  // A mistake names its field.
  await t.until(() => !$('.solve-bar .btn.primary').disabled, 5000);
  put($('input[aria-label="Payouts, 1st first"]'), '');
  $('.solve-bar .btn.primary').click();
  await t.sleep(100);
  t.check('the mistake and its field', /payouts/.test($('.solve-bar .err').textContent) && document.activeElement?.getAttribute('aria-label') === 'Payouts, 1st first', `${$('.solve-bar .err').textContent} / ${document.activeElement?.getAttribute('aria-label')}`);
}
