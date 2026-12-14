// theta Studio: entry point. The frame (top bar, navigation), the pages by hash route,
// the theme and the switch to the classic interface.

import { getOperations } from '../../js/api.js';
import { cashPage } from './cash.js';
import { filesPage } from './files.js';
import { icmPage } from './icm.js';
import { TOPICS, explain } from './learn.js';
import { rangesPage } from './ranges.js';
import { recentList } from './recent.js';
import { resultsPage } from './results.js';
import { reviewPage } from './review.js';
import * as solver from './solve.js';
import { PRESETS, applyPreset, defaultForm, tournamentForm } from './spot.js';
import { card, clear, confirm, fmt, h, toast } from './ui.js';

const THEMES = ['system', 'light', 'dark'];
const readPref = (key, fallback) => { try { const v = JSON.parse(localStorage.getItem(key)); return v ?? fallback; } catch { return fallback; } };
const writePref = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* refused */ } };

function applyTheme(theme) {
  if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
}

// ---------- shared page state ----------

// The forms as the user left them, kept in this browser.
const savedForms = readPref('studio.forms', {}) || {};
export const state = {
  tournamentForm: savedForms.tournament ? { ...defaultForm(), ...savedForms.tournament } : defaultForm(),
  cashForm: savedForms.cash || null,
};
function saveForms() {
  try { current?.page?.dispose?.(); } catch (e) { console.error(e); }
  writePref('studio.forms', { tournament: state.tournamentForm, cash: state.cashForm });
}

/** Solves a spot and shows the results page. */
export function startSolve(spot) {
  solver.solve(spot);
  location.hash = '#/results';
}

// ---------- pages ----------

const NAV = [
  ['Solve', [['spot', 'Tournament spot'], ['cash', 'Cash game'], ['results', 'Results']]],
  ['Tools', [['icm', 'ICM and satellites'], ['review', 'Hand review'], ['ranges', 'Ranges and equity']]],
  ['Library', [['files', 'Open and save'], ['learn', 'Learn']]],
];

const PAGES = {
  home: { title: 'Start', make: homePage },
  spot: { title: 'Tournament spot', make: spotPage },
  cash: { title: 'Cash game', make: () => cashPage({ state, startSolve }) },
  results: { title: 'Results', make: () => withHead('Results', null, resultsPage()) },
  icm: { title: 'ICM and satellites', make: () => icmPage({ state }) },
  review: { title: 'Hand review', make: () => reviewPage({ state, openSpot }) },
  ranges: { title: 'Ranges and equity', make: () => rangesPage() },
  files: { title: 'Open and save', make: () => filesPage({ state, openSpot, startSolve }) },
  learn: { title: 'Learn', make: learnPage },
};

/** A page with a heading and the page object's element under it. */
function withHead(title, sub, page) {
  const el = h('div', { class: 'page' }, page.el);
  return { el, dispose: page.dispose };
}

/** Opens a form in the tournament or cash page. */
export function openSpot(kind, form) {
  if (kind === 'cash') {
    state.cashForm = form;
    location.hash = '#/cash';
  } else {
    state.tournamentForm = form;
    location.hash = '#/spot';
    if (current?.route === 'spot') render(true);
  }
}

function spotPage() {
  const page = tournamentForm({ form: state.tournamentForm, onSolve: startSolve, busy: solver.busy });
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Tournament spot'), h('p', null, 'Stacks, payouts and the model. Solve it, then read the ranges seat by seat.'))),
    page.el);
  return { el, dispose: () => { state.tournamentForm = page.form; } };
}

function homePage() {
  const go = (hash, preset) => () => {
    if (preset) state.tournamentForm = applyPreset(state.tournamentForm, preset);
    location.hash = hash;
  };
  const tile = (title, text, onClick) => {
    const b = h('button', { type: 'button', class: 'tile' }, h('strong', null, title), h('span', null, text));
    b.addEventListener('click', onClick);
    return b;
  };
  const recent = recentList().slice(0, 6);
  const run = solver.current;
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Start'), h('p', null, 'Solve a spot with your own stacks and payouts, check a satellite bubble, review your all-ins.'))),
    run ? card('Current calculation', { actions: [h('a', { class: 'btn small', href: '#/results' }, 'Open results')] },
      h('p', { class: 'muted' }, `${run.spot.name}: ${solver.busy() ? 'calculating' : run.state === 'failed' ? 'failed' : 'ready'}.`)) : null,
    card('Solve a spot', null, h('div', { class: 'tiles' },
      tile(PRESETS.satellite.title, PRESETS.satellite.text, go('#/spot', 'satellite')),
      tile(PRESETS.bubble.title, PRESETS.bubble.text, go('#/spot', 'bubble')),
      tile(PRESETS.final.title, PRESETS.final.text, go('#/spot', 'final')),
      tile(PRESETS.pko.title, PRESETS.pko.text, go('#/spot', 'pko')),
      tile('Live cash game', 'Washington 1-3 and 3-5-10 with straddle, rake and bet caps.', go('#/cash')))),
    h('div', { class: 'cards-2' },
      card('Tools', null, h('div', { class: 'tiles' },
        tile('Bubble factors', 'How much more a loss costs than a win gains, seat by seat.', go('#/icm')),
        tile('Review my hands', 'Import hand histories and find push-or-fold mistakes.', go('#/review')),
        tile('Equity', 'Two or three ranges against each other.', go('#/ranges')))),
      card('Recent', { actions: [h('a', { class: 'btn ghost small', href: '#/files' }, 'All files')] },
        recent.length
          ? h('table', { class: 'tbl' }, h('tbody', null, recent.map((r) => h('tr', null,
            h('td', null, h('a', { href: '#/files', title: r.path }, r.name || r.path)),
            h('td', { class: 'muted small' }, r.engine === 'monte_carlo' ? 'Full hand' : 'Push or fold'),
            h('td', { class: 'num muted small' }, new Date(r.at).toLocaleDateString())))))
          : h('p', { class: 'muted' }, 'Saved hands and spots appear here.'))));
  return { el };
}

