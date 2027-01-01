// The flop report's Advanced section and Patterns on the page (js/report.js, patterns.js): a player model with its reasons,
// kept with the report's settings and sent; patterns by kind of flop, and one kind's turn cards.
export async function before(t) {
  await t.setPaused({ playerModels: false });
  localStorage.setItem('theta.postflop.form', JSON.stringify({ anteType: 'none', board: 'Kh7d2c', pot: 6, stack: 6, preset: null, bunching: 'none', bets: { flop: ['50', 'a'], turn: ['75', 'a'], river: ['75', 'a'] }, cap: 2, oop: 'AA,KK,A5s,JTs,98s', ip: 'QQ,AKs,KQs,T9s,77', oopPos: 'BB', ipPos: 'BTN' }));
  localStorage.setItem('theta.postflop.simView', 'false');
  localStorage.setItem('theta.report.settings', JSON.stringify({ flops: 'quick', sizes: 'spot', accuracy: 10, cap: 20 }));
}
export default async function (t) {
  const { $, $$, text, until, check, click, sleep } = t;
  const pick = (el, v) => { el.value = v; el.dispatchEvent(new t.w.Event('change', { bubbles: true })); };
  const saved = () => JSON.parse(localStorage.getItem('theta.report.settings')).more;
  const dlg = () => $$('dialog').at(-1);
  await t.go('#/postflop');
  await until(() => $$('button').some((b) => /Flop report/.test(b.textContent)), 8000);
  click('Flop report');
  await until(() => $$('button').some((b) => /^Settings…$/.test(b.textContent)), 5000);
  click('Settings…');
  await until(() => $('dialog .adv select[aria-label="Player model"] option[value="nit"]'), 8000);
  const adv = $('dialog .adv');
  check('Advanced is closed; the positions are named', !adv.open && /IP \(BTN\)/.test(text(adv)), text(adv).slice(0, 80));
  check('without a model its settings are greyed out', $('select[aria-label="Who plays it"]').disabled);
  pick($('select[aria-label="Player model"]'), 'nit');
  check('a model: kept, who plays it can be chosen', saved().villain === 'nit' && !$('select[aria-label="Who plays it"]').disabled && /1 changed/.test(text('dialog .adv summary')), JSON.stringify(saved()));
  click('Run report', dlg());
  await until(() => /plays as nit/.test(text('.rp-results')), 60000);
  check('the report says whom it is against', /IP plays as nit; OOP takes the read as true\./.test(text('.rp-results')), text('.rp-results').slice(0, 120));
  [...adv.querySelectorAll('button')].find((b) => b.textContent === 'Back to defaults').click();
  check('back to defaults', JSON.stringify(saved()) === '{}', JSON.stringify(saved()));

  click('Patterns', dlg());
  await until(() => $$('dialog').length === 2, 3000);
  click('Find patterns', dlg());
  await until(() => dlg().querySelector('.rp-tbl'), 60000);
  check('patterns: sentences and a table by kind of flop', /% of the time on/.test(text(dlg())) && /All flops/.test(text(dlg())) && dlg().querySelectorAll('.rp-tbl tbody tr').length > 5, text(dlg()).slice(0, 200));
  const kind = [...dlg().querySelectorAll('.rp-tbl button')].find((b) => /^monotone$/.test(b.textContent)) || dlg().querySelector('.rp-tbl button');
  kind.click();
  await until(() => /By turn card/.test(text(dlg())) , 60000);
  check('a kind of flop opens its turn cards, named', /By turn card/.test(text(dlg())) && /(Overcard|Blank|Flush card|Pairs)/.test(text(dlg())) && /check, /.test(text('.pt-crumbs')), text('.pt-crumbs'));
  $('.pt-crumbs button').click();
  await sleep(50);
  check('back to all flops, still there', /By kind of flop/.test(text(dlg())));
}
