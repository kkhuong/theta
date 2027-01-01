// theta app: the Sims home (the redesign's Home board; the Library's layout A, the owner 2026-12-20): two entries,
// Library (the formats with their counts, the search) and New sim (Tournament spot, Postflop spot, Cash game, Open a
// file); Continue (the last spots and the recent files: the desktop app's Open Recent list, with the autosaves of the
// Sims folder, or this browser's); Favourites (Library spots) and the tournaments set up in the Quick MTT form.

import { inChips, shown } from './amounts.js';
import { h, clear, store, kv, problemEl } from './ui.js';
import { recent } from './files.js';
import { fs } from './api.js';
import * as desktop from './desktop.js';
import { tournaments, tournamentFacts, forgetTournament, startPreflop, when } from './simsstore.js';
import { librarySummary, libraryFolders, srcBadge, stateEl, lens } from './simslibrary.js';

/** A row of the lists. @typedef {{ title: string, sub?: import('#types/ui').Child, right?: import('#types/ui').Child, href?: string, onOpen?: (e: MouseEvent) => void, onRemove?: () => void, tip?: string }} Row */

/** @type {Record<string, string>} */
const KIND_LABEL = { preflop: 'Preflop', postflop: 'Postflop', multiway: '3-way', setup: 'Setup' };
const MOD = () => (/Mac/.test(navigator.platform) ? '⌘O' : 'Ctrl+O');

