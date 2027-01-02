// Hand tools (W2) on a push/fold (enumerated) 3-player hand: the four node plots, the quick graph,
// copy as CSV, export grid, the Pio export dialog and the items a push/fold hand does not have.
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, name: 'W2 push/fold', players: 3, stacks: [10, 15, 8], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', engine: 'pushfold', solver: 'auto', iterations: 300 }));
  localStorage.setItem('theta.preflop.models', JSON.stringify({ seats: {}, hero: null, trust: null }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep, input, clipboard } = t;
  const menu = async () => { closeDialogs(); click(/^Hand ▾/); return until(() => $$('.mn .mn-item').length > 0, 3000); };
  const item = (label) => $$('.mn .mn-item').find((b) => b.textContent.trim().startsWith(label));
  const open = async (label) => { await menu(); const it = item(label); check(`menu item ${label}`, it && !it.disabled, it?.title); it?.click(); await sleep(400); return dialog(); };
  const press = (label, d = dialog()) => click(label, d?.querySelector('footer') || d);

  await go('#/preflop');
  await until(() => t.button('Solve'));
  click(/^Solve/);
  check('push/fold solves', await until(() => $$('.act-btn').length > 0, 90000), text('.solve-bar'));
  await sleep(500);

  await menu();
  check('full-tree tools disabled', ['Line EV sampling…', 'Strategies…', 'Add or replace action…', 'Create postflop calculation…'].every((l) => item(l)?.disabled), ['Line EV sampling…', 'Strategies…'].map((l) => item(l)?.title).join(' / '));
  closeDialogs();
  document.body.click();

  await menu();
  item('Copy as CSV').click();
  check('copy as CSV (enumerated)', await until(() => /^Hand,(Raise|All-in|Call|Limp)[^,]*,EV/.test(clipboard.text), 10000), clipboard.text.slice(0, 40));

  let d = await open('Quick graph…');
  check('quick graph', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 2, 20000), text(d).slice(0, 160));
  const box = d.querySelector('.ht-chartbox');
  box.dispatchEvent(new t.w.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
  check('chart tooltip by keyboard', !d.querySelector('.ht-tip').hidden && /Hand EV/.test(text(d.querySelector('.ht-tip'))), text(d.querySelector('.ht-tip')));
  d.querySelector('.ht-leg')?.click();
  check('legend hides a series', d.querySelector('.ht-leg')?.getAttribute('aria-pressed') === 'false');
  closeDialogs();

  d = await open('Grid…');
  press('Export', d);
  check('grid PNG', await until(() => !dialog(), 10000));

  // The plots: the raise's range at the first decision, then after a raise (two players in).
  d = await open('Plot: range vs player equities…');
  press('Plot', d);
  check('range vs players', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 2, 30000), text(d).slice(-160));
  closeDialogs();
  d = await open('Plot: range vs hand equities…');
  press('Plot', d);
  check('range vs hands', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 3, 30000), text(d).slice(-200));
  closeDialogs();
  d = await open('Plot: range vs best response…');
  press('Plot', d);
  check('range vs best response', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 3, 30000), text(d).slice(-200));
  closeDialogs();

  const raise = $$('.act-btn').find((b) => !/^\s*Fold/.test(b.textContent));
  raise?.click();
  await until(() => $$('.line .ln-step').length >= 3, 10000);
  await sleep(800);
  d = await open('Plot: hot/cold equity…');
  press('Plot', d);
  check('hot/cold equity', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 2, 30000), text(d).slice(-200));
  closeDialogs();

  await menu();
  item('Bubble factors…').click();
  check('bubble factors dialog', await until(() => dialog() && dialog().querySelectorAll('td').length > 4, 20000), text(dialog() || document.body).slice(0, 160));
  closeDialogs();

  d = await open('To Pio…');
  press('Export', d);
  check('pio dialog answers', await until(() => /HRC Spot Export/.test(d.querySelector('textarea.ht-text')?.value || '') || !d.querySelector('.err').hidden, 20000), text(d).slice(-160));
  closeDialogs();
}
