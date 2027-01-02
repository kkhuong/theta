// theta app: the shell (top bar: the sections Sims / Play / Practice / Review / Tools, the breadcrumb, Settings, the ⋯ menu:
// help, updates, about), the router (#/preflop, #/postflop, #/ranges, #/), the global keys, the shortcuts dialog, the
// restart and update lines, and the guards before leaving the page or closing the desktop window.
// Each page is a module whose `xxxPage()` returns { el, dispose?, onKey?(event) -> handled, openPath?(path, kind),
// fileActions? (the File menu of the desktop app: desktop.js setFileActions) }.

import { h, clear, icon, ICONS, dialog, dismissDialog, store, toast, problemEl } from './ui.js';
import { leavePage } from './refusals.js';
import { menuButton } from './menu.js';
import { settings } from './settings.js';
import * as solver from './solve.js';
import { installUpdates, checkForUpdates, leavingForUpdate } from './update.js';
import * as desktop from './desktop.js';
import { pausedPageText } from './paused.js';
import { brand as product, wordmark } from './brand.js';
import { clearLeftBehind } from './api.js';
import { runningButton } from './running.js';

const PAGES = {
  '': { title: 'Sims', section: 'sims', load: () => import('./home.js').then((m) => m.homePage()) },
  preflop: { title: 'Preflop', section: 'sims', key: 'p', load: () => import('./preflop.js').then((m) => m.preflopPage()) },
  postflop: { title: 'Postflop', section: 'sims', key: 'f', load: () => import('./postflop.js').then((m) => m.postflopPage()) },
  multiway: { title: '3-way', section: 'sims', load: () => import('./multiway.js').then((m) => m.multiwayPage()) },
  autosizing: { title: 'Auto sizes', section: 'sims', load: () => import('./autosizing.js').then((m) => m.autoSizingPage()) },
  library: { title: 'Library', section: 'sims', key: 'l', load: () => import('./simslibrary.js').then((m) => m.libraryPage()) },
  play: { title: 'Play', section: 'play', key: 'g', load: () => import('./play.js').then((m) => m.playPage()) },
  practice: { title: 'Practice', section: 'practice', key: 'x', load: () => import('./practice.js').then((m) => m.practicePage()) },
  hands: { title: 'My hands', section: 'review', key: 'm', load: () => import('./myhands.js').then((m) => m.myHandsPage()) },
  import: { title: 'Import', section: 'review', key: 'i', load: () => import('./importer.js').then((m) => m.importPage()) },
  tools: { title: 'Tools', section: 'tools', key: 'k', load: () => import('./tools.js').then((m) => m.toolsPage()) },
  ranges: { title: 'Range editor', section: 'tools', key: 'r', load: () => import('./editor.js').then((m) => m.editorPage()) },
  models: { title: 'Models', section: 'tools', key: 'o', load: () => import('./models.js').then((m) => m.modelsPage()) },
  files: { title: 'Files', section: 'tools', key: 'd', load: () => import('./library.js').then((m) => m.libraryPage()) },
  help: { title: 'Help', load: () => import('./help.js').then((m) => m.helpPage()) },
};

/** The pages on offer, as [address, page]: all but the paused ones (paused.js), which only a saved link still finds. */
const offeredPages = () => Object.entries(PAGES).filter(([id]) => !pausedPageText(id));

// The top bar's sections (the redesign: Sims, Play, Practice, Review, Tools): each opens its first page on offer, and is left out
// without one; a section of several pages shows them beside the bar's breadcrumb. Preflop and Postflop are reached from the Sims home.
const ALL_SECTIONS = [
  ['sims', 'Sims'],
  ['play', 'Play'],
  ['practice', 'Practice'],
  ['review', 'Review'],
  ['tools', 'Tools'],
];
const firstPageOf = (section) => offeredPages().find(([, p]) => p.section === section)?.[0];
/** [section, its name, its first page]. */
const SECTIONS = ALL_SECTIONS.map(([id, label]) => [id, label, firstPageOf(id)]).filter(([, , first]) => first !== undefined);

// ---------- one light theme ----------

