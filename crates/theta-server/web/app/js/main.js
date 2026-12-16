// theta app: the shell (top bar, navigation, theme, the ⋯ menu: settings, help, updates, about),
// the router (#/preflop, #/postflop, #/ranges, #/), the global keys, the shortcuts dialog, the
// restart and update lines, and the guards before leaving the page or closing the desktop window.
// Each page is a module whose `xxxPage()` returns { el, dispose?, onKey?(event) -> handled }.

import { h, clear, icon, ICONS, dialog, store, toast } from './ui.js';
import { menuButton } from './menu.js';
import { settings } from './settings.js';
import * as solver from './solve.js';
import { installUpdates, checkForUpdates, leavingForUpdate } from './update.js';

const PAGES = {
  '': { title: 'Start', load: () => import('./home.js').then((m) => m.homePage()) },
  preflop: { title: 'Preflop', key: 'p', load: () => import('./preflop.js').then((m) => m.preflopPage()) },
  postflop: { title: 'Postflop', key: 'f', load: () => import('./postflop.js').then((m) => m.postflopPage()) },
  ranges: { title: 'Ranges', key: 'r', load: () => import('./editor.js').then((m) => m.editorPage()) },
  play: { title: 'Play', key: 'g', load: () => import('./play.js').then((m) => m.playPage()) },
  hands: { title: 'My hands', key: 'm', load: () => import('./myhands.js').then((m) => m.myHandsPage()) },
  models: { title: 'Models', key: 'o', load: () => import('./models.js').then((m) => m.modelsPage()) },
  tools: { title: 'Tools', key: 'k', load: () => import('./tools.js').then((m) => m.toolsPage()) },
  files: { title: 'Files', key: 'd', load: () => import('./library.js').then((m) => m.libraryPage()) },
  import: { title: 'Import', key: 'i', load: () => import('./importer.js').then((m) => m.importPage()) },
  help: { title: 'Help', nav: false, load: () => import('./help.js').then((m) => m.helpPage()) },
};

// ---------- theme ----------

const THEMES = ['system', 'light', 'dark'];
const readTheme = () => { try { return JSON.parse(localStorage.getItem('pie.pref.theme') || '"system"'); } catch { return 'system'; } };
function applyTheme(t) {
  if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t;
  else delete document.documentElement.dataset.theme;
  try { localStorage.setItem('pie.pref.theme', JSON.stringify(t)); } catch { /* refused */ }
  themeBtn.replaceChildren(icon(ICONS[t === 'system' ? 'auto' : t === 'light' ? 'sun' : 'moon']));
  themeBtn.title = `Theme: ${t} (T)`;
  window.dispatchEvent(new Event('themechange'));
}
const themeBtn = h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Theme' });
themeBtn.addEventListener('click', () => applyTheme(THEMES[(THEMES.indexOf(readTheme()) + 1) % 3]));
window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => window.dispatchEvent(new Event('themechange')));

// ---------- shell ----------

const nav = h('nav', { class: 'nav', 'aria-label': 'Main' });
const links = {};
for (const [id, p] of Object.entries(PAGES)) {
  if (!id || p.nav === false) continue;
  links[id] = h('a', { href: `#/${id}`, title: `${p.title} (${p.key.toUpperCase()})` }, p.title);
  nav.append(links[id]);
}
const statusEl = h('div', { class: 'bar-status' });
const moreBtn = menuButton('⋯', () => [
  { label: 'Settings…', keys: '⌘,', run: () => openSettings() },
  { label: 'Help', run: () => { location.hash = '#/help'; } },
  { label: 'Keyboard shortcuts', keys: '?', run: () => shortcuts() },
  { sep: true },
  { label: 'Check for updates…', run: () => checkForUpdates() },
  { label: 'About theta', run: () => import('./about.js').then((x) => x.openAbout()) },
], { kind: 'ghost sm', title: 'Settings, help, updates, about' });
moreBtn.setAttribute('aria-label', 'More: settings, help, updates, about');
moreBtn.classList.add('sh-more');
moreBtn.querySelector('span').textContent = '⋯';
const openSettings = (section) => import('./settingsdialog.js').then((x) => x.openSettings(section));
const helpBtn = h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Keyboard shortcuts', title: 'Keyboard shortcuts (?)' }, icon(ICONS.keyboard));
helpBtn.addEventListener('click', shortcuts);

const brand = h('a', { class: 'brand', href: '#/' }, logo(), 'theta');
const bar = h('header', { class: 'bar' }, brand, nav, h('div', { class: 'bar-spacer' }), statusEl, helpBtn, themeBtn, moreBtn);
const main = h('main', { class: 'main', id: 'main' });
const restartEl = h('div', { class: 'restart-note', role: 'status', hidden: true });
const updateEl = h('div', { class: 'up-line', role: 'status', 'aria-live': 'polite', hidden: true });
document.body.append(h('div', { class: 'app' }, bar, restartEl, updateEl, main));
checkServer();

