// A check of the desktop app's saving and opening (the bridge, src/bridge.rs; the page's side,
// web/app/js/desktop.js): drives Save, Open, a report file, the autosave into the Sims folder and the
// recent files as a user would, with the system's panels answered from a list, and writes what it saw
// to desktop-files-report.json in the workspace after every step. Run by scripts/desktop-files-check.sh:
//
//   THETA_DESKTOP_WORKSPACE=ROOT THETA_SIMS_DIR=SIMS THETA_DESKTOP_PANEL_ANSWERS=answers.json \
//   THETA_DESKTOP_SCRIPT=check-files.js theta-desktop OPENED.theta
//
// answers.json: [Save As target, Open target, Save Report target, null (a cancelled Save)]; the
// targets are outside ROOT, so the server reaches them only through the bridge's grants. OPENED.theta
// (a postflop tree, named on the command line as Explorer and Linux pass a double-clicked file) must
// open on the Postflop page by itself.
(async () => {
  const log = { steps: [], href: location.href };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  let api;
  let workspace;
  const save = async () => {
    try { await api.fs.write(`${workspace}/desktop-files-report.json`, JSON.stringify(log, null, 1), true); } catch (e) { /* keep going */ }
  };
  const step = async (name, fn) => {
    const entry = { name };
    try { entry.result = await fn(); entry.ok = true; } catch (e) { entry.ok = false; entry.error = String(e && e.message || e); }
    log.steps.push(entry);
    await save();
  };
  const until = async (test, ms = 60000) => { const end = Date.now() + ms; while (Date.now() < end) { const v = await test(); if (v) return v; await wait(200); } throw new Error('timed out'); };
  const must = (cond, what) => { if (!cond) throw new Error(what); };
  const clickIn = async (title, label) => {
    const d = await until(() => [...document.querySelectorAll('dialog')].find((x) => x.open && x.querySelector('h2')?.textContent === title), 10000);
    [...d.querySelectorAll('button')].find((b) => b.textContent.trim() === label).click();
  };
  try {
    api = await import('/app/js/api.js');
    workspace = (await api.fs.info()).workspace;
    const desktop = await import('/app/js/desktop.js');
    const files = await import('/app/js/files.js');
    window.addEventListener('error', (e) => { log.pageError = String(e.message); });
    window.addEventListener('unhandledrejection', (e) => { log.pageError = String(e.reason?.stack || e.reason); });
    await until(() => document.querySelector('.bar .nav a'));

    let sims;
    await step('bridge: ready', async () => {
      must(desktop.isDesktop(), 'no bridge');
      const r = await desktop.ready();
      sims = r.sims_dir;
      return { sims_dir: r.sims_dir, platform: r.platform, pending: r.pending.length };
    });

    await step('a file on the command line opens on its page', async () => {
      await until(() => location.hash === '#/postflop' && document.querySelectorAll('.act-btn').length > 0, 60000);
      return { hash: location.hash, actions: document.querySelectorAll('.act-btn').length };
    });

    await step('bridge: refuses what the page may not ask', async () => {
      const refused = async (cmd, args) => { try { await window.__TAURI_INTERNALS__.invoke(cmd, args); return false; } catch (e) { return String(e); } };
      const out = {
        badFormat: await refused('desktop_save_panel', { kind: 'preflop', format: 'cfr', name: 'x' }),
        badKind: await refused('desktop_autosave_path', { kind: 'secrets', format: 'theta', name: 'x' }),
        recentOutside: await refused('desktop_note_recent', { path: '/etc/hosts', kind: 'preflop' }),
        notACommand: await refused('plugin:dialog|open', { options: {} }),
        coreEvent: await refused('plugin:event|listen', { event: 'x', target: { kind: 'Any' }, handler: 0 }),
      };
      for (const [k, v] of Object.entries(out)) must(v, `${k} was allowed`);
      // A file outside the root that no panel granted stays closed to the server.
      const outside = await api.fs.stat('/etc/hosts').then(() => 'allowed', (e) => String(e.message || e));
      must(outside !== 'allowed', 'the server read /etc/hosts');
      return { ...out, outside };
    });

    let treePath;
    await step('Save As: theta sheet, then the system panel (answered), outside the root', async () => {
      // The File menu item, as the shell sends it.
      window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'save-as' } }));
      await clickIn('Save the solved tree', 'Save…');
      const recent = await until(async () => (await desktop.recentFiles()).find((e) => /tree-saved\.theta$/.test(e.path)), 60000);
      treePath = recent.path;
      const stat = await api.fs.stat(treePath);
      must(stat.exists && stat.size > 0, 'not written');
      return { path: treePath, size: stat.size, detail: recent.detail };
    });

    await step('Open (the system panel, answered): the saved tree opens', async () => {
      window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'open' } }));
      await wait(1500);
      await until(() => document.querySelectorAll('.act-btn').length > 0, 60000);
      const recent = await desktop.recentFiles();
      return { first: recent[0]?.path, actions: document.querySelectorAll('.act-btn').length };
    });

    let reportPath;
    await step('Save Report and open it again: one file', async () => {
      // A real (tiny) flop report: one flop, small ranges, a few iterations.
      const request = { spot: { pot: 100, stack: 200, oop_range: 'AA,KK,AK', ip_range: 'QQ,JJ,AQ', max_iterations: 20 }, flops: ['Kh7d2c'], cache: false };
      const flop = await api.run('postflop_report', request);
      const path = await desktop.autosavePath({ kind: 'report', format: 'theta', name: 'Flop report 1 flops' });
      const saved = await api.run('postflop_report_save', { path, flop, request });
      reportPath = saved.path;
      must((await api.run('file_kind', { path: reportPath })).kind === 'report', 'not a report file');
      await files.routeOpen(reportPath, 'postflop', null);
      const dlg = await until(() => [...document.querySelectorAll('dialog')].find((d) => d.open && /Flop report/.test(d.textContent) && /Kh7d2c/.test(d.textContent)), 30000);
      // Save Report… (menu): the panel's answer is outside the root.
      window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'save-report' } }));
      const again = await until(async () => (await desktop.recentFiles()).find((e) => /report-saved\.theta$/.test(e.path)), 30000);
      const back = await api.run('postflop_report_load', { path: again.path });
      must(back.flop.flops[0].flop === 'Kh7d2c', 'the report did not round-trip');
      dlg.querySelector('header button')?.click();
      return { autosaved: reportPath, saved: again.path, flops: back.flops };
    });

    await step('autosave into the Sims folder, listed as recent', async () => {
      const { store } = await import('/app/js/ui.js');
      const handle = store.get('postflop.handle', null);
      must(handle, 'no tree on the Postflop page');
      const p = await files.autosave({ kind: 'postflop', name: 'Postflop Ks7s2h5h', write: (path) => api.run('postflop_save', { handle, save: path }) });
      must(p && p.startsWith(sims), `not in the Sims folder: ${p}`);
      const recent = await desktop.recentFiles();
      must(recent.some((e) => e.path === p), 'not listed');
      const second = await desktop.autosavePath({ kind: 'postflop', format: 'theta', name: 'Postflop Ks7s2h5h' });
      must(second !== p, 'an autosave would replace a file');
      return { path: p, next: second, recent: recent.length };
    });

    await step('the Start page lists the recent files', async () => {
      location.hash = '#/';
      const rows = await until(() => { const r = [...document.querySelectorAll('.recent-item')]; return r.length ? r : null; }, 10000);
      return { rows: rows.map((r) => r.textContent.trim()).slice(0, 6) };
    });

    await step('the unsaved-changes mark', async () => {
      desktop.mark('check', true);
      must(desktop.edited(), 'not marked');
      desktop.mark('check', false);
      return { edited: desktop.edited() };
    });

    await step('a cancelled Save writes nothing', async () => {
      location.hash = '#/postflop';
      await until(() => document.querySelectorAll('.act-btn').length > 0, 60000);
      const before = (await desktop.recentFiles()).length;
      window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'save-as' } }));
      await clickIn('Save the solved tree', 'Save…');
      await wait(1500);
      const after = (await desktop.recentFiles()).length;
      must(after === before, 'a cancelled panel saved a file');
      return { before, after };
    });

    log.closing = true;
    await save();
    window.pieDesktop.requestClose();
  } catch (e) {
    log.failed = String(e && e.message || e);
    await save();
  }
})();
