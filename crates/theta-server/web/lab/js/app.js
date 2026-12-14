// theta Lab: the third web interface, laid out like a study site: a dark sidebar of
// sections on the left, pages on the right, and a solution viewer with the matrix, the
// table and the hand details side by side (viewer.js). The forms and tools are Studio's
// (../../studio/js/), drawn in this interface's colours by lab.css.

import { getOperations } from '../../js/api.js';
import { CASH_PRESETS, cashPage, defaultCashForm } from '../../studio/js/cash.js';
import { openFile } from '../../studio/js/files.js';
import { icmPage } from '../../studio/js/icm.js';
import { TOPICS, explain } from '../../studio/js/learn.js';
import { rangesPage } from '../../studio/js/ranges.js';
import { recentList } from '../../studio/js/recent.js';
import { reviewPage } from '../../studio/js/review.js';
import * as solver from '../../studio/js/solve.js';
import { PRESETS, applyPreset, defaultForm, tournamentForm } from '../../studio/js/spot.js';
import { card, clear, confirm, h, setFilePicker, setLearnMode, toast } from '../../studio/js/ui.js';
import { icon } from './icons.js';
import { labPickFile, libraryPage } from './library.js';
import { guardMemory, planSolve } from './plan.js';
import { viewerPage } from './viewer.js';

// Explanations on hover, and the web-style file dialogs, for every page Lab borrows from Studio.
setLearnMode('hover');
setFilePicker(labPickFile);
// The memory question and the time estimate of full-hand solves.
solver.setMemoryGuard(guardMemory);
solver.setPlanner(planSolve);

const readPref = (key, fallback) => { try { const v = JSON.parse(localStorage.getItem(key)); return v ?? fallback; } catch { return fallback; } };
const writePref = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* refused */ } };

// ---------- state shared with Studio (the same forms in both) ----------

const savedForms = readPref('studio.forms', {}) || {};
const state = {
  tournamentForm: savedForms.tournament ? { ...defaultForm(), ...savedForms.tournament } : defaultForm(),
  cashForm: savedForms.cash || null,
};
function saveForms() {
  try { current?.page?.dispose?.(); } catch (e) { console.error(e); }
  writePref('studio.forms', { tournament: state.tournamentForm, cash: state.cashForm });
}

function startSolve(spot) {
  solver.solve(spot);
  location.hash = '#/results';
}

function openSpot(kind, form) {
  if (kind === 'cash') {
    state.cashForm = form;
    location.hash = '#/cash';
    if (current?.route === 'cash') render(true);
  } else {
    state.tournamentForm = form;
    location.hash = '#/spot';
    if (current?.route === 'spot') render(true);
  }
}

function cashPresetForm(id) {
  const p = CASH_PRESETS[id];
  return { ...defaultCashForm(), ...p.form, preset: id, stacks: Array(p.form.players).fill(p.form.stack), name: p.title };
}

// ---------- pages ----------

const NAV = [
  [null, [['home', 'Home', 'home']]],
  ['Solve', [['spot', 'Tournament Spot', 'spot'], ['cash', 'Cash Game', 'cash']]],
  ['Solutions', [['results', 'Solution Viewer', 'grid']]],
  ['Tools', [['icm', 'ICM and Satellites', 'trophy'], ['review', 'Hand Review', 'review'], ['ranges', 'Ranges and Equity', 'ranges']]],
  ['Library', [['files', 'Open and Save', 'folder'], ['learn', 'Learn', 'book']]],
];

const PAGES = {
  home: { title: 'Home', make: homePage },
  spot: { title: 'Tournament Spot', make: spotPage },
  cash: { title: 'Cash Game', make: () => titled('Cash Game', cashPage({ state, startSolve })) },
  results: { title: 'Solution Viewer', make: () => viewerPage({ onSolve: startSolve, onChangeSolution: (spot) => (spot?.form ? openSpot(spot.kind === 'cash' ? 'cash' : 'tournament', spot.form) : (location.hash = spot?.kind === 'cash' ? '#/cash' : '#/spot')) }), wide: true },
  icm: { title: 'ICM and Satellites', make: () => titled('ICM and Satellites', icmPage({ state })) },
  review: { title: 'Hand Review', make: () => titled('Hand Review', reviewPage({ state, openSpot })) },
  ranges: { title: 'Ranges and Equity', make: () => titled('Ranges and Equity', rangesPage()) },
  files: { title: 'Open and Save', make: () => libraryPage({ openSpot, startSolve }) },
  learn: { title: 'Learn', make: learnPage },
};

