// W3: the betting tree of a full tree: Engine (enumerated / Monte Carlo, samples, CI, iterations),
// HRC's simple and advanced preflop trees with live sizing checks, max players, check nodes,
// postflop simple / advanced tables, abstraction by class, Preview (tree, counts, memory), HRC's
// settings files (save and load), all settings as JSON, a scripted tree with its settings; an
// enumerated advanced tree and a Monte Carlo simple tree (1M samples) are solved.
import fs from 'node:fs';
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element;
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ preset: null, players: 3, stacks: [15, 12, 18], model: 'chip', left: 3, payouts: '', engine: 'full', bountyMode: 'none', anteMode: 'none', ante: 0, samples: 1000000, solver: 'auto', postflop: false }));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, sleep, input, SERVER, ROOT } = t;
  const info = await fetch(SERVER + 'api/fs/info').then((r) => r.json());
  const sep = info.separator || '/';
  await fetch(`${SERVER}api/fs/upload?path=${encodeURIComponent(`${info.workspace}${sep}smoke-tree.js`)}&overwrite=1`, { method: 'POST', body: fs.readFileSync(`${ROOT}/crates/theta-script/tests/scripts/positions.js`, 'utf8') });
  await go('#/preflop');
  await until(() => t.button('Solve'));
  const errText = () => { const e = $('.solve-bar .err'); return e && !e.hidden ? text(e) : ''; };
  /** Solve and wait for the end: the Solve button is disabled while it runs. */
  async function solve(ms) {
    const b = t.button('Solve');
    b.click();
    await until(() => b.disabled || errText(), 15000);
    await until(() => !b.disabled || errText(), ms);
    await sleep(800);
    return !errText() && t.$$('.act-btn').length > 0;
  }
  const details = (re) => $$('.pane-l details').find((d) => re.test(d.querySelector('summary').textContent));
  const sel = (label, root = $('.pane-l')) => $$('select', root).find((s) => s.getAttribute('aria-label') === label);
  const inp = (label, root = $('.pane-l')) => $$('input', root).find((s) => s.getAttribute('aria-label') === label);
  // engine
  details(/^Engine/).open = true;
  check('engine shows Monte Carlo samples', sel('Samples') && inp('Stop at CI'));
  input(sel('Engine'), 'enumerated');
  await sleep(300);
  check('enumerated shows iterations', inp('Iterations'));
  // betting tree
  const bt = () => details(/^Betting tree/);
  check('betting tree section', await until(() => bt() && sel('Preflop tree', bt()), 10000));
  bt().open = true;
  input(sel('Preflop tree', bt()), 'general');
  await sleep(300);
  const open = inp('Opens: General', bt());
  check('advanced sizes shown', open && open.value === '2.3bb + 1.0bb', open?.value);
  input(open, '2.5bb');
  input(inp('3-bets: In position', bt()), 'banana');
  check('bad sizing flagged', await until(() => /not a sizing/.test(text(bt())), 5000));
  click('Solve');
  check('solve refuses a bad sizing', await until(() => /3-bets: In position: Not a sizing/.test(errText()), 10000), errText());
  input(inp('3-bets: In position', bt()), '3x');
  check('notation shown', await until(() => /= 3\.0x|^$/.test(text(inp('3-bets: In position', bt()).parentElement.querySelector('.sz-note'))), 5000));
  input(sel('Check nodes', bt()), 'check_down');
  input(inp('Max players per pot', bt()), '2');
  await sleep(300);
  check('enumerated advanced tree solves', await solve(120000), `${errText()} acts=${$$('.act-btn').length} btn=${t.button('Solve')?.outerHTML.slice(0, 120)}`);
  check('summary: full tree, exact', /full tree \(exact\)/.test(text('.pane-r')), text('.pane-r').match(/\d-handed[^]{0,120}/)?.[0]);
  // simple tree, Monte Carlo, postflop simple + classes
  input(sel('Engine'), 'monte_carlo');
  await sleep(400);
  input(sel('Preflop tree', bt()), 'simple');
  await sleep(300);
  check('simple sizes', inp('Open sizing', bt()));
  input(inp('Open sizing', bt()), '2.2bb');
  input(sel('Betting after the flop', bt()), 'basic');
  await sleep(300);
  check('postflop simple table', /Geo Size/.test(text(bt())) && /Final Betting Round/i.test(text(bt())), text(bt()).slice(0, 80));
  $$('label.check', bt()).find((l) => /preflop class/.test(l.textContent)).querySelector('input').click();
  await sleep(300);
  input(sel('Betting after the flop', bt()), 'general');
  await sleep(300);
  check('postflop advanced table', /Flop Bet/.test(text(bt())) && /Low SPR/.test(text(bt())));
  // preview
  click('Preview tree', bt());
  check('preview counts', await until(() => /Decisions in total/.test(text(dialog())) && /Memory needed/.test(text(dialog())), 60000), text(dialog()).slice(0, 160));
  const first = dialog().querySelector('.bt-tree details');
  if (first) { first.open = true; first.dispatchEvent(new t.w.Event('toggle')); await sleep(100); }
  check('preview tree expands', !first || first.querySelectorAll('li').length > 0);
  closeDialogs();
  // settings files: save preflop and postflop, load them back
  const fileMenu = async (item, name) => {
    $$('button', bt()).find((b) => /^Settings files/.test(b.textContent)).click(); await sleep(100);
    click(item, $('.mn')); await sleep(300);
    if (name != null) { await until(() => dialog(), 10000); input(dialog().querySelector('input'), name); click('OK', dialog().querySelector('footer')); }
  };
  await fileMenu('Save preflop settings…', 'smoke.preflop.js');
  await sleep(1200);
  const pre = await fetch(`${SERVER}api/fs/download?path=${encodeURIComponent(`${info.workspace}${sep}smoke.preflop.js`)}`).then((r) => r.text());
  check('preflop settings file', /^CONFIGURATION_ID = "preflop\.settings/.test(pre), pre.slice(0, 60));
  await fileMenu('Save postflop settings…', 'smoke.postflop.js');
  await sleep(1200);
  const post = await fetch(`${SERVER}api/fs/download?path=${encodeURIComponent(`${info.workspace}${sep}smoke.postflop.js`)}`).then((r) => r.text());
  check('postflop settings file', /^CONFIGURATION_ID = "postflop\.settings/.test(post), post.slice(0, 60));
  await fileMenu('Reset preflop');
  await sleep(300);
  await fileMenu('Load preflop settings…', 'smoke.preflop.js');
  check('preflop settings loaded', await until(() => inp('Open sizing', bt())?.value === '2.2bb', 10000), inp('Open sizing', bt())?.value);
  await fileMenu('Load postflop settings…', 'smoke.postflop.js');
  await sleep(1200);
  check('postflop settings loaded', sel('Betting after the flop', bt())?.value === 'general', sel('Betting after the flop', bt())?.value);
  await fileMenu('Save all settings (JSON)…', 'smoke-betting.json');
  await sleep(1000);
  const all = await fetch(`${SERVER}api/fs/download?path=${encodeURIComponent(`${info.workspace}${sep}smoke-betting.json`)}`).then((r) => r.json()).catch(() => null);
  check('all settings JSON', all?.tree?.type === 'simple' && all?.postflop?.type === 'general' && all.abstraction === 'classes', JSON.stringify(all).slice(0, 120));
  await fileMenu('Load all settings (JSON)…', 'smoke-betting.json');
  await sleep(800);
  check('all settings loaded', sel('Preflop tree', bt())?.value === 'simple');
  // solve: Monte Carlo, simple tree, postflop off, 1M samples
  input(sel('Betting after the flop', bt()), 'off');
  await sleep(300);
  check('Monte Carlo simple tree solves', await solve(300000), errText());
  check('summary: Monte Carlo', /Monte Carlo/.test(text('.pane-r')), text('.pane-r').match(/\d-handed[^]{0,120}/)?.[0]);
  // scripted tree: load, settings, preview
  input(sel('Preflop tree', bt()), 'script');
  await sleep(300);
  click('Load script…', bt());
  await sleep(200);
  input(dialog().querySelector('input'), 'smoke-tree.js');
  click('OK', dialog().querySelector('footer'));
  check('script loaded', await until(() => /MAX_RAISES/.test(text(bt())), 10000));
  const val = $$('input', bt()).find((x) => x.getAttribute('aria-label') === 'Value of MAX_RAISES');
  input(val, '2');
  click('Preview tree', bt());
  check('script preview', await until(() => /Decisions in total/.test(text(dialog())) || $('.bt-preview .err'), 60000), text(dialog()).slice(0, 160));
  closeDialogs();
  const saved = JSON.parse(localStorage.getItem('theta.preflop.tForm'));
  check('script settings kept', saved.bet?.tree === 'script' && saved.bet.script.settings.MAX_RAISES === '2', JSON.stringify(saved.bet?.script?.settings));
}
