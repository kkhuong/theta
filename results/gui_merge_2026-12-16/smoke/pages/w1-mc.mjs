// W1: a small full tree (3 players, Monte Carlo, 300k samples): convergence, run options, the node
// menu and its commands through live runs, the tree view, ▾ branches, the board view of a postflop
// decision, the unit switch, grid modes, the table and settings panels, the unsaved question, ⌘S.
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element; // menu.js tests `at instanceof Element`
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [15, 15, 15], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', bountyMode: 'none', engine: 'full', samples: 300000, postflop: true, geo: 66, preset: null, name: 'W1 MC' }));
  localStorage.setItem('theta.preflop.mcResample', '100000');
  localStorage.setItem('theta.preflop.tab', JSON.stringify('grid'));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, input, w, clipboard } = t;
  const menuItems = () => $$('.mn .mn-item').map((b) => b.textContent);
  const pickMenu = (re) => { const b = $$('.mn .mn-item').find((x) => re.test(x.textContent)); if (!b) { check(`menu item ${re}`, false, menuItems().join('|')); return false; } b.click(); return true; };
  const idle = () => until(() => !$$('button').find((b) => /^Stop$/.test(b.textContent.trim()) && !b.hidden) && $$('.act-btn').length > 0, 120000);
  const rightClick = (el) => el.dispatchEvent(new w.MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));

  await go('#/preflop');
  click('Solve');
  check('full tree solves', await until(() => $$('.act-btn').length > 0 && /million samples/.test(text('.pf-conv')), 120000), text('.solve-bar'));
  check('convergence line', /million samples/.test(text('.pf-conv')), text('.pf-conv'));

  // Run options: 200k more samples, reset strategies.
  click('Run options');
  await sleep(200);
  let d = dialog();
  check('run options dialog (full tree)', /full tree/.test(text(d)), text(d).slice(0, 60));
  if (d) {
    const sel = d.querySelector('select');
    sel.value = '0'; sel.dispatchEvent(new w.Event('change'));
    input(d.querySelectorAll('input[type=number]')[0], 200000);
    click('Sample', d.querySelector('footer'));
  }
  await until(() => $$('button').find((b) => /^Stop$/.test(b.textContent.trim()) && !b.hidden), 5000);
  await idle();
  check('more samples', /0\.5 million|0\.50 million/.test(text('.pf-conv')), text('.pf-conv'));

  // The node menu on an action button: lock the raise as played.
  const raise = () => $$('.act-btn').find((b) => /Raise|All-in/.test(b.textContent));
  rightClick(raise());
  await sleep(200);
  check('node menu opens', $$('.mn .mn-item').length > 8, menuItems().join('|'));
  check('menu has the full-tree commands', ['Prune', 'Reset regret', 'Frequency lock'].every((x) => menuItems().some((m) => m.includes(x))), menuItems().join('|'));
  pickMenu(/^Lock .* as played/);
  check('lock as played', await until(() => $$('.act-btn.locked').length > 0, 120000), text('.toasts') + ' | ' + text('.acts'));
  check('Δ lock column', await until(() => /Δ lock/.test(text('.pf-players thead')), 20000));
  // Unlock through the menu again.
  rightClick($$('.act-btn.locked')[0]);
  await sleep(200);
  pickMenu(/^Unlock /);
  check('unlock', await until(() => $$('.act-btn.locked').length === 0, 120000));

  // Frequency lock (the server's, full tree).
  click('Frequency lock…', $('.pane-r'));
  await sleep(200);
  d = dialog();
  check('frequency lock dialog', /Frequency lock/.test(text(d)));
  if (d) { input(d.querySelectorAll('input[type=number]')[0], 30); click(/^Lock$/, d.querySelector('footer')); }
  check('frequency lock applied', await until(() => /Frequency lock set/.test(text('.pane-r')) || $$('.act-btn.locked').length > 0, 120000), text('.pane-r').slice(0, 200));

  // Keys: copy range / strategy, best response, paste strategy.
  await idle();
  key('c', { ctrlKey: true }, document.body);
  check('copy range (Ctrl+C)', await until(() => clipboard.text.length > 0, 5000), clipboard.text.slice(0, 40));
  key('C', { ctrlKey: true, shiftKey: true }, document.body);
  check('copy strategy (Ctrl+Shift+C)', await until(() => /^HRC strategy/.test(clipboard.text), 5000), clipboard.text.slice(0, 40));
  key('v', { ctrlKey: true, shiftKey: true }, document.body);
  d = await until(() => dialog(), 3000);
  check('paste strategy dialog', /Paste a strategy/.test(text(d)), text(d).slice(0, 40));
  if (d) click(/^Lock$/, d.querySelector('footer'));
  check('paste strategy locks', await until(() => $$('.act-btn.locked').length > 0, 120000));
  await idle();
  key('b', { altKey: true, code: 'KeyB' }, document.body);
  check('best response (Alt+B)', await until(() => /best response/.test(text('.pane-r')), 120000), text('.pane-r').slice(0, 300));
  await idle();

  // Set strategy and prune through the menu.
  rightClick($$('.act-btn')[0]);
  await sleep(200);
  pickMenu(/^Set strategy/);
  d = await until(() => dialog(), 3000);
  check('set strategy dialog', d && d.querySelectorAll('textarea').length >= 2);
  let mark = t.toasts.length;
  if (d) click(/^Set$/, d.querySelector('footer'));
  check('set strategy applied', await t.toastAfter(mark, /Set the strategy/), t.toasts.slice(mark).join('|'));
  await idle();
  rightClick(raise());
  await sleep(200);
  pickMenu(/^Reset strategies/);
  d = await until(() => dialog(), 3000);
  mark = t.toasts.length;
  if (d) click(/^Reset$/, d.querySelector('footer'));
  check('reset strategies', await t.toastAfter(mark, /Strategies reset/), t.toasts.slice(mark).join('|'));
  await idle();
  // A command goes on after its click (it reads the nodes, then runs): wait for its toast, not for idle.
  mark = t.toasts.length;
  click('Unlock all', $('.pane-r'));
  check('unlock all reported', await t.toastAfter(mark, /Unlocked everything|Nothing is locked/), t.toasts.slice(mark).join('|'));
  // The toast comes first, then the page reads the decision again and draws it: wait for what the user sees.
  check('unlock all', await until(() => $$('.act-btn.locked').length === 0, 60000));
  await idle();

  // Paste range (dialog), edit without locking (the editor opens), prune the all-in (Ctrl+D).
  rightClick(raise());
  await sleep(200);
  pickMenu(/^Paste range/);
  d = await until(() => dialog(), 3000);
  check('paste range dialog', /Paste the range/.test(text(d)), text(d).slice(0, 50));
  closeDialogs();
  await sleep(200);
  rightClick(raise());
  await sleep(200);
  pickMenu(/^Edit range without locking/);
  d = await until(() => dialog(), 5000);
  check('range editor opens', /Set: how often/.test(text(d)), text(d).slice(0, 50));
  closeDialogs();
  await sleep(300);
  const nActs = $$('.act-btn').length;
  key('d', { ctrlKey: true }, document.body);
  d = await until(() => dialog(), 3000);
  check('prune asks', /Prune action/.test(text(d)), text(d).slice(0, 50));
  if (d) click(/^Prune$/, d.querySelector('footer'));
  check('prune takes the action out', await until(() => $$('.act-btn').length === nActs - 1, 120000), `${nActs} -> ${$$('.act-btn').length}`);
  await idle();

  // Grid modes and unit.
  const modes = [...$$('.rv-display')[0].options].map((o) => o.textContent);
  check('grid modes', ['Continuation'].every((m) => modes.includes(m)) && modes.some((m) => /EV vs/.test(m)), modes.join(','));
  const unit = $('.pf-unit select');
  check('unit switch', unit);
  if (unit) { unit.value = 'table_equity'; unit.dispatchEvent(new w.Event('change')); await until(() => /Players \(%\)/.test(text('.pane-r')), 20000); check('unit changes', /Players \(%\)/.test(text('.pane-r')), text('.pane-r').slice(0, 80)); unit.value = 'base'; unit.dispatchEvent(new w.Event('change')); await sleep(800); }
  check('table panel', $('.pf-table') && /Behind/.test(text('.pf-table')));
  check('settings panel', /Monte Carlo/.test(text('.pf-settings')));

  // The tree view.
  click('Tree', $('.node-info'));
  check('tree rows', await until(() => $$('.pft-row').length >= 2, 20000), $$('.pft-row').length);
  const body = $('.pft-body');
  key('ArrowRight', {}, body);
  await until(() => $$('.pft-row').length > 3, 10000);
  check('tree opens a row', $$('.pft-row[aria-level="2"]').length > 0, $$('.pft-row').length);
  click('Expand all', $('.pft'));
  check('expand all', await until(() => $$('.pft-row').length > 10, 30000), $$('.pft-row').length);
  const before = text('.line');
  key('Enter', {}, body);
  check('Enter goes to the decision', await until(() => text('.line') !== before && $('.rv-canvas'), 30000), text('.line'));
  // ▾ on a past step: another action of that decision.
  const more = await until(() => $('.ln-more'), 10000);
  check('branch ▾', more);
  more?.click();
  check('branch menu', await until(() => $$('.mn .mn-item').length >= 2, 10000), menuItems().join('|'));
  closeDialogs();
  document.body.dispatchEvent(new w.Event('pointerdown', { bubbles: true }));

  // To a flop decision: open, fold, call; the board view.
  const byText = (re) => $$('.act-btn').find((b) => re.test(b.textContent));
  // Each step waits for the line to change (the page draws the next decision after its own request).
  const step = async (act) => { const was = text('.line'); act(); await until(() => text('.line') !== was, 30000); };
  await step(() => key('Home', {}, document.body));
  await until(() => byText(/Raise/), 10000);
  await step(() => byText(/Raise/)?.click());
  await until(() => byText(/Fold/), 10000);
  await step(() => byText(/Fold/)?.click());
  await until(() => byText(/Call/), 10000);
  byText(/Call/)?.click();
  check('board picker at the flop', await until(() => $('.bv-pick'), 10000), text('.line'));
  const bin = $('.bv-in');
  if (bin) { input(bin, 'Ks8d3c'); click('Show', $('.bv-pick')); }
  check('board view grid', await until(() => /on Ks8d3c/.test(text('.rv-title')), 30000), text('.rv-title'));
  check('combos on the board', await until(() => $$('.bv-combos tbody tr').length > 5, 10000), $$('.bv-combos tbody tr').length);
  const cls = $('.bv-combos input');
  if (cls) { input(cls, 'AK'); await sleep(200); check('combo filter', $$('.bv-combos tbody tr').every((r) => /^A.K./.test(r.textContent)), $$('.bv-combos tbody tr').length); }
  rightClick($$('.act-btn')[0]);
  await sleep(200);
  check('menu at a postflop decision', menuItems().some((m) => /Lock .* as played/.test(m)));
  pickMenu(/^Lock .* as played/);
  check('lock a postflop decision', await until(() => $$('.act-btn.locked').length > 0, 120000));
  await idle();

  // ⌘S: the save dialog; a new solve asks about the unsaved tree.
  key('s', { ctrlKey: true }, document.body);
  d = await until(() => dialog(), 3000);
  check('Ctrl+S save dialog', /Save/.test(text(d)), text(d).slice(0, 40));
  closeDialogs();
  click('Solve');
  d = await until(() => dialog(), 3000);
  check('unsaved question', /not saved/.test(text(d)), text(d).slice(0, 60));
  if (d) click('Cancel', d.querySelector('footer'));
  await sleep(300);
}
