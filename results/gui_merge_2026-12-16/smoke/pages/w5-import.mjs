// W5 import: hand histories pasted and picked in the theta folder (import_hands), the tournaments
// and hands tables (sort, filters, keys), Show history, Quick analyze (review_hands: verdicts,
// EQDiff, the per-hand Nash grid with the hero's hand pinned), Open in Preflop (handoff.spot).
import fs from 'node:fs';
import { pathToFileURL } from 'node:url';

export function before(t) {
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, w, input, ROOT, WEB } = t;
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8');
  await go('#/import');
  check('import page', await until(() => /No hands yet/.test(text('main')), 5000), text('main').slice(0, 80));
  // Pasted text
  input($('textarea[aria-label="Pasted hand histories"]'), hh);
  click('Import the pasted text');
  check('pasted hands imported', await until(() => $$('.im-hand').length === 3, 20000), $$('.im-hand').length);
  check('tournament row', $$('.im-tour').length === 1 && /4000000001/.test(text('.im-tour')), text('.im-tours'));
  check('import log', /3 hands imported/.test($('.im-log').textContent));
  // The same file from the theta folder (picker): the tournament now has 6 hands.
  click('Theta folder…');
  const d = await until(() => dialog()?.querySelector('.fb-row'), 8000);
  check('theta folder picker', d);
  [...dialog().querySelectorAll('.fb-row')].find((r) => r.textContent.includes('my_hands.txt'))?.click();
  click(/^Open$/, dialog().querySelector('footer'));
  check('file imported by path', await until(() => $$('.im-hand').length === 6, 20000), $$('.im-hand').length);
  // Filters and sort
  const all = $$('.im-hand').length;
  $('.im-filters input[type=checkbox]').checked = true;
  $('.im-filters input[type=checkbox]').dispatchEvent(new w.Event('change'));
  await sleep(100);
  check('push or fold filter', $$('.im-hand').length <= all, $$('.im-hand').length);
  $('.im-filters input[type=checkbox]').checked = false;
  $('.im-filters input[type=checkbox]').dispatchEvent(new w.Event('change'));
  input($('.im-filters input[type=search]'), 'KJo');
  await sleep(100);
  check('text filter', $$('.im-hand').length === 2, $$('.im-hand').length);
  input($('.im-filters input[type=search]'), '');
  const posSel = $('.im-filters select[aria-label="Position"]');
  posSel.value = 'BB'; posSel.dispatchEvent(new w.Event('change'));
  await sleep(100);
  check('position filter', $$('.im-hand').length >= 1 && $$('.im-hand').length < all, $$('.im-hand').length);
  posSel.value = ''; posSel.dispatchEvent(new w.Event('change'));
  const th = $$('.im-hands th').find((x) => x.textContent === 'Players');
  th.click(); await sleep(50);
  check('sort by a column', $('.im-hands th[aria-sort="descending"]')?.textContent === 'Players');
  // Keys in the list
  $('.im-hands-wrap').focus();
  const first = $('.im-hand.on')?.dataset.n;
  key('ArrowDown', {}, $('.im-hands-wrap'));
  await sleep(50);
  check('arrow moves', $('.im-hand.on')?.dataset.n !== first);
  key('h', {}, $('.im-hands-wrap'));
  check('show history (H)', await until(() => /PokerStars Hand/.test(text(dialog())), 3000));
  closeDialogs();
  // Quick analyze
  key('a', { altKey: true }, document.body);
  const qa = await until(() => /Quick analyze/.test(text(dialog()?.querySelector('h2'))) && dialog(), 3000);
  check('quick analyze dialog (⌥A)', qa);
  input(qa.querySelector('input[aria-label="Max effective BB"]'), 25);
  input(qa.querySelector('input[aria-label="EQDiff% mistake"]'), 0.5);
  click(/^Analyze$/, qa.querySelector('footer'));
  check('mistake above warning refused', await until(() => /mistake must not be above/.test(text(dialog()?.querySelector('.err'))), 3000));
  input(dialog().querySelector('input[aria-label="EQDiff% mistake"]'), -0.2);
  click(/^Analyze$/, dialog().querySelector('footer'));
  check('verdicts', await until(() => $$('.im-v').length > 0 && /analyzed/.test(text('main')), 60000), text('.im-center p').slice(0, 160));
  check('tournament mistakes column', /\d+ \/ \d+/.test(text('.im-tour')), text('.im-tour'));
  const resSel = $('.im-filters select[aria-label="Result"]');
  resSel.value = 'flagged'; resSel.dispatchEvent(new w.Event('change'));
  await sleep(100);
  check('result filter: flagged', $$('.im-hand').length >= 1 && $$('.im-hand').length < 6, $$('.im-hand').length);
  $$('.im-hand')[0].click();
  check('verdict in the detail', await until(() => /Nash range/.test(text('.pane-r')) && /EQDiff/.test(text('.pane-r')), 5000), text('.pane-r').slice(0, 200));
  check('nash grid with the hero pinned', await until(() => $('.pane-r .rv canvas') && /pinned/.test(text('.pane-r')), 30000), text('.pane-r').slice(-200));
  // Open in Preflop: the spot goes to the form
  const ui = await import(pathToFileURL(`${WEB}app/js/ui.js`).href);
  click('Open in Preflop', $('.pane-r'));
  const spot = ui.handoff.spot;
  check('handoff.spot set', spot?.nash?.stacks?.length >= 2 && spot.name && spot.nash.equity?.payouts?.length === 3, JSON.stringify(spot)?.slice(0, 200));
  check('went to Preflop', /preflop/.test(location.hash));
}
