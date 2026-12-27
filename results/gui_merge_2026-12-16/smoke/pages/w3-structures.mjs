// W3: structures in the preflop form: Pick a structure (filter, select, use), Save as (custom
// library), pick the saved one again, Load from a file (HRC's JSON), Clear; then a push/fold ICM
// spot with the picked payouts is solved.
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ anteMode: 'bb', ante: 1, preset: null, players: 3, stacks: [12, 20, 8], model: 'icm', left: 3, payouts: '', engine: 'pushfold', bountyMode: 'none' }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, sleep, input, SERVER } = t;
  const info = await fetch(SERVER + 'api/fs/info').then((r) => r.json());
  const sep = info.separator || '/';
  const file = `${info.workspace}${sep}smoke-structure.json`;
  await fetch(`${SERVER}api/fs/upload?path=${encodeURIComponent(file)}&overwrite=1`, { method: 'POST', body: JSON.stringify({ name: 'Smoke 3', prizes: { 1: 60, 2: 25, 3: 15 } }) });
  // a fresh structures library for this run
  const lib = `${info.workspace}${sep}theta-structures.json`;
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const payouts = () => $$('.pane-l input').find((x) => x.getAttribute('aria-label') === 'Payouts');
  const menu = async (item) => { $$('.pane-l button').find((b) => /^Structure/.test(b.textContent)).click(); await sleep(100); click(item, $('.mn')); await sleep(300); };
  await menu('Pick a structure…');
  check('picker opens', await until(() => dialog() && $$('.lm-row', dialog()).length > 0, 10000));
  const filter = dialog().querySelector('input[type=search]');
  input(filter, '50/30/20');
  await sleep(200);
  const item = $$('.lm-row', dialog()).find((b) => /50\/30\/20/.test(b.textContent));
  check('filter finds 50/30/20', item, $$('.lm-row', dialog()).length);
  item?.click();
  await sleep(100);
  check('detail line', /50/.test(text(dialog().querySelector('[role=status]'))), text(dialog().querySelector('[role=status]')));
  click('Use this structure', dialog().querySelector('footer'));
  check('payouts from the structure', await until(() => payouts()?.value === '50, 30, 20', 5000), payouts()?.value);
  check('structure named', /50\/30\/20/.test(text('.pane-l')));
  // save it as a custom structure, then find it under Custom
  await menu('Save the structure as…');
  input(dialog().querySelector('input'), 'Smoke/Three paid');
  click('Save', dialog().querySelector('footer'));
  await sleep(800);
  const st = await fetch(`${SERVER}api/fs/stat?path=${encodeURIComponent(lib)}`).then((r) => r.json());
  check('saved to the library', st.exists, JSON.stringify(st).slice(0, 100));
  await menu('Pick a structure…');
  await until(() => dialog() && $$('.lm-row', dialog()).length > 0, 10000);
  input(dialog().querySelector('input[type=search]'), 'Three paid');
  await sleep(200);
  check('custom structure listed', $$('.lm-row', dialog()).some((b) => /Three paid/.test(b.textContent)), $$('.lm-row', dialog()).map((b) => b.textContent).join('|'));
  click('Cancel', dialog().querySelector('footer'));
  await sleep(200);
  // load from a file
  await menu('Load from a file…');
  input(dialog().querySelector('input'), 'smoke-structure.json');
  click('Load', dialog().querySelector('footer'));
  check('loaded from file', await until(() => payouts()?.value === '60, 25, 15', 10000), payouts()?.value);
  click('Solve');
  await until(() => $$('.act-btn').length > 0 || text('.solve-bar .err'), 60000);
  check('solve with the structure', $$('.act-btn').length > 0, text('.solve-bar .err'));
  // clear
  await menu('Clear the structure');
  click('Clear', dialog().querySelector('footer'));
  check('cleared', await until(() => payouts()?.value === '', 5000), payouts()?.value);
}