/**
 * The page and the server program can differ: the program on disk was rebuilt or updated after
 * the server started, or the page (THETA_WEB_DIR) needs operations this server does not have.
 * Either way a note asks for a restart.
 */
const NEEDS_OPERATIONS = ['postflop_exploit', 'postflop_why', 'postflop_trust', 'postflop_resolve', 'my_hands', 'postflop_best_size', 'model_list', 'postflop_play_as_model', 'preflop_trust'];
async function checkServer() {
  try {
    const base = new URL('../../api/', import.meta.url);
    const [info, ops] = await Promise.all([fetch(new URL('server', base)).then((r) => r.json()), fetch(new URL('operations', base)).then((r) => r.json())]);
    const names = new Set((Array.isArray(ops) ? ops : ops.operations || []).map((o) => o.name));
    const missing = NEEDS_OPERATIONS.filter((n) => !names.has(n));
    if (!info?.binary_newer && !missing.length) return;
    clear(restartEl,
      h('span', null, info?.binary_newer ? 'theta was rebuilt or updated after this server started.' : 'This page is newer than the theta-server that is running.',
        ' Save your work and restart theta-server, then reload the page.'),
      h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { restartEl.hidden = true; } }, 'Dismiss'));
    restartEl.hidden = false;
  } catch { /* an older server: nothing to compare */ }
}
// ?theme=light|dark in the address (screenshots, links) sets the theme for this visit.
const asked = new URLSearchParams(location.search).get('theme');
applyTheme(asked && THEMES.includes(asked) ? asked : readTheme());

function logo() {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  s.setAttribute('viewBox', '0 0 18 18');
  s.setAttribute('class', 'brand-mark');
  s.setAttribute('aria-hidden', 'true');
  // A 3x3 of cells, one split: the grid the app is about.
  const cells = [[0, 0, '#b0574a'], [6, 0, '#b0574a'], [12, 0, '#6616bb'], [0, 6, '#c9705f'], [6, 6, 'split'], [12, 6, '#6da2c0'], [0, 12, '#a5c9a2'], [6, 12, '#6da2c0'], [12, 12, '#6da2c0']];
  for (const [x, y, c] of cells) {
    if (c === 'split') {
      for (const [dx, w, col] of [[0, 3, '#c9705f'], [3, 2.5, '#a5c9a2']]) {
        const r = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
        r.setAttribute('x', x + dx); r.setAttribute('y', y); r.setAttribute('width', w); r.setAttribute('height', 5.5); r.setAttribute('fill', col);
        s.append(r);
      }
      continue;
    }
    const r = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
    r.setAttribute('x', x); r.setAttribute('y', y); r.setAttribute('width', 5.5); r.setAttribute('height', 5.5); r.setAttribute('rx', 1); r.setAttribute('fill', c);
    s.append(r);
  }
  return s;
}

/** The page may show what runs (a solve) at the top right; the server's memory is added while it runs. */
const memEl = h('span', { class: 'small faint num', title: 'Memory of theta-server and free memory of the machine' });
export function setStatus(...children) {
  clear(statusEl, ...children);
  if (children.length) statusEl.append(memEl);
}
setInterval(async () => {
  if (!statusEl.childElementCount) return;
  try {
    const s = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
    const gb = (b) => `${(b / 1e9).toFixed(1)} GB`;
    memEl.textContent = `${gb(s.memory.process)} used · ${gb(s.memory.available)} free`;
  } catch { memEl.textContent = ''; }
}, 2000);

// ---------- router ----------

