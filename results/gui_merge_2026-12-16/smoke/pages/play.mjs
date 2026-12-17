// Play vs theta (#/play): a cash-style session of two hands with the review and history; a
// tournament match with pause and resume.
export default async function (t) {
  const { $, $$, text, go, until, check, click, sleep } = t;
  await go('#/play');
  check('setup form', await until(() => $('.play-setup'), 20000));
  $('.play-setup input[type=number]').value = 30;
  $$('.play-setup .seg button').find((b) => b.textContent === 'Live (BB ante)')?.click();
  check('live preset posts the BB ante after the blind', /posted after the blind/.test(text('.play-setup')), text('.play-setup').match(/1 bb big-blind ante[^;]*/)?.[0]);
  check('custom ante offers ante first', $$('.play-setup .seg button').some((x) => x.textContent === 'BB ante, ante first'));
  $$('.play-setup .seg button').find((b) => b.textContent === '1 s')?.click();
  click(/^Start$/);
  check('table', await until(() => $('.play-board'), 90000));
  let hands = 0;
  for (let step = 0; step < 120 && hands < 2; step++) {
    await until(() => !$('.play-thinking'), 30000);
    const next = $$('.play-actions button').find((b) => b.textContent.startsWith('Next hand'));
    if (next) { hands++; await sleep(1200); next.click(); await sleep(300); continue; }
    const b = $$('.play-actions button').find((x) => /^(Check|Call)/.test(x.textContent));
    (b || $$('.play-actions button')[0])?.click();
    await sleep(300);
  }
  check('two hands played', hands === 2, hands);
  $$('.play-side .seg button').find((b) => b.textContent === 'History')?.click();
  check('history', await until(() => $('.play-hh')?.textContent.length > 0, 10000));
  $$('.play-side .seg button').find((b) => b.textContent === 'Session')?.click();
  await sleep(500);
  check('session', /bb/.test(text('.play-side')), text('.play-side').slice(0, 80));
  click(/^New session/);
  check('new session form', await until(() => $('.play-setup'), 20000));
  $$('.play-setup .seg button').find((b) => b.textContent === 'Tournament')?.click();
  $$('.play-setup .seg button').find((b) => b.textContent === 'HU hyper')?.click();
  click(/^Start$/);
  check('tournament bar', await until(() => $('.play-tbar'), 90000));
  click(/^Pause/, $('.play-tbar'));
  check('paused', await until(() => /paused/.test(text('.play-tbar')), 20000));
  click(/^Resume/, $('.play-actions'));
  check('resumed', await until(() => !/paused/.test(text('.play-tbar')), 20000));
}
