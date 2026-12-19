// W1: a push/fold (enumerated) ICM spot: run options (CFR+, continue), the exploitability column,
// the seat jump, grid modes (EV vs fold / vs best, Continuation, vs best column), node commands on
// live steps (copy / paste strategy, edit without locking, best response, unlock), the tree, the
// comparison with chip EV, the unit switch and ⌘O.
export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element ??= t.w.Element; // menu.js tests `at instanceof Element`
  localStorage.setItem('theta.preflop.kind', JSON.stringify('tournament'));
  localStorage.setItem('theta.preflop.tForm', JSON.stringify({ players: 3, stacks: [10, 14, 18], sb: 0.5, ante: 1, anteMode: 'bb', model: 'icm', left: 3, payouts: '50, 30, 20', bountyMode: 'none', engine: 'pushfold', preset: null, name: 'W1 PF' }));
  localStorage.setItem('theta.preflop.tab', JSON.stringify('grid'));
}
export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, input, w, clipboard } = t;
  const menuItems = () => $$('.mn .mn-item').map((b) => b.textContent);
  const pickMenu = (re) => { const b = $$('.mn .mn-item').find((x) => re.test(x.textContent)); if (!b) { check(`menu item ${re}`, false, menuItems().join('|')); return false; } b.click(); return true; };
  const idle = async () => { await sleep(300); return until(() => !$$('button').find((b) => /^Stop$/.test(b.textContent.trim()) && !b.hidden) && $$('.act-btn').length > 0, 120000); };
  const rightClick = (el) => el?.dispatchEvent(new w.MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));

  await go('#/preflop');
  click('Solve');
  check('push/fold solves', await until(() => $$('.act-btn').length > 0 && /iterations/.test(text('.pf-conv')), 60000), text('.solve-bar'));
  check('exploitability in the convergence line', /largest exploitability/.test(text('.pf-conv')), text('.pf-conv'));
  check('Exploit column', /Exploit/.test(text('.pf-players thead')));
  check('stack tooltip', /chips/.test($('.pf-players .link-btn')?.title || ''), $('.pf-players .link-btn')?.title);
  // EQ / EQR (detail "eq"): three players, ICM: EQ against the two others, EQR blank (no chip EV).
  check('EQ in the node header, no preflop EQR (hidden by default, 2026-12-17)', /EQ \d+\.\d%/.test(text('.node-info')) && !/EQR/.test(text('.node-info')), text('.node-info'));

  // Run options: CFR+, 200 iterations, continue.
  click('Run options');
  let d = await until(() => dialog(), 3000);
  check('run options dialog (exact)', /push\/fold/.test(text(d)), text(d).slice(0, 60));
  if (d) {
    const alg = [...d.querySelectorAll('select')].find((s) => [...s.options].some((o) => o.value === 'cfr_plus'));
    alg.value = 'cfr_plus'; alg.dispatchEvent(new w.Event('change'));
    input(d.querySelectorAll('input[type=number]')[0], 200);
    click('Run', d.querySelector('footer'));
  }
  await idle();
  check('more iterations', await until(() => /500 iterations/.test(text('.pf-conv')), 30000), text('.pf-conv'));

  // Grid modes and the vs best column.
  const modes = [...$('.rv-display').options].map((o) => o.textContent);
  check('EV modes', modes.some((m) => /EV vs best/.test(m)) && modes.some((m) => /EV vs fold/.test(m)) && modes.includes('Continuation'), modes.join(','));
  for (const m of ['ev_best', 'continue', 'ev_fold', 'strategy']) { const s = $('.rv-display'); s.value = m; s.dispatchEvent(new w.Event('change')); await sleep(50); }
  const canvas = $('.rv-canvas');
  canvas.dispatchEvent(new w.MouseEvent('click', { bubbles: true, clientX: 5, clientY: 5 }));
  await sleep(100);
  check('vs best column in the hand panel', /vs best/.test(text('.rv-detail')), text('.rv-detail').slice(0, 120));

  // Node commands on live steps: copy / paste strategy, best response, edit without locking.
  key('C', { ctrlKey: true, shiftKey: true }, document.body);
  check('copy strategy', await until(() => /^HRC strategy/.test(clipboard.text), 3000), clipboard.text.slice(0, 30));
  key('v', { ctrlKey: true, shiftKey: true }, document.body);
  d = await until(() => dialog(), 3000);
  if (d) click(/^Lock$/, d.querySelector('footer'));
  check('paste strategy locks', await until(() => $$('.act-btn.locked').length > 0, 60000));
  await idle();
  check('lock list', /Pasted and locked/.test(text('.pane-r')), text('.pane-r').slice(0, 200));
  click('Unlock all', $('.pane-r'));
  check('unlock all', await until(() => $$('.act-btn.locked').length === 0, 60000));
  await idle();
  rightClick($$('.act-btn')[0]);
  await sleep(200);
  check('no full-tree commands on push/fold', !menuItems().some((m) => /Prune|Reset regret/.test(m)), menuItems().join('|'));
  pickMenu(/^Best response/);
  check('best response locks', await until(() => $$('.act-btn.locked').length > 0, 60000));
  await idle();
  rightClick($$('.act-btn')[0]);
  await sleep(200);
  pickMenu(/^Unlock /);
  check('unlock one action', await until(() => $$('.act-btn.locked').length === 0, 60000));
  await idle();

  // Seat jump: the BB's decision after the others fold.
  const bb = $$('.pf-players .link-btn').pop();
  bb?.click();
  check('jump to a seat', await until(() => /BB/.test(text('.line .current')), 10000), text('.line'));

  // Unit switch.
  const unit = $('.pf-unit select');
  if (unit) { unit.value = 'regular_prizes'; unit.dispatchEvent(new w.Event('change')); }
  check('unit switch', await until(() => /Players \(%\)/.test(text('.pane-r')), 20000), text('.pane-r').slice(0, 60));
  if (unit) { const u = $('.pf-unit select'); u.value = 'base'; u.dispatchEvent(new w.Event('change')); await sleep(500); }

  // Tree view of the exact solve.
  click('Tree', $('.node-info'));
  check('tree rows', await until(() => $$('.pft-row').length >= 2, 10000));
  const seg = $$('.pft .seg button').find((b) => b.textContent === 'All actions');
  seg?.click();
  await sleep(100);
  check('tree strategy column', $$('.pft-bar').length > 0);
  rightClick($$('.pft-row')[0]);
  check('node menu on a tree row', await until(() => $$('.mn .mn-item').length > 5, 5000), menuItems().join('|'));
  document.body.dispatchEvent(new w.Event('pointerdown', { bubbles: true }));
  const body = $('.pft-body');
  key('F10', { shiftKey: true }, body);
  check('Shift+F10 on the tree', await until(() => $$('.mn .mn-item').length > 5, 5000));
  key('Escape', {}, $('.mn .mn-item'));
  await sleep(100);
  click('Grid', $('.node-info'));
  await sleep(300);

  // Compare with chip EV.
  click('Compare with chip EV');
  check('chip EV comparison', await until(() => /Difference/.test(text('.pf-cmp')), 60000), text('.pf-cmp').slice(0, 100));

  // ⌘O opens the Open dialog.
  key('o', { metaKey: true }, document.body);
  d = await until(() => dialog(), 3000);
  check('⌘O open dialog', d, text(d).slice(0, 40));
  closeDialogs();
}