function learnPage() {
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Learn'), h('p', null, 'The ideas behind the numbers, for a GTO Wizard user. The same notes open next to each setting with the "Explain" links.'))),
    h('div', { class: 'cards-2' }, Object.keys(TOPICS).map((t) => {
      const panel = explain(t);
      panel.classList.remove('explain');
      return card(null, { label: TOPICS[t].title }, panel);
    })));
  return { el };
}

// ---------- frame ----------

let current = null;
const nav = h('nav', { class: 'sidenav', 'aria-label': 'Main' });
const main = h('main', { class: 'content', id: 'main', tabIndex: -1 });
const runChip = h('a', { class: 'run-chip', href: '#/results', hidden: true });

function buildFrame() {
  const themeButton = h('button', { type: 'button', title: 'System, light or dark' });
  const drawTheme = () => { themeButton.textContent = `Theme: ${readPref('pie.pref.theme', 'system')}`; };
  themeButton.addEventListener('click', () => {
    const next = THEMES[(THEMES.indexOf(readPref('pie.pref.theme', 'system')) + 1) % THEMES.length];
    writePref('pie.pref.theme', next);
    applyTheme(next);
    drawTheme();
  });
  drawTheme();
  const classic = h('button', { type: 'button', title: 'The full interface with every function (HRC-style menus and docks). Your choice is remembered in this browser.' }, 'Classic interface');
  classic.addEventListener('click', () => {
    if (solver.busy()) toast('The calculation keeps running on the server; its results stay in Studio.');
    writePref('pie.ui', 'classic');
    location.href = '../';
  });
  const lab = h('button', { type: 'button', title: 'Switch to Lab, the dark interface with the matrix and the table side by side. Your choice is remembered in this browser.' }, 'Lab interface');
  lab.addEventListener('click', () => {
    writePref('pie.ui', 'lab');
    location.href = '../lab/';
  });
  const appBtn = h('button', { type: 'button', title: 'The theta app: preflop and postflop study and the range editor. Your choice is remembered in this browser.' }, 'theta app');
  appBtn.addEventListener('click', () => { writePref('pie.ui', 'app'); location.href = '../app/'; });
  for (const [group, items] of NAV) {
    nav.append(h('div', { class: 'group' }, group));
    for (const [route, title] of items) nav.append(h('a', { href: `#/${route}`, 'data-route': route }, title));
  }
  nav.append(h('p', { class: 'nav-foot' }, 'Functions not shown here (tracker databases, line statistics, scripts, exports) are in the classic interface.'));
  document.body.append(h('div', { class: 'app' },
    h('header', { class: 'topbar' },
      h('a', { class: 'brand', href: '#/' }, 'theta', h('span', null, 'Studio')),
      h('div', { class: 'spacer' }), runChip, themeButton, appBtn, lab, classic),
    nav, main));
}

function routeOf() {
  const m = /^#\/([a-z]*)/.exec(location.hash);
  return m && PAGES[m[1]] ? m[1] : 'home';
}

function render(force = false) {
  const route = routeOf();
  if (!force && current?.route === route) return;
  saveForms();
  let page;
  try {
    page = PAGES[route].make();
  } catch (e) {
    console.error(e);
    page = { el: h('div', { class: 'page' }, h('div', { class: 'error-box' }, `This page failed to open: ${e.message}`)) };
  }
  current = { route, page };
  clear(main).append(page.el);
  main.scrollTop = 0;
  document.title = `${PAGES[route].title} | theta Studio`;
  for (const a of nav.querySelectorAll('a')) {
    if (a.dataset.route === route) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  }
}

function drawRunChip() {
  const run = solver.current;
  const busy = solver.busy();
  runChip.hidden = !busy;
  if (!busy) return;
  const p = run.progress || {};
  const frac = run.spot.engine === 'monte_carlo' && p.total > 0 && !run.userTarget ? p.deals / p.total : p.fraction;
  runChip.textContent = typeof frac === 'number' && frac > 0 ? `Solving ${Math.round(frac * 100)}%` : 'Solving...';
}

buildFrame();
window.addEventListener('hashchange', () => render());
solver.on(drawRunChip);
getOperations().then(() => { render(); solver.restore(); }, (e) => {
  clear(main).append(h('div', { class: 'page' }, h('div', { class: 'error-box' }, e.message)));
});
window.addEventListener('pagehide', saveForms);
window.addEventListener('beforeunload', (e) => {
  if (solver.busy()) { e.preventDefault(); e.returnValue = ''; }
});

// The desktop shell (crates/theta-desktop, see ../../js/desktop.js): where a download went, and
// the question before its window closes while a calculation runs.
window.addEventListener('theta-desktop-download', (event) => {
  const { name, path, success } = event.detail || {};
  toast(success ? `Saved ${path || name || 'the file'}` : `${name || 'The file'} could not be saved.`, success ? 'info' : 'error');
});
window.pieDesktop = {
  async requestClose() {
    if (!solver.busy() || await confirm('Close the program?', 'A calculation is running. Close the program and stop it?', 'Close the program')) {
      window.location.href = 'theta-desktop://close';
    }
  },
};

export { fmt };