/** A Studio page under this interface's page title. Studio's own heading is hidden by lab.css. */
function titled(title, page) {
  const el = h('div', { class: 'page lab-page' }, h('h1', { class: 'lab-title' }, title), page.el);
  return { el, dispose: page.dispose };
}

function spotPage() {
  const page = tournamentForm({ form: state.tournamentForm, onSolve: startSolve, busy: solver.busy });
  const el = h('div', { class: 'page lab-page' }, h('h1', { class: 'lab-title' }, 'Tournament Spot'), page.el);
  return { el, dispose: () => { state.tournamentForm = page.form; } };
}

function homePage() {
  const run = solver.current;
  const essentials = [
    ...Object.entries(PRESETS).map(([id, p]) => ({ name: p.title, text: p.text, kind: 'MTT', start: () => { state.tournamentForm = applyPreset(state.tournamentForm, id); location.hash = '#/spot'; } })),
    ...Object.entries(CASH_PRESETS).map(([id, p]) => ({ name: `Cash ${p.title}`, text: p.text, kind: 'Cash', start: () => { state.cashForm = cashPresetForm(id); location.hash = '#/cash'; } })),
  ];
  const list = h('div', { class: 'lab-list' }, essentials.map((e) => {
    const b = h('button', { type: 'button', class: 'lab-btn small' }, 'Start');
    b.addEventListener('click', e.start);
    return h('div', { class: 'lab-list-row', title: e.text }, h('span', { class: 'nm' }, e.name), h('span', { class: 'kind' }, e.kind), b);
  }));
  const recent = recentList().slice(0, 8);
  const recentRows = recent.map((r) => {
    const b = h('button', { type: 'button', class: 'lab-btn small' }, 'Open');
    b.addEventListener('click', () => openFile(r.path, { openSpot, startSolve, entry: r }).catch((e) => toast(e.message, 'error')));
    return h('div', { class: 'lab-list-row' }, h('span', { class: 'nm', title: r.path }, r.name || r.path), h('span', { class: 'kind' }, r.engine === 'monte_carlo' ? 'Full hand' : r.kind === 'cash' ? 'Cash' : 'Preflop'), h('span', { class: 'kind' }, new Date(r.at).toLocaleDateString()), b);
  });
  const cta = h('a', { class: 'btn', href: '#/spot' }, 'Solve a Spot');
  const cta2 = h('a', { class: 'btn secondary', href: '#/cash' }, 'Cash Game');
  const el = h('div', { class: 'page lab-page' },
    h('h1', { class: 'lab-title' }, 'Home'),
    h('section', { class: 'lab-hero' },
      h('div', { class: 'lab-hero-text' },
        h('span', { class: 'lab-pill' }, run ? (solver.busy() ? 'Solving now' : 'Last solution ready') : 'theta solver'),
        h('h2', null, 'Study the spots you actually play.'),
        h('p', null, 'Satellite bubbles, final tables and PKOs with ICM, FGS or chip EV, and your live cash games with straddles and bet caps. Solve them here and read the strategy hand by hand.'),
        h('div', { class: 'row' }, cta, cta2),
        run ? h('a', { class: 'lab-hero-link', href: '#/results' }, icon('grid', 16), `${run.spot.name}: open the solution`) : null),
      h('div', { class: 'lab-hero-art', 'aria-hidden': 'true' }, heroMatrix())),
    h('div', { class: 'lab-home-cols' },
      h('section', null, h('h2', { class: 'lab-h2' }, 'Essential spots'), h('div', { class: 'lab-panel' }, list)),
      h('section', null, h('div', { class: 'lab-h2-row' }, h('h2', { class: 'lab-h2' }, 'Recent solutions'), h('a', { class: 'lab-btn small pill', href: '#/files' }, 'View all')),
        h('div', { class: 'lab-panel' }, recentRows.length ? h('div', { class: 'lab-list' }, recentRows) : h('p', { class: 'lab-note pad' }, 'Saved hands and spots appear here.')))));
  return { el };
}

