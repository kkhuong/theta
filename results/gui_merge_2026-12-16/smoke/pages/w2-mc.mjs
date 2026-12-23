// Hand tools (W2) on a full-tree (Monte Carlo) 3-player hand: the Hand ▾ menu, Save (viewer,
// setup, download, rename), Export (CSV, grid PNG / HTML, range, strategies, Pio, self-play
// histories), Analyse (quick graph, line EV sampling, bunching), hand history.
import fs from 'node:fs';

export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  // menu.js tests `instanceof Element`; the harness does not put Element on the global object.
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, name: 'W2 smoke', players: 3, stacks: [15, 15, 15], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', engine: 'full', solver: 'auto', openSize: 2.2, threeBet: 3, postflop: true, geo: 66, samples: 300000, targetCi: '' }));
  localStorage.setItem('theta.preflop.models', JSON.stringify({ seats: {}, hero: null, trust: null }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep, input, clipboard, ROOT, requests } = t;
  const menu = async () => { closeDialogs(); click(/^Hand ▾/); return until(() => $$('.mn .mn-item').length > 0, 3000); };
  const item = (label) => $$('.mn .mn-item').find((b) => b.textContent.trim().startsWith(label));
  const open = async (label) => { await menu(); const it = item(label); check(`menu item ${label}`, it && !it.disabled, it?.title); it?.click(); await sleep(400); return dialog(); };
  const press = (label, d = dialog()) => click(label, d?.querySelector('footer') || d);

  await go('#/preflop');
  await until(() => t.button('Solve'));
  click(/^Solve/);
  const stopShown = () => $$('.solve-bar button').some((b) => /^Stop/.test(b.textContent.trim()) && !b.hidden);
  check('full tree solves', await until(() => $$('.act-btn').length > 0 && !stopShown(), 300000), text('.solve-bar'));
  await sleep(800);

  await menu();
  const labels = $$('.mn .mn-item').map((b) => b.textContent.trim());
  check('Hand menu groups', ['Save', 'Export', 'Analyse', 'Postflop', 'Tree'].every((g) => $$('.mn .mn-group').some((x) => x.textContent === g)), $$('.mn .mn-group').map((x) => x.textContent).join(','));
  check('Hand menu items', labels.length >= 20, labels.join(' | '));
  check('plots disabled on a full tree', item('Plot: range vs player')?.disabled, item('Plot: range vs player')?.title);
  closeDialogs();
  document.body.click();

  // Copy as CSV
  await menu();
  item('Copy as CSV').click();
  check('copy as CSV', await until(() => /^Hand,Played,EV/.test(clipboard.text), 10000), clipboard.text.slice(0, 40));

  // Grid: PNG download, then HTML
  let d = await open('Grid…');
  check('grid dialog', d && /Export grid/.test(text(d)));
  press('Export', d);
  check('grid PNG exported', await until(() => !dialog(), 10000), text(dialog() || document.body).slice(0, 80));
  d = await open('Grid…');
  d.querySelectorAll('.seg button')[1].click();
  press('Export', d);
  check('grid HTML exported', await until(() => !dialog(), 15000));

  // Range: HTML with preview
  d = await open('Range…');
  press('Export', d);
  check('range preview', await until(() => d.querySelector('iframe.ht-preview') && d.querySelector('textarea.ht-text')?.value.includes('<html'), 15000));
  closeDialogs();

  // Strategies as a job, written in the theta folder
  d = await open('Strategies…');
  const outBtns = d.querySelectorAll('.ht-out .seg button');
  outBtns[1].click();
  const nameIn = d.querySelector('.ht-out input');
  input(nameIn, 'w2-strategies.zip');
  press('Export', d);
  check('strategies exported', await until(() => /Exported \d+ decision/.test(text(d)), 120000), text(d).slice(-160));
  closeDialogs();

  // Pio: list the spots, export one
  d = await open('To Pio…');
  click('List every spot', d);
  check('pio spots listed', await until(() => d.querySelectorAll('.ht-scroll tbody tr').length > 0, 60000), text(d).slice(-200));
  d.querySelector('.ht-scroll tbody tr button')?.click();
  check('pio export text', await until(() => /HRC Spot Export/.test(d.querySelector('textarea.ht-text')?.value || ''), 30000));
  closeDialogs();

  // Self-play hand histories: three samples, then 1000 hands
  d = await open('Self-play hand histories…');
  click('Show three sample hands', d);
  check('three sample hands', await until(() => /PokerStars Hand/.test(d.querySelector('textarea.ht-text')?.value || ''), 30000));
  input(d.querySelectorAll('input[type=number]')[0], 1000);
  input(d.querySelectorAll('input[type=number]')[1], 500);
  press('Generate', d);
  check('histories generated', await until(() => /Wrote [\d,]+ hands/.test(text(d)), 120000), text(d).slice(-160));
  closeDialogs();

  // Quick graph
  d = await open('Quick graph…');
  check('quick graph drawn', await until(() => d.querySelectorAll('svg.ht-svg path.ht-line').length >= 1, 20000), text(d).slice(0, 200));
  closeDialogs();

  // Line EV sampling (5000 hands) and bunching (20000 samples)
  d = await open('Line EV sampling…');
  const hands = [...d.querySelectorAll('input[type=number]')].find((x) => x.getAttribute('aria-label') === 'Hands');
  input(hands, 5000);
  click('Start sampling', d);
  check('line EV results', await until(() => /overall/.test(text(d.querySelector('.ht-results'))) && /PFR/.test(text(d)), 120000), text(d).slice(-200));
  d.querySelectorAll('.seg button')[1].click();
  await sleep(300);
  const samples = [...d.querySelectorAll('input[type=number]')].find((x) => x.getAttribute('aria-label') === 'Samples');
  input(samples, 20000);
  click('Run sampling', d);
  check('bunching table and charts', await until(() => d.querySelectorAll('.ht-chartcard svg').length === 2 && /Start of the hand/.test(text(d)), 120000), text(d).slice(-200));
  closeDialogs();

  // Bubble factors (the Tools page's dialog)
  await menu();
  check('bubble factors item', item('Bubble factors…') && !item('Bubble factors…').disabled);
  closeDialogs();
  document.body.click();

  // Save: viewer, setup, download, rename
  d = await open('Viewer save (.hrcv)…');
  input(d.querySelector('input'), 'w2/smoke-viewer.hrcv');
  press('Save', d);
  check('viewer saved', await until(() => !dialog() && requests.some((r) => /live\/.*\/save/.test(r)), 20000));
  d = await open('Setup (.json)…');
  input(d.querySelector('input'), 'w2/smoke-setup.json');
  press('Save', d);
  check('setup saved', await until(() => !dialog(), 20000));
  await menu();
  item('Download to this computer').click();
  check('download', await until(() => requests.some((r) => /out-/.test(r) || /fs\/mkdir/.test(r)), 20000));
  d = await open('Rename…');
  input(d.querySelector('input'), 'W2 renamed');
  press('Rename', d);
  check('renamed', await until(() => /W2 renamed/.test(text('.line')), 15000), text('.line'));

  // Hand history: attach one
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8').split(/\n\s*\n/)[0];
  d = await open('Hand history…');
  click('Attach / replace', d);
  await sleep(300);
  const att = dialog();
  input(att.querySelector('textarea'), hh);
  press('Attach', att);
  check('history attached', await until(() => d.querySelector('.ht-hhtext') && /Hand #|PokerStars/.test(text(d.querySelector('.ht-hhtext'))), 15000), text(d).slice(0, 200));
  closeDialogs();

  // The tools' keys on the page: Alt+Shift+E export strategies, Alt+Shift+A add or replace action.
  t.key('E', { altKey: true, shiftKey: true, code: 'KeyE' }, document.body);
  check('Alt+Shift+E opens Export strategies', await until(() => /Export strategies/.test(text(dialog()?.querySelector('h2') || document.createElement('i'))), 5000));
  closeDialogs();
  t.key('A', { altKey: true, shiftKey: true, code: 'KeyA' }, document.body);
  check('Alt+Shift+A opens Add or replace action', await until(() => /Add or replace action/.test(text(dialog()?.querySelector('h2') || document.createElement('i'))), 5000));
  closeDialogs();
}
