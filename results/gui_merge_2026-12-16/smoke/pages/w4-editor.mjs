// W4: range editor additions: shift-click better hands, exact % and grow / shrink fill, range
// warnings, ⌘B to the library, the saved-ranges manager (new category, new range, rename, copy,
// paste, move, delete, use, export, import); the editor with EVs (EV grid, ranked fill, filter by
// edge, ⌘E).
import { pathToFileURL } from 'node:url';

export function before() {
  localStorage.setItem('theta.re.last', JSON.stringify(null));
  // A library of its own each run (settings.rangesLibrary), so earlier runs do not count.
  localStorage.setItem('theta.settings.rangesLibrary', JSON.stringify(`smoke-ranges-${Date.now().toString(36)}.json`));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, input, w, WEB } = t;
  await go('#/ranges');
  await sleep(500);
  click('Clear');
  await sleep(300);
  const canvas = $('.re-grid canvas');
  const at = (i, j, opts = {}) => canvas.dispatchEvent(new w.MouseEvent('pointerdown', { clientX: j * 40 + 10, clientY: i * 40 + 10, button: 0, bubbles: true, ...opts }));
  at(2, 2, { shiftKey: true }); // QQ + better pairs
  canvas.dispatchEvent(new w.MouseEvent('pointerup', { bubbles: true }));
  await sleep(300);
  check('shift-click: QQ+ (18 combos)', /^18 combos/.test(text('.rv-stats')), text('.rv-stats'));
  click('Clear');
  at(0, 3, { shiftKey: true }); // AJs: AJs, AQs, AKs
  canvas.dispatchEvent(new w.MouseEvent('pointerup', { bubbles: true }));
  await sleep(300);
  check('shift-click: AJs+ (12 combos)', /^12 combos/.test(text('.rv-stats')), text('.rv-stats'));
  // exact %
  const exact = $$('.re-fill input.num-in')[0];
  input(exact, '5');
  exact.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  check('exact 5%', await until(() => /5\.0% of hands/.test(text('.rv-stats')), 5000), text('.rv-stats'));
  // (Enter in a field that is refused says so: it is a press.)
  input(exact, '12,5');
  exact.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  check('Enter on 12,5 is told how to write it', /Use a point for decimals: 12\.5/.test($$('.toast-refusal').map(text).join()), $$('.toast-refusal').map(text).join());
  input(exact, '5');
  // The brush weight that is chosen, pressed again: back from the eraser, and in place of a custom one.
  const [mode, weight] = ['Mode', 'Brush weight'].map((name) => $(`.seg[aria-label="${name}"]`));
  const chosen = (seg) => text([...seg.children].find((x) => x.getAttribute('aria-checked') === 'true'));
  const custom = $('[aria-label="Custom brush weight in percent"]');
  click('Eraser', mode);
  click('100%', weight);
  check('the chosen weight again takes the brush back', chosen(mode) === 'Brush', chosen(mode));
  input(custom, '1,5');
  const had = text('.rv-stats');
  at(12, 12);
  canvas.dispatchEvent(new w.MouseEvent('pointerup', { bubbles: true }));
  check('a refused weight paints nothing, and says so', text('.rv-stats') === had && /1\.5/.test($$('.toast-refusal').map(text).join()), text('.rv-stats'));
  click('100%', weight);
  check('and takes a refused custom weight away', custom.dataset.unread === undefined && custom.value === '', custom.outerHTML);
  // grow / shrink
  click('Grow / shrink this range');
  const slider = $('input[type=range]');
  input(slider, 10);
  check('grow to 10%', await until(() => /(9|10|11)\.\d% of hands/.test(text('.rv-stats')), 5000), text('.rv-stats'));
  click('From the top');
  // warnings
  const ta = $('.re textarea');
  ta.focus();
  input(ta, 'AA, KK, AAA');
  check('range warnings', await until(() => $$('.re .rwarn li').length > 0, 5000), text('.re .rwarn'));
  ta.blur();
  // ⌘B
  document.body.focus();
  key('b', { metaKey: true }, document.body);
  await sleep(100);
  check('cmd-b focuses the saved ranges', document.activeElement?.getAttribute('aria-label') === 'Search saved ranges', document.activeElement?.outerHTML?.slice(0, 80));
  document.activeElement.blur();

  // ---- the saved-ranges manager
  click('Manage…');
  check('manager dialog', await until(() => dialog() && $('.lm', dialog()), 5000));
  const lm = () => $('.lm');
  await until(() => /Library file/.test(text('.lm-file')), 5000);
  click('New category', lm());
  await sleep(200);
  let d = dialog();
  input(d.querySelector('input'), 'Smoke');
  click('Create', d.querySelector('footer'));
  check('new category', await until(() => $$('.lm-row').some((r) => /Smoke/.test(r.textContent)), 5000));
  click('New range', lm());
  await sleep(300);
  d = dialog();
  input(d.querySelectorAll('input')[0], 'BTN open');
  input(d.querySelector('textarea'), '22+, A2s+, KTs+, ATo+');
  await sleep(400);
  click('Create', d.querySelector('footer'));
  check('new range', await until(() => $$('.lm-row').some((r) => /BTN open/.test(r.textContent)), 5000));
  check('range detail grid', await until(() => /combos/.test(text('.lm-detail')), 5000), text('.lm-detail').slice(0, 80));
  const tree = $('.lm-tree');
  tree.querySelector('.lm-row.on').dispatchEvent(new w.KeyboardEvent('keydown', { key: 'F2', bubbles: true }));
  await sleep(200);
  d = dialog();
  input(d.querySelector('input'), 'BTN open 2.5x');
  click('Rename', d.querySelector('footer'));
  check('rename (F2)', await until(() => $$('.lm-row').some((r) => /BTN open 2\.5x/.test(r.textContent)), 5000));
  tree.querySelector('.lm-row.on').dispatchEvent(new w.KeyboardEvent('keydown', { key: 'c', ctrlKey: true, bubbles: true }));
  check('copy', await until(() => /copied/.test(text('.lm')), 5000));
  tree.querySelector('.lm-row.on').dispatchEvent(new w.KeyboardEvent('keydown', { key: 'v', ctrlKey: true, bubbles: true }));
  check('paste', await until(() => $$('.lm-row').filter((r) => /BTN open 2\.5x/.test(r.textContent)).length === 2, 5000), $$('.lm-row').length);
  tree.querySelector('.lm-row.on').dispatchEvent(new w.KeyboardEvent('keydown', { key: 'ArrowUp', altKey: true, bubbles: true }));
  await sleep(500);
  check('move up (Alt+↑)', !text('.lm .err'), text('.lm .err'));
  click(/^Export (all|selected)…/, lm());
  await sleep(200);
  d = dialog();
  input(d.querySelector('input'), 'smoke-ranges-export.json');
  click('Export', d.querySelector('footer'));
  check('export', await until(() => /Exported/.test(text('.toasts')), 5000), text('.toasts'));
  click('Import…', lm());
  await sleep(200);
  d = dialog();
  input(d.querySelector('textarea'), 'smoke-ranges-export.json');
  click('Import', d.querySelector('footer'));
  await sleep(800);
  check('import', !text('.lm .err') && $$('.lm-row').length > 4, text('.lm .err') || $$('.lm-row').length);
  // delete the selected one
  tree.querySelector('.lm-row.on').dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Delete', bubbles: true }));
  await sleep(200);
  d = dialog();
  const before = $$('.lm-row').length;
  click('Delete', d.querySelector('footer'));
  check('delete', await until(() => $$('.lm-row').length < before, 5000), `${before} -> ${$$('.lm-row').length}`);
  click('Save', lm());
  check('save', await until(() => /Saved/.test(text('.lm')), 5000));
  // use a range: select a range row, Use
  const rangeRow = $$('.lm-row').find((r) => /BTN open/.test(r.textContent));
  rangeRow?.click();
  await sleep(500);
  click('Use', $('.lm-detail'));
  await sleep(500);
  closeDialogs();
  await sleep(500);
  check('use loads the range', /combos/.test(text('.rv-stats')) && !/^0 combos/.test(text('.rv-stats')), text('.rv-stats'));
  check('library list reloaded', await until(() => $$('.re .lib-item').length > 0, 5000), $$('.re .lib-item').length);

  // ---- with EVs (as a decision's range is edited)
  const { openRangeEditor } = await import(pathToFileURL(WEB + 'app/js/editor.js').href);
  const ev = Array.from({ length: 169 }, (_, k) => (k % 13) / 13 - 0.4 + Math.floor(k / 13) / 20);
  const p = openRangeEditor({ title: 'EV test', initial: null, ev, unit: { symbol: 'bb', factor: 1 } });
  await sleep(500);
  d = dialog();
  check('editor dialog with EVs', d && /EVs/.test(text(d)));
  click('EVs', $('.re-ev', d));
  await sleep(200);
  check('ev legend', $$('.heat-legend', d).length > 0);
  const ex = $('.re-fill input.num-in', d);
  input(ex, '10');
  ex.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  check('ranked fill', await until(() => /10\.0% of hands/.test(text('.rv-stats', d)), 5000), text('.rv-stats', d));
  document.dispatchEvent(new w.KeyboardEvent('keydown', { key: 'e', ctrlKey: true, bubbles: true }));
  check('filter by edge dialog (Ctrl+E)', await until(() => /Filter by edge/.test(text(dialog()?.querySelector('h2'))), 5000));
  const fd = dialog();
  input(fd.querySelector('input.num-in'), '0.2');
  await sleep(600);
  check('edge readout', /of hands/.test(text(fd)), text(fd).slice(0, 120));
  click('Use these hands', fd.querySelector('footer'));
  await sleep(400);
  check('edge applied', /combos/.test(text('.rv-stats', d)), text('.rv-stats', d));
  click('Use this range', d.querySelector('footer'));
  const got = await p;
  check('editor resolves 1326 weights', got && got.length === 1326, got?.length);
}
