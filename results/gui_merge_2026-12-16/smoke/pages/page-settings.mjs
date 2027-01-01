// The Advanced sections of the smaller pages (js/pageadvanced.js): My hands, Play, Auto sizes and Play as model, a bonus on an
// action, "Nutted" in Study, Settings > This computer.
const FORM = { anteType: 'none', model: 'chip', board: 'Kh7d2c5s9h', pot: 6, stack: 20, preset: null, bunching: 'none', bets: { flop: ['33', 'a'], turn: ['66', 'a'], river: ['75,a', 'a'] }, cap: 2, oop: 'AA,KQs,QJs,76s,99', ip: 'KK,AKs,JTs,A5s,T9s', oopPos: 'BB', ipPos: 'BTN', accuracyV: 3 };
export async function before(t) {
  await t.setPaused({ myHands: false, playerModels: false });
  localStorage.setItem('theta.postflop.form', JSON.stringify(FORM));
  localStorage.setItem('theta.postflop.simView', 'false');
}
export default async function (t) {
  const { $, $$, text, until, check, click, sleep, go, dialog, closeDialogs } = t;
  const put = (el, v) => { el.value = v; el.dispatchEvent(new t.w.Event('input', { bubbles: true })); };
  const pick = (el, v) => { el.value = v; el.dispatchEvent(new t.w.Event('change', { bubbles: true })); };
  const get = (k) => JSON.parse(localStorage.getItem(`theta.${k}`));
  await go('#/hands');
  await until(() => $('.adv'), 8000);
  put($('input[aria-label="Accuracy of the flops (% of the pot)"]'), '3');
  check('My hands: kept, closed', get('myhands.settings').more.accuracy === 3 && !$('.adv').open && /1 changed/.test(text('.adv summary')), JSON.stringify(get('myhands.settings')));
  const box = $$('label.chk input').find((x) => /Solve heads-up flops/.test(x.parentNode.textContent));
  box.click();
  check('My hands: without flops its settings say so', $('input[aria-label="Most iterations"]').disabled && /1 without effect/.test(text('.adv summary')), text('.adv summary'));
  box.click();

  await go('#/play');
  await until(() => $('.pl-deal') && $('.adv'), 8000);
  pick($('select[aria-label="Each deck twice"]'), 'on');
  check('Play: kept with the form', get('play.form').more.duplicate === 'on', JSON.stringify(get('play.form').more));

  await go('#/autosizing');
  await until(() => $('.as-col .adv'), 8000);
  put($('input[aria-label="Rounds"]'), '20');
  click('Run');
  await until(() => /at most 10/.test(text('.err.small')), 3000);
  check('Auto sizes: a mistake is named and its section opened', /at most 10/.test(text('.err.small')) && $('.adv').open, text('.err.small'));

  await go('#/postflop');
  await until(() => $('.solve-bar .btn.primary'), 8000);
  $('.solve-bar .btn.primary').click();
  await until(() => $$('button').some((b) => b.textContent.trim() === 'Bonus…'), 30000);
  check('Play as model has its own Advanced', await until(() => $('.md-play .adv'), 5000));
  const freq = () => text('.act-btns') || $$('.act-btn').map((x) => x.textContent).join(' ');
  const before = freq();
  click('Bonus…');
  await until(() => dialog(), 3000);
  put(dialog().querySelectorAll('input[type=number]')[1], '3');
  click('Set and solve again', dialog());
  await until(() => $$('p').some((p) => /1 decision has a bonus/.test(p.textContent)), 30000);
  check('a bonus: solved again and said', $$('p').some((p) => /1 decision has a bonus: not an equilibrium/.test(p.textContent)) && freq() !== before, `${before} -> ${freq()}`);
  await until(() => $('select[aria-label="Nutted from this equity"]'), 10000);
  pick($('select[aria-label="Nutted from this equity"]'), '0.8');
  await sleep(800);
  check('Study: nutted from 80%', $('select[aria-label="Nutted from this equity"]')?.value === '0.8' && get('study.nut') === 0.8);
  closeDialogs();

  t.w.document.dispatchEvent(new t.w.KeyboardEvent('keydown', { key: ',', ctrlKey: true, bubbles: true }));
  await until(() => dialog(), 5000);
  if (dialog()) {
    await until(() => /(Measured|built-in choices)/.test(text('[data-section="tune"]')), 5000);
    check('Settings: This computer', /(Measured|built-in choices)/.test(text('[data-section="tune"] [role="status"]')) && dialog().querySelectorAll('[data-section="tune"] tbody tr').length > 5, text('[data-section="tune"]').slice(0, 160));
  } else check('Settings: This computer', false, 'the dialog did not open');
}
