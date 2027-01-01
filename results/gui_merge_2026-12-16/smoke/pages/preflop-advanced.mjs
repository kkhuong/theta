// The preflop setup forms' Advanced section and payout models on the page (js/preflopadvanced.js, spotform.js): what is
// changed and greyed out, kept with the form, sent with the solve, and read back in "Solved with"; a hand solved with the
// leaf net cannot be sampled on.
export async function before() {
  localStorage.setItem('theta.preflop.view', '"classic"');
  localStorage.setItem('theta.preflop.kind', '"tournament"');
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [6, 7, 6.5], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', bountyMode: 'none', engine: 'pushfold', iterations: 30, preset: null, name: 'Advanced' }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, dialog, closeDialogs } = t;
  const put = (el, v) => { el.value = v; el.dispatchEvent(new t.w.Event('input', { bubbles: true })); };
  const pick = (el, v) => { el.value = v; el.dispatchEvent(new t.w.Event('change', { bubbles: true })); };
  const form = () => JSON.parse(localStorage.getItem('theta.preflop.tForm'));
  const field = (arg) => $$('[data-arg]').find((x) => x.dataset.arg.split(' ').includes(arg));
  await go('#/preflop');
  await until(() => $('.adv'), 8000);
  check('Advanced is closed', !$('.adv').open);
  $('.adv').open = true;
  const rest = $$('.adv button').find((b) => /without effect here/.test(b.textContent));
  check('push or fold: what has no effect is behind a button', !rest.hidden && field('sampling').hidden && !field('algorithm').hidden, rest.textContent);
  rest.click();
  check('and shown by it', rest.hidden && !field('sampling').hidden);
  check('push or fold: Monte Carlo settings are greyed out with the reason', $('select[aria-label="Sampling"]').disabled && /only Monte Carlo/.test(text(field('sampling'))), text(field('sampling')));
  pick($('select[aria-label="Algorithm"]'), 'cfr_plus');
  put($('input[aria-label="Random seed"]'), '5');
  pick($('select[aria-label="Bunching"]'), 'none');
  check('3 changed, kept with the form', /3 changed/.test(text('.adv summary')) && JSON.stringify(form().more) === '{"algorithm":"cfr_plus","seed":5,"bunching":"none"}', `${text('.adv summary')} ${JSON.stringify(form().more)}`);
  click('Solve');
  await until(() => $$('.act-btn').length > 0, 60000);
  await until(() => $$('button').some((b) => b.textContent === 'Solved with' && !b.hidden), 5000);
  click('Solved with');
  await until(() => dialog(), 3000);
  check('Solved with: engine, payouts, bunching off, the settings', /Enumerated/.test(text(dialog())) && /ICM, 3 left, 3 paid/.test(text(dialog())) && /Bunching.*Off/.test(text(dialog())) && /CFR\+/.test(text(dialog())) && /Random seed: 5/.test(text(dialog())), text(dialog()));
  closeDialogs();

  // A satellite with bubble cash, then a target stack: the fields that stop counting go.
  $('.seg[aria-label="Payout model"] [data-value="satellite"]').click();
  await sleep(50);
  put($('input[aria-label="Prizes after the seats"]'), '100');
  put($('input[aria-label="Target stack"]'), '20');
  await sleep(50);
  check('a target stack: this table only, no bounties', !$('select[aria-label="Bounties"]') && $('input[aria-label="Players left"]').disabled && t.w.document.activeElement?.getAttribute('aria-label') === 'Target stack', t.w.document.activeElement?.outerHTML?.slice(0, 80));
  put($('input[aria-label="Target stack"]'), '-1');
  click('Solve');
  await sleep(200);
  check('a mistake names its field', /Target stack: .*[Aa]bove 0/.test(text('.solve-bar .err')) && t.w.document.activeElement?.getAttribute('aria-label') === 'Target stack', text('.solve-bar .err'));

  // The whole hand with the leaf net: solved in one go, not sampled on.
  $('.seg[aria-label="Payout model"] [data-value="chip"]').click();
  await sleep(50);
  $('.seg[aria-label="Tree"] [data-value="full"]').click();
  await sleep(100);
  pick($('select[aria-label="Samples"]'), '1000000');
  $('.adv').open = true;
  check('Monte Carlo: the algorithm does not count now, and says so', /3 without effect/.test(text('.adv summary')) || /2 without effect/.test(text('.adv summary')), text('.adv summary'));
  pick($('select[aria-label="After the flop"]'), 'leafnet');
  put($('input[aria-label="Rounds"]'), '1');
  put($('input[aria-label="Samples per round"]'), '20000');
  click('Solve');
  await sleep(300);
  if (dialog()) click('Solve', dialog());
  await until(() => /million samples/.test(text('.pf-conv')), 60000);
  check('the leaf net solves', /million samples/.test(text('.pf-conv')), text('.solve-bar'));
  click('Solved with');
  await until(() => dialog(), 3000);
  check('Solved with: the leaf net', /After the flop.*Leaf net/.test(text(dialog())) && /Rounds: 1/.test(text(dialog())), text(dialog()));
  closeDialogs();
  click('Run options');
  await sleep(200);
  check('it cannot be sampled on, with the reason', !dialog() && /flop values are not kept/.test(text('.toast') || t.w.document.body.textContent), text('.toast'));
}
