// A check of the desktop shell: drives the GUI (the theta app) inside it as a user would and writes
// what it saw to desktop-report.json in the workspace after every step. The workspace must hold a
// Monte Carlo hand (*.hrcz) of a few players, which gets 2 million more samples and is saved.
//
//   THETA_DESKTOP_WORKSPACE=/some/scratch/dir THETA_DESKTOP_SCRIPT=check.js cargo run --release
//
// It opens the hand on the Preflop page, samples more, downloads three files
// (theta-desktop-check.txt, .png and -server.json arrive in the Downloads folder), asks to close
// while a solve runs, saves, and closes the window. A script has no user gesture, so the clipboard
// and the system's file chooser are not covered.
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
    api = await import('/app/js/api.js');
    workspace = (await api.fs.info()).workspace;
    const solver = await import('/app/js/solve.js');
    const files = await import('/app/js/files.js');
    const kit = await import('/app/js/handkit.js');
    window.addEventListener('error', (e) => { log.pageError = String(e.message); });
    await until(() => document.querySelector('.bar .nav a'));
    await wait(500);

    await step('page', () => ({
      pages: [...document.querySelectorAll('.nav a')].map((a) => a.textContent),
      // One light theme: the window is forced light (prefersDark false even with macOS in dark mode).
      colorScheme: getComputedStyle(document.documentElement).colorScheme,
      background: getComputedStyle(document.body).backgroundColor,
      prefersDark: matchMedia('(prefers-color-scheme: dark)').matches,
      stylesheets: [...document.styleSheets].map((s) => s.href && s.href.split('/').pop()),
      href: location.href,
    }));

    await step('open a hand on Preflop', async () => {
      const file = (await api.fs.list(workspace)).entries.map((e) => e.name).find((n) => /\.hrcz$/.test(n));
      if (!file) throw new Error('the workspace holds no .hrcz file');
      await files.routeOpen(api.joinPath(workspace, file), 'files', null);
      await until(() => document.querySelectorAll('.act-btn').length > 0 && !solver.busy(), 120000);
      return { hash: location.hash, line: document.querySelector('.line')?.textContent.trim().slice(0, 80), actions: document.querySelectorAll('.act-btn').length };
    });

    await step('solve: 2 million more samples', async () => {
      const before = solver.current?.deals ?? solver.current?.iterations;
      solver.cont(2_000_000);
      await until(() => solver.busy(), 10000);
      const progress = await until(() => document.querySelector('.solve-bar .pb:not([hidden])')?.textContent, 10000).catch(() => null);
      await until(() => !solver.busy(), 300000);
      await wait(500);
      return { progress: progress && progress.slice(0, 80), before, after: solver.current?.deals ?? solver.current?.iterations, title: document.title };
    });

    const downloads = [];
    window.addEventListener('theta-desktop-download', (e) => downloads.push(e.detail));
    await step('download: a text made in the page (blob)', async () => {
      kit.downloadBlob('theta-desktop-check.txt', 'written by the theta desktop shell check\n');
      const got = await until(() => downloads.find((d) => /theta-desktop-check/.test(d.name || d.path || '')), 15000);
      await wait(300);
      return { event: got, toast: [...document.querySelectorAll('.toast')].map((t) => t.textContent).join(' | ') };
    });
    await step('download: a PNG (blob from a canvas)', async () => {
      const canvas = document.createElement('canvas');
      canvas.width = 20; canvas.height = 20;
      canvas.getContext('2d').fillRect(0, 0, 10, 10);
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
      kit.downloadBlob('theta-desktop-check.png', blob, 'image/png');
      return { event: await until(() => downloads.find((d) => /theta-desktop-check.*png/.test(d.name || d.path || '')), 15000) };
    });
    await step('download: a file of the server (Hand > Download to this computer)', async () => {
      const n = downloads.length;
      await api.fs.write(`${workspace}/theta-desktop-check-server.json`, '{"from":"server"}', true);
      (await import('/app/js/filebrowser.js')).downloadFile(`${workspace}/theta-desktop-check-server.json`);
      return { event: await until(() => downloads.length > n && downloads[downloads.length - 1], 15000) };
    });

    await step('close while a solve runs: the page asks', async () => {
      solver.cont(50_000_000);
      await until(() => solver.busy(), 10000);
      window.pieDesktop.requestClose();
      const asked = await until(() => [...document.querySelectorAll('dialog')].find((d) => d.open && /Close theta/.test(d.textContent)), 5000);
      const text = asked.textContent.slice(0, 160);
      [...asked.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Keep working').click();
      await solver.cancel();
      await until(() => !solver.busy(), 60000);
      return { text, stillOpen: true };
    });

    await step('save, then close: the page lets the shell close', async () => {
      const path = `${workspace}/theta-desktop-check.theta`;
      await solver.saveHand(path);
      const stat = await api.fs.stat(path);
      log.closing = true;
      await save();
      return { saved: path, exists: stat.exists };
    });
    await save();
    window.pieDesktop.requestClose();
  } catch (e) {
    log.failed = String(e && e.message || e);
    await save();
  }
})();