export function homePage() {
  /** @param {string} title @param {string} text @param {(() => unknown) | null} run @param {{ href?: string, attrs?: { title?: string } }} [extra] */
  const start = (title, text, run, extra = {}) => {
    const a = h('a', { class: 'lb-chipbtn', href: extra.href || '#/', ...extra.attrs, title: [text, extra.attrs?.title].filter(Boolean).join('\n') }, h('b', null, title));
    a.addEventListener('click', (e) => { if (run) { e.preventDefault(); run(); } });
    return a;
  };
  const openFile = () => {
    if (desktop.isDesktop()) window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'open' } }));
    else location.hash = '#/files';
  };
  const starts = h('div', { class: 'lb-entry-row', 'aria-label': 'Start a spot' },
    start('Tournament spot', 'ICM over the field: payouts, players left, stacks', () => startPreflop('quick', store.get('preflop.qForm', null)), { attrs: { title: 'The Quick MTT form (P)' } }),
    start('Postflop spot', 'Positions, stacks, board and sizes', null, { href: '#/postflop', attrs: { title: 'Postflop (F)' } }),
    start('Cash game', 'Rake, straddles, live presets', () => startPreflop('cash')),
    start('Open a file', desktop.isDesktop() ? `theta, HRC (${MOD()} or drop a file)` : 'theta, HRC files in the theta folder', openFile, { attrs: { title: desktop.isDesktop() ? `Open… (${MOD()})` : 'Files in the theta folder (D)' } }));

  // ---------- Continue: the last spots, then the recent files ----------
  const contList = h('div', { class: 'sh-rows' });
  /** @param {Row} options */
  const row = ({ title, sub, right, href = '#/', onOpen, onRemove, tip }) => {
    const a = h('a', { class: 'sh-row', href, title: tip || null },
      h('span', { class: 'sh-row-main' }, h('span', { class: 'sh-row-t' }, title), sub ? h('span', { class: 'sh-row-s' }, sub) : null),
      right ? h('span', { class: 'sh-row-r' }, right) : null);
    if (onOpen) a.addEventListener('click', onOpen);
    if (!onRemove) return a;
    const x = h('button', { type: 'button', class: 'sh-row-x', title: 'Remove from the list (the file stays)', 'aria-label': `Remove ${title} from the list` }, '×');
    x.addEventListener('click', (e) => { e.preventDefault(); onRemove(); });
    return h('div', { class: 'sh-row-wrap' }, a, x);
  };
  async function drawContinue() {
    const rows = [];
    const last = store.get('preflop.lastSpot', /** @type {{ name?: string, summary?: string, at?: number } | null} */ (null));
    if (last?.name || last?.summary) {
      rows.push(row({ title: last.name || 'Last preflop spot', sub: last.summary || '', right: last.at ? `Last spot ${when(last.at)}` : 'Last spot', href: '#/preflop' }));
    }
    const pf = store.get('postflop.form', /** @type {import('./amounts.js').Form | null} */ (null));
    if (pf?.board) {
      rows.push(row({ title: `Postflop ${pf.board}`, sub: kv(['Pot', `${shown(pf, pf.pot)}${inChips(pf) ? ' chips' : 'bb'}`], ['Behind', `${shown(pf, pf.stack)}${inChips(pf) ? ' chips' : 'bb'}`], ['Model', pf.model === 'icm' ? 'ICM' : 'cEV']), right: 'Last spot', href: '#/postflop' }));
    }
    let files = [];
    try { files = (await recent.shown()).filter((/** @type {{ kind: string }} */ e) => e.kind !== 'multiway'); } catch { files = []; }
    for (const e of files.slice(0, 8)) {
      const name = e.path.split(/[\\/]/).pop();
      const page = e.kind === 'multiway' ? 'multiway' : e.kind === 'postflop' ? 'postflop' : 'preflop';
      const setup = /setup|json/i.test(e.format || '') || /\.json$/i.test(name);
      rows.push(row({
        title: name.replace(/\.(theta|hrcz|hrcv|json)$/i, ''),
        sub: kv(KIND_LABEL[e.kind] || KIND_LABEL[page], e.format),
        right: e.at ? `${setup ? 'Setup' : 'Saved'} ${when(e.at)}` : '',
        href: `#/${page}`, tip: e.path,
        onOpen: () => store.set('app.pendingOpen', { path: e.path, kind: page, as: e.kind || page }),
        onRemove: () => recent.remove(e.path).then(drawContinue),
      }));
    }
    clear(contList, rows.length ? rows : h('p', { class: 'sh-empty' }, 'Your sims and saved files appear here.'));
  }
  drawContinue();
  const continueEl = h('section', { class: 'sh-panel sh-continue', 'aria-label': 'Continue' },
    h('div', { class: 'sh-panel-h' }, h('h2', null, 'Continue'),
      desktop.isDesktop() ? h('button', { type: 'button', class: 'sh-link', title: 'Every finished solve is saved there', onclick: () => desktop.showSimsFolder().catch(() => {}) }, 'Sims folder') : null),
    contList);

  // ---------- Tournaments: the Quick MTT forms solved ----------
  const tourList = h('div', { class: 'sh-rows' });
  function drawTournaments() {
    const list = tournaments();
    clear(tourList, list.length ? list.map((t) => row({
      title: t.name || `${tournamentFacts(t)[0][1]} entries tournament`,
      sub: kv(tournamentFacts(t)),
      onOpen: (e) => { e.preventDefault(); startPreflop('quick', t.form); },
      onRemove: () => { forgetTournament(t.key); drawTournaments(); },
      tip: `Open in the tournament form: ${t.stages.map((n) => `${n} left`).join(', ')}`,
    })) : h('p', { class: 'sh-empty' }, 'Tournaments you solve appear here.'));
  }
  drawTournaments();
  const addBtn = h('button', { type: 'button', class: 'sh-link', title: 'A new tournament in the Quick MTT form' }, 'Add');
  addBtn.addEventListener('click', () => startPreflop('quick'));
  const tourEl = h('section', { class: 'sh-panel sh-tours', 'aria-label': 'Tournaments' },
    h('div', { class: 'sh-panel-h' }, h('h2', null, 'Tournaments'), addBtn), tourList);

  // ---------- the Library entry and the favourites ----------
  const libCount = h('span', { class: 'lb-entry-d' });
  const fmtRow = h('div', { class: 'lb-entry-row', 'aria-label': 'Formats' });
  const libSearch = h('input', { type: 'search', placeholder: 'BTN vs BB 25bb ICM bubble', 'aria-label': 'Search the Library', autocomplete: 'off', spellcheck: 'false' });
  libSearch.addEventListener('keydown', (e) => { if (e.key === 'Enter') { store.set('library.query', libSearch.value); location.hash = '#/library'; } });
  const library = h('section', { class: 'lb-entry', 'aria-label': 'Library' },
    h('div', { class: 'lb-entry-h' }, h('a', { class: 'lb-entry-t', href: '#/library', title: 'The Library (L)' }, 'Library'), libCount),
    fmtRow,
    h('label', { class: 'lb-search', title: 'Search the Library (L, then /)' }, lens(), libSearch, h('kbd', null, '/')));
  const newSim = h('section', { class: 'lb-entry', 'aria-label': 'New sim' },
    h('div', { class: 'lb-entry-h' }, h('span', { class: 'lb-entry-t' }, 'New sim'), h('span', { class: 'lb-entry-d' }, 'Your own stacks, sizes and payouts')),
    starts);
  const favList = h('div', { class: 'sh-rows' });
  const favAll = h('a', { class: 'sh-link', href: '#/library' }, '');
  favAll.addEventListener('click', () => store.set('library.show', 'favourites'));
  const favEl = h('section', { class: 'sh-panel sh-favs', 'aria-label': 'Favourites' }, h('div', { class: 'sh-panel-h' }, h('h2', null, 'Favourites'), favAll), favList);
  (async () => {
    try {
      const s = await librarySummary();
      /** @param {unknown} x */
      const n = (x) => Number(x || 0).toLocaleString('en-US');
      clear(libCount, kv(['Spots', n(s.total)], ['Included', n(s.counts.included)], ['Downloaded', n(s.counts.downloaded)]));
      clear(fmtRow, s.tree.map((f) => {
        const a = h('a', { class: 'lb-chipbtn', href: '#/library', title: `${f.label}: ${n(f.count)} spots`, 'aria-label': `${f.label}, ${n(f.count)} spots` }, h('b', null, f.label), ' ', h('span', null, n(f.count)));
        a.addEventListener('click', () => store.set('library.state', { ...store.get('library.state', {}), path: [f.id] }));
        return a;
      }));
      favAll.textContent = s.favourites.length ? `All ${s.favourites.length}` : '';
      clear(favList, s.favourites.length ? s.favourites.slice(0, 5).map((e) => {
        const a = h('a', { class: 'sh-row', href: '#/library', title: e.pack },
          h('span', { class: 'sh-row-main' }, h('span', { class: 'sh-row-t' }, `${e.title} ${e.depth}bb`), h('span', { class: 'sh-row-s' }, kv(e.format_label, e.stage_label, e.players_label))),
          h('span', { class: 'sh-row-r lb-favr' }, srcBadge(e), stateEl(e)));
        a.addEventListener('click', () => store.set('library.state', { ...store.get('library.state', {}), selected: e.id }));
        return a;
      }) : h('p', { class: 'sh-empty' }, 'Starred Library spots appear here.'));
    } catch (e) {
      libCount.textContent = '';
      clear(favList, problemEl(e, { small: true }));
    }
  })();

  const about = h('p', { class: 'sh-home-about' });
  (async () => {
    try {
      const [s, info] = await Promise.all([fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json()), fs.info()]);
      const lib = await libraryFolders();
      about.append(kv(['theta', s.release != null ? `release ${s.release}` : s.version || ''], ['theta folder', h('span', { class: 'mono' }, info.workspace)], ['library folder', h('span', { class: 'mono' }, lib.library)], h('a', { href: '#/help' }, 'Help')));
    } catch { /* an older server */ }
  })();

  const el = h('div', { class: 'page sh-page' }, h('div', { class: 'sh-wrap' },
    h('h1', null, 'Sims'),
    h('div', { class: 'lb-entries' }, library, newSim),
    h('div', { class: 'sh-cols' }, continueEl, h('div', { class: 'sh-side' }, favEl, tourEl)),
    about));
  // File > Clear Menu in the desktop app empties the list here too.
  window.addEventListener('theta-recent', drawContinue);
  return { el, dispose: () => window.removeEventListener('theta-recent', drawContinue) };
}
