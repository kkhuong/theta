// W5 files: the Files page (list, search, kinds, upload by the file input, download, open a hand
// history in Import), the file browser in the Open dialog (folders, New folder, Upload, pick a
// file), the Save dialog (folder, overwrite question, also download), recent files with ×.
import { pathToFileURL } from 'node:url';
// jsdom's File has no arrayBuffer() / text(); a browser's has: the uploads use Node's File here.
import { File as NodeFile } from 'node:buffer';

export function before(t) {
  localStorage.setItem('theta.preflop.view', '"classic"'); // the three panes (the Sims screen has its own page: simspre)
  globalThis.Element = t.w.Element;
  localStorage.setItem('theta.app.recent', JSON.stringify([{ path: '/nowhere/old.theta', kind: 'preflop', format: 'theta', at: 1 }]));
}

function setFiles(w, input, files) {
  Object.defineProperty(input, 'files', { value: files, configurable: true });
  input.dispatchEvent(new w.Event('change', { bubbles: true }));
}

export default async function (t) {
  const { $, $$, text, go, until, check, click, dialog, closeDialogs, key, sleep, w, input, WEB } = t;
  const stamp = Date.now().toString(36);

  // ---------- Files page ----------
  await go('#/files');
  check('files page lists the folder', await until(() => $$('.fp-row').length >= 2, 10000), text('.fp-list').slice(0, 120));
  check('a hand history is listed', $$('.fp-row').some((r) => /my_hands\.txt/.test(r.textContent)));
  input($('.fp-search'), 'my_hands');
  await sleep(150);
  check('search narrows', $$('.fp-row').length === 1, $$('.fp-row').length);
  input($('.fp-search'), '');
  $$('.fp-tools .seg button').find((b) => b.textContent === 'Hand histories')?.click();
  await sleep(100);
  check('kind tab', $$('.fp-row').length >= 1 && $$('.fp-row').every((r) => /TXT|XML/.test(r.querySelector('.fb-k').textContent)), $$('.fp-row').map((r) => r.textContent).join('|').slice(0, 120));
  $$('.fp-tools .seg button').find((b) => b.textContent === 'All')?.click();
  await sleep(100);
  // Upload through the file input of the drop zone.
  setFiles(w, $('.fp-drop input[type=file]'), [new NodeFile([`hello ${stamp}`], `up-${stamp}.txt`, { type: 'text/plain' })]);
  check('uploaded file listed', await until(() => $$('.fp-row').some((r) => r.textContent.includes(`up-${stamp}.txt`)), 10000));
  // Keyboard: the list takes arrows and ⌘D.
  $('.fp-list').focus();
  key('ArrowDown', {}, $('.fp-list'));
  await sleep(50);
  check('arrow moves the cursor', $$('.fp-row')[1]?.classList.contains('cur'));
  key('d', { ctrlKey: true }, $('.fp-list'));
  click('Download', $$('.fp-row')[0]);
  // Open a hand history: Import takes it.
  const row = $$('.fp-row').find((r) => /my_hands\.txt/.test(r.textContent));
  click('Import', row);
  check('hand history opens in Import', await until(() => /import/.test(location.hash) && $$('.im-hand').length === 3, 20000), `${location.hash} ${$$('.im-hand').length}`);

  // ---------- Open dialog with the browser ----------
  const files = await import(pathToFileURL(`${WEB}app/js/files.js`).href);
  const opened = files.openDialog({ kind: 'preflop' });
  check('open dialog browser', await until(() => dialog()?.querySelector('.fb-row'), 8000));
  let d = dialog();
  check('recent list in open', /old\.theta/.test(text(d.querySelector('.recent-list'))));
  click('×', d.querySelector('.recent-list'));
  await sleep(100);
  check('recent removed', !/old\.theta/.test(text(d.querySelector('.recent-list'))) && !(JSON.parse(localStorage.getItem('theta.app.recent')) || []).length);
  // New folder
  click('New folder', d);
  const nf = await until(() => [...document.querySelectorAll('dialog')].find((x) => x.open && /New folder/.test(text(x.querySelector('h2')))), 3000);
  check('new folder dialog', nf);
  input(nf.querySelector('input'), `dir-${stamp}`);
  click('Create', nf.querySelector('footer'));
  check('went into the new folder', await until(() => text(d.querySelector('.fb-path')).includes(`dir-${stamp}`), 8000), text(d.querySelector('.fb-path')));
  // Upload into it
  setFiles(w, d.querySelector('.fb-bar input[type=file]'), [new NodeFile(['{}'], `spot-${stamp}.json`, { type: 'application/json' })]);
  check('upload into the folder', await until(() => [...d.querySelectorAll('.fb-row')].some((r) => r.textContent.includes(`spot-${stamp}.json`)), 8000));
  // Up, then pick a file by click
  click('Up', d.querySelector('.fb-bar'));
  check('up to the theta folder', await until(() => text(d.querySelector('.fb-path')) === 'theta folder', 5000), text(d.querySelector('.fb-path')));
  const allBox = d.querySelector('.fb-bar input[type=checkbox]');
  allBox.checked = true; allBox.dispatchEvent(new w.Event('change'));
  await sleep(100);
  const r = [...d.querySelectorAll('.fb-row')].find((x) => x.textContent.includes('rows.json'));
  r?.click();
  check('click fills the path', /rows\.json$/.test(d.querySelector('input.mono').value), d.querySelector('input.mono').value);
  // Keyboard in the list
  const list = d.querySelector('.fb-list');
  key('End', {}, list); await sleep(30);
  check('list keys', d.querySelector('.fb-row.cur') === [...d.querySelectorAll('.fb-row')].pop());
  click(/^Open$/, d.querySelector('footer'));
  check('open resolves to the path', /rows\.json$/.test(await opened || ''));

  // ---------- Save dialog ----------
  const info = await fetch(`${t.SERVER}api/fs/info`).then((r) => r.json());
  await fetch(`${t.SERVER}api/fs/upload?path=${encodeURIComponent(`${info.workspace}${info.separator}there.theta`)}&overwrite=true`, { method: 'POST', body: 'x' });
  const written = [];
  const saving = files.saveDialog({ kind: 'preflop', name: 'hands/final', write: async (to) => { written.push(to.path); } });
  check('save dialog', await until(() => dialog()?.querySelector('.fb'), 8000));
  d = dialog();
  const nameIn = d.querySelector('input[aria-label="File name"]');
  input(nameIn, `${info.workspace}${info.separator}there`);
  const dl = [...d.querySelectorAll('label.chk')].find((l) => /download/.test(l.textContent))?.querySelector('input');
  check('also download box', dl);
  click(/^Save$/, d.querySelector('footer'));
  const replace = await until(() => [...document.querySelectorAll('dialog')].find((x) => x.open && /Replace the file/.test(text(x.querySelector('h2')))), 5000);
  check('overwrite question', replace);
  click('Choose another name', replace);
  await until(() => !document.querySelector('dialog .dlg-err').hidden, 5000);
  check('another name is asked for, and nothing was written', nameIn.isConnected && !written.length && /already in this folder/.test(text(d.querySelector('.dlg-err'))), text(d.querySelector('.dlg-err')));
  input(nameIn, `new-${stamp}`);
  click(/^Save$/, d.querySelector('footer'));
  const target = await saving;
  check('save target', target && new RegExp(`new-${stamp}\\.theta$`).test(target.path) && target.format === 'theta' && target.precision, JSON.stringify(target));
  closeDialogs();
}
