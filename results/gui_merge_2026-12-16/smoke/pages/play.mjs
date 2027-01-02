// Play vs theta (#/play, the redesign of 2026-12-18): the new-match form (session stack and antes, match presets,
// levels by time / by hands / fixed, your own levels typed as 100/200(200), add and remove, import), then a session
// at 1s: the bet panel's controls (size chips, − / +, the field, the slider, keys, bb or chips), two hands played to
// the end, the review (decisions, the 13x13 grid, an unsettled decision shown and not graded), history and session;
// then a hyper match: the level strip, pause and resume.
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep, input, key, dialog, w } = t;
  const segBtn = (label) => $$('.pl-seg button').find((b) => b.textContent === label);
  const rows = () => $$('.pl-levels tbody tr');

  // One decision of hand 1's review is made unsettled, as theta-settled-root reports it: shown, not graded.
  const realFetch = globalThis.fetch;
  globalThis.fetch = w.fetch = async (url, init) => {
    const r = await realFetch(url, init);
    const u = typeof url === 'string' ? url : url.href;
    if (!u.endsWith('/api/play_review') || !init?.body || JSON.parse(init.body).hand !== 1) return r;
    const body = await r.json();
    const d = body.result?.decisions?.[0];
    if (d) Object.assign(d, { verdict: 'unsettled', settled: false, movement_pp: 2.5, ev_loss_bb: 0, counted_loss_bb: 0 });
    return new Response(JSON.stringify(body), { status: r.status, headers: { 'content-type': 'application/json' } });
  };

  await go('#/play');
  check('new-match form', await until(() => $('.pl-setup'), 20000));
  const deal = () => $('.pl-deal');

  // ---- session: stack and antes ----
  const stack = $('input[aria-label="Stack in bb"]');
  input(stack, '5');
  click(deal());
  check('a stack under 10bb is refused', /Stack in bb: From 10 to 200/.test(text('.pl-problem')) && $('.pl-setup'), text('.pl-problem'));
  input(stack, '30');
  check('30bb is fine', !deal().disabled);
  segBtn('Online').click();
  check('online ante: 100(25)/200(25)', text('.pl-blinds') === '100(25)/200(25)', text('.pl-blinds'));
  segBtn('Custom').click();
  const anteBb = $('input[aria-label="Ante in bb"]');
  check('custom ante fields', anteBb && !anteBb.closest('[hidden]'));
  input(anteBb, '0.5');
  segBtn('BB ante').click();
  check('custom BB ante 0.5bb: 100/200 BB ante 100', text('.pl-blinds') === '100/200 BB ante 100', text('.pl-blinds'));
  check('typing the ante kept the stack', $('input[aria-label="Stack in bb"]').value === '30');
  segBtn('Live (BB ante)').click();
  check('live: 100/200(200), custom fields hidden', text('.pl-blinds') === '100/200(200)' && !!anteBb.closest('[hidden]'), text('.pl-blinds'));

  // ---- match: presets, pace, levels ----
  segBtn('Match').click();
  await sleep(50);
  check('match: HU turbo preset', /HU SNG turbo: 1,500 chips, 19 levels/.test(text('.pl-setup')), text('.pl-note'));
  check('first 8 levels shown', rows().length === 8, rows().length);
  click('Show all 19 levels');
  check('all 19 levels', rows().length === 19, rows().length);
  segBtn('Live (BB ante)').click();
  await sleep(50);
  check('live preset: 100/200(200) first, 20,000 chips', text(rows()[0]).includes('100/200(200)') && $('input[aria-label="Starting stack in chips"]').value === '20000', text(rows()[0]));
  input($('input[aria-label="Starting stack in chips"]'), '3000');
  await sleep(50);
  check('stack in bb follows the stack', /= 15bb at level 1/.test(text('.pl-setup')) && text(rows()[0]).includes('15bb'), text(rows()[0]));
  check('times by level', text(rows()[1]).includes('0:20'), text(rows()[1]));
  segBtn('Go up by hands').click();
  check('by hands: starts at hand 1, hand 21', text(rows()[0]).includes('hand 1') && text(rows()[1]).includes('hand 21'), text(rows()[1]));
  check('changing the pace kept the typed stack', $('input[aria-label="Starting stack in chips"]').value.replace(/,/g, '') === '3000');
  segBtn('Stay the same').click();
  check('fixed blinds: one level, whole match', rows().length === 1 && /whole match/.test(text(rows()[0])), rows().length);
  segBtn('Go up by time').click();
  segBtn('Custom').click();
  const blindInputs = () => $$('.pl-levels input');
  check('custom levels are editable', blindInputs().length >= 8, blindInputs().length);
  input(blindInputs()[1], '75/');
  deal().click();
  check('half-typed blinds: marked, and Deal says so instead of dealing', blindInputs()[1].dataset.unread !== undefined && /Level 2 blinds/.test(text('.pl-problem')) && !!deal(), text('.pl-problem'));
  check('the other levels are kept', blindInputs()[0].value === '50/100(100)' && blindInputs()[2].value === '100/200(200)', blindInputs()[2].value);
  input(blindInputs()[1], '80/160(160)');
  check('typed blinds read', blindInputs()[1].dataset.unread === undefined && !deal().disabled);
  if (t.button('Show all 10 levels')) click('Show all 10 levels');
  check('all 10 custom levels shown', blindInputs().length === 10, blindInputs().length);
  const before = blindInputs().length;
  click('+ Add level');
  check('add a level', blindInputs().length === before + 1, `${before} -> ${blindInputs().length}`);
  $('button[aria-label="Remove level 1"]').click();
  check('remove a level', blindInputs().length === before && blindInputs()[0].value === '80/160(160)', blindInputs()[0]?.value);
  click('Import CSV or JSON');
  const dlg = await until(() => dialog(), 3000);
  input(dlg.querySelector('textarea'), 'sb,bb,ante,ante_type\n10,20,0,none\n20,40,40,bb');
  click('Use these levels', dlg);
  await sleep(100);
  check('imported levels', blindInputs().length === 2 && blindInputs()[1].value === '20/40(40)', blindInputs().map((x) => x.value).join(' '));

  // ---- a session at 1s ----
  segBtn('Session').click();
  segBtn('1s').click();
  click(/^Deal$/);
  check('table', await until(() => $('.pl-table') && $('.pl-actbar .pl-pass, .pl-next-hand'), 90000));
  check('level strip: hand and blinds', /Hand 1/.test(text('.pl-level')) && /100\/200\(200\)/.test(text('.pl-level')), text('.pl-level'));
  check('header: session, 30bb, theta tanks up to 1s', /Session/.test(text('.pl-bar')) && /30bb/.test(text('.pl-bar')) && /up to 1s/.test(text('.pl-bar')), text('.pl-bar'));
  check('your cards face up', $$('.pl-seat-you .pl-card:not(.pl-back)').length === 2);
  check('theta\'s cards face down', $$('.pl-seat-theta .pl-back').length === 2);

  // The bet panel (when a raise is open to you).
  if ($('.pl-bet')) {
    const chips = $$('.pl-sz');
    chips[chips.length - 1].click();
    check('a size chip selects its size', chips[chips.length - 1].getAttribute('aria-pressed') === 'true');
    const v0 = Number($('.pl-size').value);
    $('button[aria-label="Bigger"]').click();
    check('+ adds half a big blind', Math.abs(Number($('.pl-size').value) - (v0 + 0.5)) < 1e-9, `${v0} -> ${$('.pl-size').value}`);
    check('the chip is no longer selected', $$('.pl-sz').at(-1).getAttribute('aria-pressed') === 'false');
    $('button[aria-label="Smaller"]').click();
    input($('.pl-size'), '0.2');
    check('a size under the minimum: field marked, button off', $('.pl-field').classList.contains('bad') && $('.pl-submit').disabled);
    input($('.pl-size'), '3');
    check('a size in range: the button names it', !$('.pl-submit').disabled && /3bb/.test($('.pl-submit').textContent), $('.pl-submit').textContent);
    const slider = $('.pl-custom input[type=range]');
    slider.value = slider.max;
    slider.dispatchEvent(new w.Event('input', { bubbles: true }));
    check('the slider at the end is all-in', /^All-in/.test($('.pl-submit').textContent), $('.pl-submit').textContent);
    $('.pl-size').blur();
    document.body.focus();
    key('1', {}, document.body);
    check('key 1: the first chip', $$('.pl-sz')[0].getAttribute('aria-pressed') === 'true');
    $$('.pl-units button').find((b) => b.textContent === 'Chips').click();
    check('chips: the field and stacks in chips', /chips/.test(text('.pl-unit')) && !/bb/.test(text('.pl-seat-you .pl-stk')), `${text('.pl-unit')} ${text('.pl-seat-you .pl-stk')}`);
    $$('.pl-units button').find((b) => b.textContent === 'bb').click();
    check('bb again', /bb$/.test(text('.pl-seat-you .pl-stk')), text('.pl-seat-you .pl-stk'));
  }

  // Two hands to the end: check or call small bets, fold to big ones; N deals the next hand.
  let hands = 0;
  for (let step = 0; step < 160 && hands < 2; step++) {
    await until(() => !/theta to act/.test(text('.pl-actbar')), 60000);
    if ($('.pl-next-hand')) {
      hands++;
      if (hands === 2) break;
      await sleep(300);
      key('n', {}, document.body);
      await sleep(400);
      continue;
    }
    const pass = $$('.pl-pass');
    if (!pass.length) { await sleep(200); continue; }
    const chk = pass.find((b) => /^Check/.test(b.textContent));
    const call = pass.find((b) => /^Call/.test(b.textContent));
    const fold = pass.find((b) => /^Fold/.test(b.textContent));
    (chk || (call && parseFloat(call.textContent.replace('Call', '')) <= 3 ? call : fold || call)).click();
    await sleep(300);
  }
  check('two hands played', hands === 2, hands);
  check('the hand\'s result', /You (won|lost)|Split pot/.test(text('.pl-actbar')), text('.pl-actbar'));

  // Review, history, session.
  check('review of hand 2', await until(() => /Hand 2/.test(text('.pl-rhead')), 15000), text('.pl-rhead'));
  $('button[aria-label="Previous hand"]').click();
  check('review of hand 1', await until(() => /Hand 1/.test(text('.pl-rhead')) && $('.pl-dec'), 15000), text('.pl-rhead'));
  $$('.pl-dec')[0].click();
  await until(() => $('.pl-dec.on'), 3000);
  check('an unsettled decision: shown, not graded', /Unsettled/.test(text('.pl-dec.on')) && /not graded/.test(text('.pl-unsettled')) && !/−/.test(text($$('.pl-dec.on .num')[0] || '')), text('.pl-detail').slice(0, 120));
  check('its numbers are still shown', $$('.pl-acts tbody tr').length >= 2 && $$('.pl-grid .pl-cell').length === 169);
  check('no best action named on an unsettled decision', !/· best/.test(text('.pl-acts')), text('.pl-acts'));
  $$('.pl-tabs button').find((b) => b.textContent === 'History').click();
  check('history', await until(() => /Hold'em/.test(text('.pl-hh')), 10000), text('.pl-hh').slice(0, 60));
  $$('.pl-tabs button').find((b) => b.textContent === 'Session').click();
  check('session', await until(() => /Hands/.test(text('.pl-kv')) && /Blinds 100\/200\(200\)/.test(text('.pl-side')), 5000), text('.pl-side').slice(0, 120));

  // ---- a hyper match: level strip, pause, resume ----
  click(/^New session$/, $('.pl-bar'));
  const end = await until(() => dialog(), 3000);
  if (end) click('End it', end);
  check('new-match form again', await until(() => $('.pl-setup'), 20000));
  segBtn('Match').click();
  segBtn('HU hyper').click();
  click(/^Deal$/);
  check('match table', await until(() => $('.pl-table') && $('.pl-actbar .pl-pass, .pl-next-hand'), 90000));
  check('level strip: level 1 10/20, next 15/30, a clock', /Level 1 10\/20/.test(text('.pl-level')) && /Next 15\/30/.test(text('.pl-level')) && /\d+:\d\d/.test(text('.pl-clock')), text('.pl-level'));
  check('header: match, 500 chips', /Match/.test(text('.pl-bar')) && /500 chips/.test(text('.pl-bar')), text('.pl-bar'));
  click('Pause', $('.pl-level'));
  check('paused', await until(() => /Paused/.test(text('.pl-actbar')), 20000), text('.pl-actbar'));
  click('Resume', $('.pl-actbar'));
  check('resumed', await until(() => !/Paused/.test(text('.pl-actbar')) && /Pause/.test(text('.pl-level')), 20000), text('.pl-actbar'));
}
