// A check of the desktop shell: drives the GUI inside it as a user would and writes what it
// saw to desktop-report.json in the workspace after every step. The workspace must hold a
// Monte Carlo hand (*.hrcz) of a few players, which gets 5 million more samples and is saved.
//
//   THETA_DESKTOP_WORKSPACE=/some/scratch/dir THETA_DESKTOP_SCRIPT=check.js cargo run --release
//
// It loads the hand through the file dialog, moves and hides views of the dock, runs the
// calculation, downloads three files (theta-desktop-check.txt, .png and -server.json arrive in
// the Downloads folder), asks to close with unsaved results, saves, and closes the window.
// A script has no user gesture, so the clipboard and the system's file chooser are not covered.
(async () => {
  const log = { steps: [], userAgent: navigator.userAgent, href: location.href, size: [innerWidth, innerHeight], secure: window.isSecureContext };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  let api;
  let workspace;
  const save = async () => {
    try { await api.fs.write(`${workspace}/desktop-report.json`, JSON.stringify(log, null, 1), true); } catch (e) { /* keep going */ }
  };
  const step = async (name, fn) => {
    const entry = { name };
    try { entry.result = await fn(); entry.ok = true; } catch (e) { entry.ok = false; entry.error = String(e && e.message || e); }
    log.steps.push(entry);
    await save();
  };
  const until = async (test, ms = 60000) => { const end = Date.now() + ms; while (Date.now() < end) { const v = test(); if (v) return v; await wait(200); } throw new Error('timed out'); };
  try {
    api = await import('/js/api.js');
    workspace = (await api.fs.info()).workspace;
    const C = await import('/js/commands.js');
    const W = await import('/js/workspace.js');
    const S = await import('/js/state.js');
    window.addEventListener('error', (e) => { log.pageError = String(e.message); });
    await until(() => document.querySelector('.menubar') && C.getCommand('window.reset') && W.tabs.length > 0);
    await wait(800);

    await step('page', () => ({
      menus: [...document.querySelectorAll('.menubar-item')].map((b) => b.textContent),
      theme: document.documentElement.dataset.theme || 'system',
      dark: matchMedia('(prefers-color-scheme: dark)').matches,
      stylesheets: [...document.styleSheets].map((s) => s.href && s.href.split('/').pop()),
      tabs: W.tabs.map((t) => t.id),
      fatal: document.querySelector('#fatal').hidden ? null : document.querySelector('#fatal').textContent,
    }));

    const modal = () => document.querySelector('.modal');
    const button = (text) => [...modal().querySelectorAll('.modal-buttons button')].find((b) => b.textContent.trim() === text);

    await step('file dialog: load a hand', async () => {
      C.runCommand('file.load');
      await until(() => modal() && modal().querySelector('.fp-list tbody tr'));
      const listed = [...modal().querySelectorAll('.fp-list tbody tr')].map((r) => r.textContent.trim().slice(0, 40));
      const file = (await api.fs.list(workspace)).entries.map((e) => e.name).find((n) => /\.hrcz$/.test(n));
      if (!file) throw new Error('the workspace holds no .hrcz file');
      const name = [...modal().querySelectorAll('input[type=text]')].pop();
      name.value = file;
      name.dispatchEvent(new Event('input', { bubbles: true }));
      button('Open').click();
      const tab = await until(() => W.tabs.find((t) => t.kind === 'hand'));
      await until(() => document.querySelector('.dock .dock-area'));
      await wait(500);
      return { listed, tab: tab.id, areas: [...document.querySelectorAll('.dock-area')].map((a) => `${a.dataset.area}${a.hidden ? ' (hidden)' : ''}: ${[...a.querySelectorAll('[role=tab]')].map((t) => t.textContent).join(', ')}`), cells: document.querySelectorAll('.view:not([hidden]) .grid .cell').length };
    });

    const hand = () => [...S.hands.values()][0];
    await step('dock: move, hide, reset', async () => {
      const area = () => [...document.querySelectorAll('.dock-area')].map((a) => `${a.dataset.area}${a.hidden ? '(hidden)' : ''}:${[...a.querySelectorAll('[role=tab]')].map((t) => t.textContent).join(',')}`);
      document.querySelector('[data-view="graph"]').click();
      C.runCommand('window.move.left');
      await wait(300);
      const moved = area();
      C.runCommand('window.hide');
      await wait(300);
      const hidden = area();
      const stored = localStorage.getItem('pie.dock.hand');
      C.runCommand('window.reset');
      await wait(300);
      return { moved, hidden, stored, reset: area() };
    });

    await step('solve: 5 million samples', async () => {
      const before = hand().result && hand().result.deals;
      C.runCommand('hand.run');
      await until(() => modal() && button('Run'));
      const samples = modal().querySelector('input[type=number]');
      samples.value = '5';
      samples.dispatchEvent(new Event('input', { bubbles: true }));
      samples.dispatchEvent(new Event('change', { bubbles: true }));
      button('Run').click();
      await until(() => hand().run, 10000);
      const banner = await until(() => !document.querySelector('.run-banner').hidden && document.querySelector('.run-banner').textContent, 10000).catch(() => null);
      await until(() => !hand().run, 120000);
      await wait(500);
      return { banner: banner && banner.slice(0, 80), summary: document.querySelector('.view:not([hidden]) .hand-summary').textContent, dirty: hand().dirty, title: document.title, before };
    });

    const downloads = [];
    window.addEventListener('theta-desktop-download', (e) => downloads.push(e.detail));
    await step('download: a text made in the page (blob)', async () => {
      const G = await import('/js/widgets/gridcanvas.js');
      G.saveBlob('written by the pie-rs desktop shell check\n', 'theta-desktop-check.txt', 'text/plain');
      const got = await until(() => downloads.find((d) => /theta-desktop-check/.test(d.name || d.path || '')), 15000);
      await wait(300);
      return { event: got, toast: [...document.querySelectorAll('.toast')].map((t) => t.textContent).join(' | ') };
    });
    await step('download: the grid as PNG (blob from a canvas)', async () => {
      const G = await import('/js/widgets/gridcanvas.js');
      const canvas = document.createElement('canvas');
      canvas.width = 20; canvas.height = 20;
      canvas.getContext('2d').fillRect(0, 0, 10, 10);
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
      G.saveBlob(blob, 'theta-desktop-check.png', 'image/png');
      return { event: await until(() => downloads.find((d) => /theta-desktop-check.*png/.test(d.name || d.path || '')), 15000) };
    });
    await step('download: a file of the server (File > Download to This Computer)', async () => {
      const n = downloads.length;
      const F = await import('/js/widgets/filepicker.js');
      await api.fs.write(`${workspace}/theta-desktop-check-server.json`, '{"from":"server"}', true);
      F.downloadFile(`${workspace}/theta-desktop-check-server.json`);
      const got = await until(() => downloads.length > n && downloads[downloads.length - 1], 15000);
      return { event: got };
    });

    await step('clipboard: write without a user gesture', async () => {
      const D = await import('/js/dom.js');
      const ok = await D.copyText('pie-rs desktop check');
      return { copyText: ok, clipboardApi: !!navigator.clipboard };
    });

    await step('close with unsaved results: the page asks', async () => {
      const dirty = hand().dirty;
      window.pieDesktop.requestClose();
      await until(() => modal(), 5000);
      const text = modal().textContent.slice(0, 160);
      button('Cancel').click();
      await wait(400);
      return { dirty, text, stillOpen: true };
    });

    await step('save, then close: the page lets the shell close', async () => {
      C.runCommand('file.save');
      await until(() => !hand().dirty, 30000);
      await wait(300);
      log.closing = true;
      await save();
      return { dirty: hand().dirty };
    });
    await save();
    window.pieDesktop.requestClose();
  } catch (e) {
    log.failed = String(e && e.message || e);
    await save();
  }
})();