// The app has one light theme (the owner, 2026-12-16): no switch. A theme an older version stored is
// forgotten; the page never reads it.
try { localStorage.removeItem('pie.pref.theme'); } catch { /* storage refused */ }

// ---------- shell ----------

const nav = h('nav', { class: 'nav', 'aria-label': 'Main' });
const links = {};
for (const [id, label, first] of SECTIONS) {
  const keys = offeredPages().filter(([, p]) => p.section === id && p.key).map(([, p]) => `${p.title} ${p.key.toUpperCase()}`);
  links[id] = h('a', { href: `#/${first}`, title: keys.length ? `${label}: ${keys.join(', ')}` : label }, label);
  nav.append(links[id]);
}
// The breadcrumb beside the sections: Sims › Postflop › Ks7d2c, or a section's pages (Review: My hands · Import).
const crumbEl = h('nav', { class: 'bar-crumb', 'aria-label': 'Breadcrumb' });
let pageCrumbs = null;
/**
 * The page's place under its section, as [label, href?] steps after the section (the last one is the page
 * itself): `setCrumbs(['Postflop', '#/postflop'], ['Ks7d2c'])`. null: the page's title.
 */
export function setCrumbs(...steps) {
  pageCrumbs = steps.length && steps[0] ? steps : null;
  drawCrumbs();
}
function drawCrumbs() {
  const page = PAGES[routeId ?? ''] || PAGES[''];
  const sec = SECTIONS.find(([id]) => id === page.section);
  const siblings = offeredPages().filter(([, p]) => p.section && p.section === page.section);
  if (!sec) { clear(crumbEl, h('span', { class: 'bc-here', 'aria-current': 'page', title: page.title }, page.title)); return; }
  crumbEl.classList.toggle('bc-tabs', page.section !== 'sims' && siblings.length > 1);
  if (page.section !== 'sims' && siblings.length > 1) {
    // A section of several pages: its pages as tabs.
    clear(crumbEl, siblings.map(([id, p]) => (id === routeId
      ? h('span', { class: 'bc-tab bc-here', 'aria-current': 'page' }, p.title)
      : h('a', { class: 'bc-tab', href: `#/${id}`, title: p.key ? `${p.title} (${p.key.toUpperCase()})` : p.title }, p.title))));
    return;
  }
  const steps = routeId ? (pageCrumbs || [[page.title]]) : [];
  if (!steps.length) { clear(crumbEl); return; }
  const out = [h('a', { href: `#/${sec[2]}` }, sec[1])];
  steps.forEach(([label, href], i) => {
    out.push(h('span', { class: 'bc-sep', 'aria-hidden': 'true' }, '›'));
    out.push(i < steps.length - 1 && href ? h('a', { href }, label) : h('span', { class: 'bc-here', 'aria-current': 'page', title: label }, label));
  });
  clear(crumbEl, out);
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
const helpBtn = h('button', { type: 'button', class: 'btn ghost icon-only bar-keys', 'aria-label': 'Keyboard shortcuts', title: 'Keyboard shortcuts (?)' }, icon(ICONS.keyboard));
helpBtn.addEventListener('click', shortcuts);

const brand = h('a', { class: 'brand', href: '#/', 'aria-label': product.name }, ...wordmark());
const settingsLink = h('button', { type: 'button', class: 'bar-settings', title: 'Settings (⌘,)', onclick: () => openSettings() }, 'Settings');
const bar = h('header', { class: 'bar' }, brand, nav, crumbEl, h('div', { class: 'bar-spacer' }), statusEl, runningButton(reopen), settingsLink, helpBtn, moreBtn);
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
      h('span', null, info?.binary_newer ? 'theta was rebuilt or updated after this server started.' : 'This page is newer than the theta-website that is running.',
        ' Save your work and restart theta-website, then reload the page.'),
      h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { restartEl.hidden = true; } }, 'Dismiss'));
    restartEl.hidden = false;
  } catch { /* an older server: nothing to compare */ }
}