/** A decorative 13x13 matrix for the start page, in the action colours. */
function heroMatrix() {
  const wrap = h('div', { class: 'lab-hero-matrix' });
  for (let r = 0; r < 13; r++) {
    for (let c = 0; c < 13; c++) {
      const strength = 26 - r - c + (r === c ? 6 : 0) + (c > r ? 2 : 0);
      const i = h('i');
      i.style.background = strength > 18 ? 'var(--a-bet1)' : strength > 14 ? `linear-gradient(to right, var(--a-call) 45%, var(--a-bet1) 45%)` : strength > 11 ? 'linear-gradient(to right, var(--a-fold) 60%, var(--a-call) 60%)' : 'var(--a-fold)';
      wrap.append(i);
    }
  }
  return wrap;
}

function learnPage() {
  const el = h('div', { class: 'page lab-page' },
    h('h1', { class: 'lab-title' }, 'Learn'),
    h('div', { class: 'cards-2' }, Object.keys(TOPICS).map((t) => {
      const panel = explain(t);
      panel.classList.remove('explain');
      return card(null, { label: TOPICS[t].title }, panel);
    })));
  return { el };
}

// ---------- frame ----------

let current = null;
const nav = h('nav', { class: 'lab-nav', 'aria-label': 'Main' });
const main = h('main', { class: 'lab-main', id: 'main', tabIndex: -1 });
const runChip = h('span', { class: 'lab-chip', hidden: true });

function buildFrame() {
  const side = h('aside', { class: 'lab-side' });
  const toggle = h('button', { type: 'button', class: 'lab-collapse', title: 'Collapse the sidebar' }, icon('collapse', 18));
  const app = h('div', { class: 'lab-app' });
  if (readPref('lab.collapsed', false)) app.classList.add('collapsed');
  toggle.addEventListener('click', () => {
    app.classList.toggle('collapsed');
    writePref('lab.collapsed', app.classList.contains('collapsed'));
  });
  side.append(h('div', { class: 'lab-logo' }, h('a', { href: '#/', class: 'lab-wordmark', 'aria-label': 'theta Lab, home' }, h('span', { class: 'w1' }, 'theta'), h('span', { class: 'w2' }, 'Lab')), toggle));
  for (const [group, items] of NAV) {
    if (group) nav.append(h('div', { class: 'lab-group' }, group));
    for (const [route, title, ico] of items) {
      const a = h('a', { href: `#/${route}`, 'data-route': route, title }, icon(ico), h('span', null, title));
      if (route === 'results') a.append(runChip);
      nav.append(a);
    }
  }
  const studio = h('button', { type: 'button', class: 'lab-navbtn', title: 'Switch to Studio. Your choice is remembered in this browser.' }, icon('swap'), h('span', null, 'Studio Interface'));
  studio.addEventListener('click', () => switchTo('studio', '../studio/'));
  const classic = h('button', { type: 'button', class: 'lab-navbtn', title: 'The full interface with every function (HRC-style menus and docks). Your choice is remembered in this browser.' }, icon('swap'), h('span', null, 'Classic Interface'));
  classic.addEventListener('click', () => switchTo('classic', '../'));
  const appBtn = h('button', { type: 'button', class: 'lab-navbtn', title: 'The theta app: preflop and postflop study and the range editor. Your choice is remembered in this browser.' }, icon('swap'), h('span', null, 'theta app'));
  appBtn.addEventListener('click', () => switchTo('app', '../app/'));
  side.append(nav, h('div', { class: 'lab-side-foot' }, appBtn, studio, classic));
  app.append(side, main);
  document.body.append(app);
}

function switchTo(choice, href) {
  if (solver.busy()) toast('The calculation keeps running on the server.');
  writePref('pie.ui', choice);
  location.href = href;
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
    page = { el: h('div', { class: 'page lab-page' }, h('div', { class: 'error-box' }, `This page failed to open: ${e.message}`)) };
  }
  current = { route, page };
  main.classList.toggle('wide', !!PAGES[route].wide);
  clear(main).append(page.el);
  main.scrollTop = 0;
  document.title = `${PAGES[route].title} | theta Lab`;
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
  runChip.textContent = typeof frac === 'number' && frac > 0 ? `${Math.round(frac * 100)}%` : 'Live';
}

buildFrame();
window.addEventListener('hashchange', () => render());
solver.on(drawRunChip);
getOperations().then(() => { render(); solver.restore(); }, (e) => {
  clear(main).append(h('div', { class: 'page lab-page' }, h('div', { class: 'error-box' }, e.message)));
});
window.addEventListener('pagehide', saveForms);
window.addEventListener('beforeunload', (e) => {
  if (solver.busy()) { e.preventDefault(); e.returnValue = ''; }
});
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
