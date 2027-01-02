// W5 tracker import: the filter builds HRC's SQL (tracker_import), the theta-tracker command, range
// warnings, bad JSON refused, pasted rows of the query become hands on the Import page.
import fs from 'node:fs';

export function before(t) {
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.tracker.offered', 'true'); // (Hidden until it has read a real database: tracker.js.)
  localStorage.setItem('theta.settings.tracker', JSON.stringify({ type: 'PT4', host: 'localhost', port: 5432, username: 'postgres', database: 'pt4_db' }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input, ROOT } = t;
  const hh = fs.readFileSync(`${ROOT}/crates/theta-api/tests/data/my_hands.txt`, 'utf8');
  const rows = hh.split(/\n\s*\n\s*\n/).filter((s) => s.trim()).map((s) => ({ handhistory: s.trim(), pokersite_id: 2 }));
  await go('#/import');
  click('From a tracker…');
  const d = await until(() => /tracker database/.test(text(dialog()?.querySelector('h2'))) && dialog(), 5000);
  check('tracker dialog', d);
  check('SQL preview', await until(() => /select/i.test(text(d.querySelector('pre[aria-label="SQL query"]'))), 8000));
  check('theta-tracker command', /theta-tracker import pt4/.test(text(d.querySelector('pre[aria-label="theta-tracker command"]'))) && /pt4_db/.test(text(d.querySelector('pre[aria-label="theta-tracker command"]'))));
  input(d.querySelector('input[aria-label="Hero cards (a range)"]'), 'QQ+,AKz');
  check('range warning', await until(() => /not range notation/.test(text(d)), 5000));
  input(d.querySelector('input[aria-label="Max. results"]'), 25);
  check('filter in the SQL', await until(() => /limit 25/.test(text(d.querySelector('pre[aria-label="SQL query"]'))), 5000), text(d.querySelector('pre[aria-label="SQL query"]')).slice(-80));
  // Beside a number that is not read there is no query and no command, however the rest is changed: never one without the limit.
  const asked = () => t.requests.filter((r) => /tracker_import/.test(r)).length;
  const before = asked();
  input(d.querySelector('input[aria-label="Min. buy-in"]'), '1,5');
  check('the query before is not left beside it', await until(() => !text(d.querySelector('pre[aria-label="SQL query"]')) && !text(d.querySelector('pre[aria-label="theta-tracker command"]')), 3000));
  input(d.querySelector('input[aria-label="Max. results"]'), 26);
  check('a refused number is said, not left out', await until(() => /Min. buy-in: Use a point for decimals: 1.5/.test(text(d.querySelector('.err'))), 3000), text(d.querySelector('.err')));
  check('no query beside it', asked() === before && !text(d.querySelector('pre[aria-label="SQL query"]')) && !text(d.querySelector('pre[aria-label="theta-tracker command"]')));
  input(d.querySelector('input[aria-label="Min. buy-in"]'), '');
  input(d.querySelector('input[aria-label="Max. results"]'), 25);
  await until(() => /limit 25/.test(text(d.querySelector('pre[aria-label="SQL query"]'))), 5000);
  const ta = d.querySelector('textarea[aria-label="Rows or hands as JSON"]');
  input(ta, '{ not json');
  click(/^Import$/, d.querySelector('footer'));
  check('bad JSON refused', await until(() => /not JSON/.test(text(dialog()?.querySelector('.err'))), 5000));
  // The rows here are Hold'em Manager 2's (handhistory, pokersite_id): switch the tracker, open again.
  click(/^Close$/, dialog().querySelector('footer'));
  check('filter remembered', await until(() => /25/.test(localStorage.getItem('theta.import.trackerFilter') || ''), 3000));
  localStorage.setItem('theta.settings.tracker', JSON.stringify({ type: 'HM2', host: 'localhost', port: 5432, username: 'postgres', database: 'hm2_db' }));
  click('From a tracker…');
  const d2 = await until(() => /tracker database/.test(text(dialog()?.querySelector('h2'))) && dialog(), 5000);
  check('HM2 command', await until(() => /theta-tracker import hem2/.test(text(d2.querySelector('pre[aria-label="theta-tracker command"]'))), 5000));
  input(d2.querySelector('textarea[aria-label="Rows or hands as JSON"]'), JSON.stringify(rows));
  click(/^Import$/, d2.querySelector('footer'));
  check('tracker rows imported', await until(() => $$('.im-hand').length === 3, 20000), $$('.im-hand').length);
  void sleep;
}