/** The page may show what runs (a solve) at the top right; the server's memory is added while it runs. */
const memEl = h('span', { class: 'small faint num', title: 'Memory of theta-website and free memory of the machine' });
export function setStatus(...children) {
  clear(statusEl, ...children);
  if (children.length) statusEl.append(memEl);
}
setInterval(async () => {
  if (!statusEl.childElementCount) return;
  try {
    const s = await fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
    const gb = (b) => `${(b / 1e9).toFixed(1)} GB`;
    memEl.textContent = `${gb(s.memory.process)} used, ${gb(s.memory.available)} free`;
  } catch { memEl.textContent = ''; }
}, 2000);

// ---------- router ----------

/** What a saved link to a paused page opens. */
const pausedPage = (title, text) => ({ el: h('div', { class: 'empty' }, h('h2', null, title), h('p', null, text), h('a', { class: 'btn', href: '#/' }, 'Back to Sims')) });

let current = null;
let routeId = null;
/** Goes to a page; the one on screen is loaded again. */
function reopen(page) {
  if (routeId !== page) { location.hash = `#/${page}`; return; }
  routeId = null;
  route();
}
/** The steps of the browser's history are numbered, to tell Back from a link. */
let step = Number(window.history.state?.step) || 0;
/** Back with a dialog open closes the dialog, as on a phone, and the page behind it stays. */
function backClosedDialog() {
  const to = Number(window.history.state?.step);
  const back = window.history.state?.step != null && to < step;
  if (window.history.state?.step == null) window.history.replaceState({ step: step + 1 }, '');
  const top = back ? [...document.querySelectorAll('dialog[open]')].pop() : null;
  if (top) { window.history.go(step - to); dismissDialog(top); return true; }
  step = Number(window.history.state.step);
  return false;
}
async function route() {
  const id = (location.hash.replace(/^#\/?/, '').split(/[/?]/)[0]) || '';
  const page = PAGES[id] ? id : '';
  if (page === routeId && current) return;
  pageCrumbs = null;
  try { current?.dispose?.(); } catch (e) { console.error(e); }
  // (What went wrong on a page is not about the next one.)
  document.querySelectorAll('.toast-error').forEach((t) => t.remove());
  desktop.setFileActions(null);
  routeId = page;
  for (const [k, a] of Object.entries(links)) { if (k === PAGES[page].section) a.setAttribute('aria-current', 'page'); else a.removeAttribute('aria-current'); }
  drawCrumbs();
  document.title = page ? `${PAGES[page].title} - theta` : 'theta';
  leavePage(main);
  clear(main, h('div', { class: 'empty' }, h('p', { class: 'muted' }, 'Loading…')));
  try {
    const paused = pausedPageText(page);
    const p = paused ? pausedPage(PAGES[page].title, paused) : await PAGES[page].load();
    if (routeId !== page) { p.dispose?.(); return; }
    current = p;
    desktop.setFileActions(p.fileActions || null);
    clear(main, p.el);
    store.set('lastPage', page);
  } catch (e) {
    console.error(e);
    clear(main, h('div', { class: 'empty' }, h('h2', null, 'This page did not load'), problemEl(e)));
  }
}
window.addEventListener('hashchange', () => { if (!backClosedDialog()) route(); });
if (window.history.state?.step == null) window.history.replaceState({ step }, '');
route();

// ---------- keys ----------

const typing = (t) => t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
document.addEventListener('keydown', (e) => {
  if (e.defaultPrevented || document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === ',') { openSettings(); e.preventDefault(); return; }
  if (current?.onKey?.(e)) { e.preventDefault(); return; }
  if (e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
  const k = e.key.toLowerCase();
  const page = offeredPages().find(([, p]) => p.key === k && !e.shiftKey);
  if (page) { location.hash = `#/${page[0]}`; e.preventDefault(); return; }
  if (e.key === '?') { shortcuts(); e.preventDefault(); }
});

export const SHORTCUTS = [
  ['Everywhere', [['P', 'Preflop spot'], ['F', 'Postflop spot'], ['R', 'Range editor'], ['G', 'Play vs theta'], ['M', 'My hands: review your hand histories'], ['X', 'Practice: your leaks dealt again'], ['O', 'Player models: manage the opponent profiles'], ['K', 'Tools: ICM, bubble factors, equity, structures'], ['D', 'Files in the theta folder'], ['I', 'Import hand histories'], ['⌘ + ,', 'Settings'], ['?', 'This list']]],
  ['Spot and solve', [['⌘ + Enter', 'Solve the spot'], ['Esc', 'Stop the solve (while it runs)']]],
  ['Strategy browser', [['1 – 9', 'Take action 1–9 of the decision'], ['Backspace', 'One step back on the line'], ['Home', 'Back to the first decision'], ['L', 'Lock this node (postflop)'], ['Q', 'Quiz: deal a hand from this range and choose'], ['V', 'Side by side: another player\'s range beside the grid'], ['B / W', 'Best response / Why view of the grid (postflop; again for the solved strategy)'], ['⌘ + Z, ⇧ + ⌘ + Z', 'Undo / redo a lock edit (postflop)'], ['← →', 'Previous / next turn or river card (postflop, at a card)']]],
  ['Hand grid (focused)', [['Arrows', 'Move between hands'], ['Enter', 'Pin the hand'], ['1 – 9 / 0', 'Show one action / all'], ['H', 'Cell height by weight'], ['E', 'EV in the cells (big grids)'], ['C', 'Copy the range'], ['Esc', 'Unpin, show all']]],
  ['Play vs theta (your turn)', [['F', 'Fold'], ['C', 'Check or call'], ['B', 'Bet or raise: the size box'], ['1 – 6', 'A size preset'], ['A', 'All-in'], ['N / Space', 'Next hand (after a hand)']]],
  ['Practice', [['1 – 9', 'Pick an action'], ['Space / Enter', 'Next hand (after the answer)']]],
  ['Range editor', [['B', 'Brush'], ['E', 'Eraser'], ['⌘ + Z', 'Undo'], ['⇧ + ⌘ + Z', 'Redo'], ['1 – 4', 'Brush 100%, 75%, 50%, 25%']]],
];

/** The shortcuts of what is on offer: without the keys that open a paused page, and without the group of its own keys. */
export function offeredShortcuts() {
  const paused = Object.entries(PAGES).filter(([id]) => pausedPageText(id)).map(([, p]) => p);
  return SHORTCUTS.filter(([group]) => !paused.some((p) => p.title === group))
    .map(([group, keys]) => [group, group === 'Everywhere' ? keys.filter(([k]) => !paused.some((p) => p.key?.toUpperCase() === k)) : keys]);
}

function shortcuts() {
  const body = offeredShortcuts().map(([group, keys]) => [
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

// Results not saved anywhere (desktop app: a lock edit after the autosave, an autosave that failed) count as well.
const unsavedWork = () => busy() || desktop.edited();
const askBeforeLeaving = () => settings.get('confirmLeave') !== false && !leavingForUpdate() && unsavedWork();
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
      const text = busy() ? 'A solve is running. Closing the program stops it; what is not saved is lost.' : 'Some results are not saved. Closing the program loses them.';
      const ok = await dialog({ title: 'Close theta?', body: h('p', null, text), buttons: [['Keep working', null], ['Close the program', true, 'danger']] });
      if (ok) close();
    } finally { askingClose = false; }
  },
};

installUpdates(updateEl, { busy });

// ---------- the desktop app: File menu, files from outside, the unsaved-changes mark ----------

desktop.installDesktop({
  // A file from Finder / Explorer, a drop, Open… or Open Recent: to its page.
  open: (path) => import('./files.js').then((f) => f.routeOpen(path, routeId, current?.openPath)).catch((e) => toast(e, 'error')),
  menu: (id, message) => {
    if (id === 'error') toast(message, 'error');
    else if (id === 'new') location.hash = '#/';
    else if (id === 'settings') openSettings();
    else if (id === 'about') import('./about.js').then((x) => x.openAbout());
    else if (id === 'help') location.hash = '#/help';
    else if (id === 'shortcuts') shortcuts();
    else if (['save', 'save-as', 'save-setup', 'export-hrcz'].includes(id)) toast('Nothing to save on this page.');
  },
});
// The preflop hand: a solve running or results not saved anywhere.
solver.on(() => { desktop.mark('preflop', busy() || solver.unsaved()); desktop.refreshMenu(); });
// What closed windows left: not the last solves, which their pages show again.
clearLeftBehind().catch(() => {});
