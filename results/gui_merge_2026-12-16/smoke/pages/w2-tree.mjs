// Hand tools (W2) that change a full-tree (Monte Carlo) hand: solve selected branch, add or
// replace action, change postflop abstraction, add postflop strategy data, create a postflop
// calculation (solved on the page).
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, name: 'W2 tree', players: 3, stacks: [15, 15, 15], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', engine: 'full', solver: 'auto', openSize: 2.2, threeBet: 3, postflop: true, geo: 66, samples: 200000, targetCi: '' }));
  localStorage.setItem('theta.preflop.models', JSON.stringify({ seats: {}, hero: null, trust: null }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep, input } = t;
  const menu = async () => { closeDialogs(); click(/^Hand ▾/); return until(() => $$('.mn .mn-item').length > 0, 3000); };
  const item = (label) => $$('.mn .mn-item').find((b) => b.textContent.trim().startsWith(label));
  const open = async (label) => { await menu(); const it = item(label); check(`menu item ${label}`, it && !it.disabled, it?.title); it?.click(); await sleep(500); return dialog(); };
  const press = (label, d = dialog()) => click(label, d?.querySelector('footer') || d);
  const stopShown = () => $$('.solve-bar button').some((b) => /^Stop/.test(b.textContent.trim()) && !b.hidden);
  const settled = () => until(() => $$('.act-btn').length > 0 && !stopShown() && !$('dialog.ht-run'), 300000);

  await go('#/preflop');
  await until(() => t.button('Solve'));
  click(/^Solve/);
  check('full tree solves', await settled(), text('.solve-bar'));
  // BU raises: SB's decision.
  $$('.act-btn').find((b) => /Raise/.test(b.textContent))?.click();
  check('walked to SB', await until(() => $$('.line .ln-step').length >= 3, 15000), text('.line'));
  await sleep(800);

  let d = await open('Solve selected branch…');
  input(d.querySelectorAll('input.num-in')[0], 0.05);
  press('Run', d);
  check('branch sampled', await until(() => !dialog() && !$('dialog.ht-run'), 120000) && await settled(), text(dialog() || document.body).slice(0, 120));
  await sleep(500);

  const before = $$('.act-btn').length;
  d = await open('Add or replace action…');
  const sizing = [...d.querySelectorAll('input[type=text]')].find((x) => x.getAttribute('aria-label') === 'Sizing');
  // A sizing that is not read leaves no chips of its first digits, and no branch is made of it.
  input(sizing, '2');
  input(sizing, '2,5bb');
  check('a sizing that is not read leaves no chips', sizing.dataset.unread && d.querySelector('input.num-in').value === '', d.querySelector('input.num-in').value);
  press('Create branch', d);
  await sleep(300);
  check('no branch of a sizing that is not read', dialog() === d && sizing.value === '2,5bb', text(d).slice(-200));
  input(sizing, '4x');
  check('sizing fills chips', Number([...d.querySelectorAll('input.num-in')][0].value) > 0, [...d.querySelectorAll('input.num-in')][0].value);
  press('Create branch', d);
  check('branch added', await until(() => !dialog() && !$('dialog.ht-run') && $$('.act-btn').length > before, 120000), `${before} -> ${$$('.act-btn').length} ${text(dialog() || document.body).slice(0, 120)}`);
  await sleep(500);

  d = await open('Change postflop abstraction…');
  check('abstraction dialog', await until(() => d.querySelectorAll('select').length === 3, 30000), text(d).slice(0, 160));
  const flop = d.querySelectorAll('select')[0];
  const other = [...flop.options].find((o) => !/now/.test(o.textContent) && Number(o.value) < 1024);
  input(flop, other.value);
  check('abstraction effect', await until(() => /Decisions reset/i.test(text(d)), 30000), text(d).slice(-200));
  press('Reset and apply', d);
  check('abstraction applied', await until(() => !dialog() && $$('.act-btn').length > 0, 120000), text(dialog() || document.body).slice(0, 160));
  await sleep(800);

  d = await open('Add postflop strategy data…');
  const convert = [...(d?.querySelectorAll('footer button') || [])].find((b) => /Convert/.test(b.textContent));
  if (convert) {
    convert.click();
    check('postflop data added', await until(() => !dialog() && $$('.act-btn').length > 0, 180000), text(dialog() || document.body).slice(0, 160));
  } else {
    check('nothing to convert said', /Nothing to do/.test(text(d)), text(d));
    closeDialogs();
  }
  await sleep(800);

  d = await open('Create postflop calculation…');
  check('postflop target found', await until(() => /Starts on the flop/.test(text(d)), 30000), text(d).slice(0, 240));
  input(d.querySelector('.ht-board input'), 'Kh7d2c');
  for (const s of d.querySelectorAll('select[aria-label$="abstraction"]')) input(s, 'relaxed');
  click('Show ranges', d.querySelector('footer'));
  check('ranges derived', await until(() => d.querySelectorAll('.ht-ranges textarea').length >= 2, 120000), text(d).slice(-240));
  input([...d.querySelectorAll('input.num-in')].find((x) => /Samples/.test(x.getAttribute('aria-label') || '')), 0.05);
  press('Create and solve', d);
  check('postflop calculation solved', await until(() => !dialog() && /flop/i.test(text(".line")) && $$('.act-btn').length > 0 && !stopShown(), 300000), `${text('.line')} | ${text('.solve-bar').slice(0, 120)}`);
}
