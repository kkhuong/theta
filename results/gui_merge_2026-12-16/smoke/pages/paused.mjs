// What is paused (js/paused.js: My hands with Practice, player models) is on no page, in no menu and under no key; a saved link says so
// with a way back, what was saved stays, and a spot with a player model on it says so and can take it off. Brought back: the pages
// home, hands, w5-myhands, models, page-settings and report-advanced.
const PAUSED_WORDS = /my hands|player model|play as model|your leaks/i;
const KEPT = {
  'theta.myhands.settings': { payouts: '50,30,20', maxPush: 15 },
  'theta.preflop.models': { seats: { 0: 'nit' }, hero: null, trust: null },
  'theta.report.settings': { flops: 'quick', sizes: 'spot', accuracy: 10, cap: 20, more: { villain: 'nit' } },
};
const PAGES = ['', 'preflop', 'postflop', 'multiway', 'autosizing', 'library', 'play', 'import', 'tools', 'ranges', 'files', 'help'];
const SAYS = {
  hands: 'My hands is paused for now. Your saved hands are kept.',
  practice: 'Practice is paused for now: it deals the hands of My hands, which is paused too. Your saved hands are kept.',
  models: 'Player models are paused for now. Your saved models are kept.',
};
const RIVER = {
  board: 'Kh7d2c5s9h', pot: 6, stack: 20, oop_range: 'AA,KQs,QJs,76s,99', ip_range: 'KK,AKs,JTs,A5s,T9s', accuracy: 3,
  bets: { oop: { river: { bet: '75', raise: 'a' } }, ip: { river: { bet: '75', raise: 'a' } } },
};
const PUSH_FOLD = { stacks: [1000, 1000, 1000], small_blind: 50, big_blind: 100, ante: 0, iterations: 200 };

export async function before(t) {
  await t.setPaused({ myHands: true, playerModels: true });
  for (const [key, value] of Object.entries(KEPT)) localStorage.setItem(key, JSON.stringify(value));
}

export default async function (t) {
  const { $, $$, text, until, check, click, go, key, dialog, closeDialogs, sleep, WEB } = t;
  const { run, fs } = await import(new URL('app/js/api.js', `file://${WEB}`).href);
  // Words on the page, in its tooltips and in the names of its fields.
  const words = () => [document.body.textContent, ...$$('[title], [aria-label], [placeholder]').flatMap((x) => ['title', 'aria-label', 'placeholder'].map((a) => x.getAttribute(a) || ''))]
    .map((x) => PAUSED_WORDS.exec(x)).filter(Boolean).map((m) => m.input.slice(Math.max(0, m.index - 40), m.index + 60));
  const clean = (where) => check(`${where}: nothing of what is paused`, !words().length && !Object.keys(SAYS).some((page) => $(`a[href="#/${page}"]`)), words().join(' | '));

  for (const page of PAGES) {
    await go(`#/${page}`);
    await sleep(700);
    clean(page || 'home');
  }
  key('?', {}, document.body);
  await sleep(200);
  clean('the shortcuts');
  closeDialogs();
  key(',', { ctrlKey: true }, document.body);
  check('Settings opens', await until(() => dialog(), 5000));
  clean('Settings');
  closeDialogs();

  await go('#/tools?tool=console');
  await until(() => $$('.tl-ops option').length > 50, 8000);
  const listed = $$('.tl-ops option').map((x) => x.value);
  check('the API console leaves their operations out', listed.includes('nash') && !listed.some((x) => /^(my_hands|practice_|model_|postflop_play_as_model)/.test(x)), listed.length);

  for (const [page, says] of Object.entries(SAYS)) {
    await go(`#/${page}`);
    check(`${page}: a plain sentence and a way back`, text('main').includes(says) && $('main a[href="#/"]'), text('main'));
  }
  await go('#/');
  for (const k of ['m', 'x', 'o']) key(k, {}, document.body);
  check('their keys open nothing', location.hash === '#/', location.hash);

  const { workspace } = await fs.info();
  const open = async (file, page) => {
    localStorage.setItem('theta.app.pendingOpen', JSON.stringify({ path: `${workspace}/${file}`, kind: page, as: page }));
    await go('#/'); // (A page that is there already opens nothing.)
    await go(`#/${page}`);
  };
  const inSight = () => $$('body *').filter((x) => !x.children.length && !x.closest('[hidden], .toast')).map((x) => x.textContent).join(' ');
  const note = () => $$('.md-on').find((x) => !x.closest('[hidden]'));

  // Postflop: a saved river on which IP plays as nit.
  const { handle } = await run('postflop_solve', RIVER);
  await run('postflop_play_as_model', { handle, model: 'nit', player: 'ip', aggressor: 'ip' });
  await run('postflop_save', { handle, save: `${workspace}/modelled-river.theta`, ante: 0, ante_type: 'regular' });
  await open('modelled-river.theta', 'postflop');
  check('a river with a model says so', await until(() => /^IP plays as nit\. Player models are paused for now\./.test(text(note())), 15000), text('main').slice(0, 200));
  click('Lock', $('.sm-strip'));
  await until(() => $('.lk-model'), 5000);
  closeDialogs();
  const trust = () => $$('button, h2, h3, .sec-t, .trust-drop, [title]').filter((x) => /trust the read/i.test(`${x.textContent} ${x.title}`) && !x.closest('[hidden]'));
  check('only a model on it: no Trust the read, and the chip opens none', !trust().length && $('.lk-model button').disabled, trust().map((x) => x.outerHTML.slice(0, 120)).join(' | '));
  click('Take it off and solve again', note());
  check('and takes it off', await until(() => !note() && t.toasts.some((x) => /Model off/.test(x)), 30000), t.toasts.join(' | '));

  click('Solved with');
  await sleep(300);
  check('nothing is said of the model any more, nor of the file', /Accuracy/.test(inSight()) && !/plays as/.test(inSight()), /.{0,60}plays as.{0,60}/.exec(inSight())?.[0]);
  closeDialogs();

  // The same saved small: its strategies only, so the model goes only with a solve from the start.
  await run('postflop_save', { handle, save: `${workspace}/modelled-small.theta`, precision: 'strategy16', ante: 0, ante_type: 'regular' });
  await open('modelled-small.theta', 'postflop');
  check('a small file says how, without a button', await until(() => /Solve it again to take the model off\.$/.test(text(note())) && !note().querySelector('button'), 15000), text(note()));
  click('Solve from the start');
  check('solved from the start, it has the button', await until(() => note()?.querySelector('button'), 20000), text(note()));

  // Before the flop: a saved push or fold hand in which the first seat plays as nit.
  await run('nash', { ...PUSH_FOLD, models: { seats: { 0: 'nit' } }, save: `${workspace}/modelled-hand.theta` });
  await open('modelled-hand.theta', 'preflop');
  check('a hand with a model says so', await until(() => /plays as nit\. Player models are paused for now\./.test(text(note())), 20000), text('main').slice(0, 200));
  click('Take it off and solve again', note());
  check('and is solved without it', await until(() => !note() && $('.sm-strip .sm-card'), 30000), text('main').slice(0, 200));

  for (const [k, value] of Object.entries(KEPT)) {
    const now = JSON.parse(localStorage.getItem(k));
    check(`${k} is kept`, Object.entries(value).every(([f, v]) => JSON.stringify(now[f]) === JSON.stringify(v)), JSON.stringify(now));
  }
}