let current = null;
let routeId = null;
async function route() {
  const id = (location.hash.replace(/^#\/?/, '').split(/[/?]/)[0]) || '';
  const page = PAGES[id] ? id : '';
  if (page === routeId && current) return;
  try { current?.dispose?.(); } catch (e) { console.error(e); }
  routeId = page;
  for (const [k, a] of Object.entries(links)) { if (k === page) a.setAttribute('aria-current', 'page'); else a.removeAttribute('aria-current'); }
  document.title = page ? `${PAGES[page].title} · theta` : 'theta';
  clear(main, h('div', { class: 'empty' }, h('p', { class: 'muted' }, 'Loading…')));
  try {
    const p = await PAGES[page].load();
    if (routeId !== page) { p.dispose?.(); return; }
    current = p;
    clear(main, p.el);
    store.set('lastPage', page);
  } catch (e) {
    console.error(e);
    clear(main, h('div', { class: 'empty' }, h('h2', null, 'This page did not load'), h('p', { class: 'err' }, e.message)));
  }
}
window.addEventListener('hashchange', route);
route();

// ---------- keys ----------

const typing = (t) => t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
document.addEventListener('keydown', (e) => {
  if (e.defaultPrevented || document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === ',') { openSettings(); e.preventDefault(); return; }
  if (current?.onKey?.(e)) { e.preventDefault(); return; }
  if (e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
  const k = e.key.toLowerCase();
  const page = Object.entries(PAGES).find(([, p]) => p.key === k && !e.shiftKey);
  if (page) { location.hash = `#/${page[0]}`; e.preventDefault(); return; }
  if (e.key === '?') { shortcuts(); e.preventDefault(); return; }
  if (k === 't' && !e.shiftKey) { applyTheme(THEMES[(THEMES.indexOf(readTheme()) + 1) % 3]); e.preventDefault(); }
});

export const SHORTCUTS = [
  ['Everywhere', [['P', 'Preflop'], ['F', 'Postflop'], ['R', 'Ranges (editor)'], ['G', 'Play vs theta'], ['M', 'My hands: review your hand histories'], ['O', 'Player models: manage the opponent profiles'], ['K', 'Tools: ICM, bubble factors, equity, structures'], ['D', 'Files in the theta folder'], ['I', 'Import hand histories'], ['⌘/Ctrl + ,', 'Settings'], ['T', 'Theme: system, light, dark'], ['?', 'This list']]],
  ['Spot and solve', [['⌘/Ctrl + Enter', 'Solve the spot'], ['Esc', 'Stop the solve (while it runs)']]],
  ['Strategy browser', [['1 – 9', 'Take action 1–9 of the decision'], ['Backspace', 'One step back on the line'], ['Home', 'Back to the first decision'], ['L', 'Lock this node (postflop)'], ['Q', 'Quiz: deal a hand from this range and choose'], ['V', 'Side by side: another player\'s range beside the grid'], ['B / W', 'Best response / Why view of the grid (postflop; again for the solved strategy)'], ['⌘/Ctrl + Z, ⇧ + ⌘/Ctrl + Z', 'Undo / redo a lock edit (postflop)'], ['← →', 'Previous / next turn or river card (postflop, at a card)']]],
  ['Hand grid (focused)', [['Arrows', 'Move between hands'], ['Enter', 'Pin the hand'], ['1 – 9 / 0', 'Show one action / all'], ['H', 'Cell height by weight'], ['E', 'EV in the cells (big grids)'], ['C', 'Copy the range'], ['Esc', 'Unpin, show all']]],
  ['Play vs theta (your turn)', [['F', 'Fold'], ['C', 'Check or call'], ['B', 'Bet or raise: the size box'], ['1 – 6', 'A size preset'], ['A', 'All-in'], ['N / Space', 'Next hand (after a hand)']]],
  ['Range editor', [['B', 'Brush'], ['E', 'Eraser'], ['⌘/Ctrl + Z', 'Undo'], ['⇧ + ⌘/Ctrl + Z', 'Redo'], ['1 – 4', 'Brush 100%, 75%, 50%, 25%']]],
];

function shortcuts() {
  const body = SHORTCUTS.map(([group, keys]) => [
    h('h3', { class: 'sec-t' }, group),
    h('div', { class: 'keys' }, keys.map(([k, d]) => [h('span', null, ...k.split(' ').map((x) => (x === '+' || x === '–' || x === '/' ? ` ${x} ` : h('kbd', null, x)))), h('span', null, d)])),
  ]);
  dialog({ title: 'Keyboard shortcuts', body, width: 560 });
}


// ---------- busy, leaving, the desktop window ----------

/** A solve or a job runs on this page: the preflop solver, or a progress bar on screen. */
export function busy() {
  if (solver.busy()) return true;
  if (statusEl.childElementCount) return true;
  return [...main.querySelectorAll('.pb')].some((p) => !p.hidden && !p.closest('[hidden]'));
}

const askBeforeLeaving = () => settings.get('confirmLeave') !== false && !leavingForUpdate() && busy();
window.addEventListener('beforeunload', (e) => {
  if (!askBeforeLeaving()) return;
  e.preventDefault();
  e.returnValue = '';
});

// The desktop shell (crates/theta-desktop) closes its window through the page and reports downloads.
window.addEventListener('theta-desktop-download', (event) => {
  const { name, path, success } = event.detail || {};
  if (success) toast(path ? `Saved ${path}` : `Saved ${name || 'the file'} to the Downloads folder`);
  else toast(`${name || 'The file'} could not be saved to the Downloads folder.`, 'error');
});
let askingClose = false;
window.pieDesktop = {
  /** The window is being closed: asks while a solve runs, then tells the shell to go on. */
  async requestClose() {
    if (askingClose) return;
    const close = () => { window.location.href = 'theta-desktop://close'; };
    if (!askBeforeLeaving()) { close(); return; }
    askingClose = true;
    try {
      const ok = await dialog({ title: 'Close theta?', body: h('p', null, 'A solve is running. Closing the program stops it; what is not saved is lost.'), buttons: [['Keep working', null], ['Close the program', true, 'danger']] });
      if (ok) close();
    } finally { askingClose = false; }
  },
};

installUpdates(updateEl, { busy });
