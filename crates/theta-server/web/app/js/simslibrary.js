// theta app: the Sims Library (#/library; the owner's layout A of 2026-12-20 with the token search of C). Ready-made
// solutions from theta's library folder and the user's reference folders (Range Library packs, saved GTOW / Octopi
// trees: read in place, read-only). Three panes: the tree (Format › stage › players › depth with counts,
// Favourites, Downloaded, the sources as switches, Reference folders…), the spots at the selection (or a search's
// matches and near spots) and the selected spot (Open, Re-solve…, Remove; its 13x13 and totals, every setting, the
// same spot from the other sources). Phones: the tree is a drill-down, depths as chips, rows with a small chart.
// A reference spot opens here (#/library?spot=ID) as a Sims screen (strategy only) under the settings strip; a Theta
// spot opens its file on the Preflop page with the same strip. Re-solve from here: a Theta spot's tree in the spot
// form, a reference spot solved again with its line locked to the pack's ranges (library_spot resolve).
//
//   libraryPage()                 the page
//   libraryFolders()              { library, reference: [paths] } from Settings (libraryFolder, libraryReference)
//   librarySummary()              library_spots of everything (the Sims home's Library card and Favourites)
//   settingsStrip(entry, { resolve })   the one-line strip of an opened library spot
//   srcBadge(entry), stateEl(entry), miniGrid(grid, size), lens(size)

import { run, fs } from './api.js';
import { h, clear, toast, store, dialog, kv as kvRow, problemEl } from './ui.js';
import { settings } from './settings.js';
import * as desktop from './desktop.js';
import { setCrumbs } from './main.js';
import { askPath } from './ask.js';
import { createSimScreen, handPanel } from './simscreen.js';
import { bb } from './simsmodel.js';
import { preflopNode, preflopEnd, preflopStrip } from './simspremodel.js';
import { selCrumbs, spotsArgs, selOf, depthsAt, chartActions, miniCell, refNode, tokensOf, decodeChart } from './librarymodel.js';
import { seatLabels } from './positions.js';

const pct1 = (f) => `${(Math.round(f * 1000) / 10).toFixed(1)}%`;

// ---------- folders and the summary ----------

/** theta's library folder and the reference folders (Settings: libraryFolder '' = library in the theta folder). */
export async function libraryFolders() {
  let library = settings.get('libraryFolder') || '';
  if (!library) {
    try { const info = await fs.info(); library = `${info.workspace}${info.separator || '/'}library`; } catch { library = 'library'; }
  }
  let reference = (settings.get('libraryReference') || []).filter(Boolean);
  // The desktop app lets through only the folders chosen in its folder panel (kept across runs).
  if (desktop.isDesktop()) {
    const kept = (await desktop.ready().catch(() => null))?.reference_dirs;
    if (Array.isArray(kept)) reference = kept;
  }
  return { library, reference };
}

/** Everything (no filter): counts, the tree, favourites. */
export async function librarySummary() {
  const folders = await libraryFolders();
  return run('library_spots', { ...spotsArgs({}, folders), limit: 1 });
}

// ---------- small parts ----------

export function srcBadge(e) {
  if (e.source === 'theta') return h('span', { class: 'lb-src theta', title: 'Solved by Theta' }, 'Theta');
  return h('span', { class: 'lb-src ref', title: `Reference, read-only\n${e.pack}\nYour folder (not shipped with Theta)` }, e.source_label);
}

export function stateEl(e) {
  const cls = { included: 'core', downloaded: 'cached', remote: 'remote', local: 'local' }[e.state] || '';
  const tip = { included: 'Ships with Theta', downloaded: 'On this computer', remote: 'Downloads when opened', local: `In your reference folder: ${e.path}` }[e.state] || '';
  return h('span', { class: `lb-st ${cls}`, title: tip }, h('i'), e.state_text);
}

export function starBtn(e, onToggle) {
  const b = h('button', { type: 'button', class: `lb-star${e.favourite ? ' on' : ''}`, title: e.favourite ? 'Remove from favourites' : 'Add to favourites', 'aria-label': e.favourite ? `Unfavourite ${e.title}` : `Favourite ${e.title}`, 'aria-pressed': e.favourite ? 'true' : 'false' }, e.favourite ? '★' : '☆');
  b.addEventListener('click', (ev) => { ev.preventDefault(); ev.stopPropagation(); onToggle?.(e); });
  return b;
}

/** The small 13x13 (fixed side, never scrolls). */
export function miniGrid(grid, size = 196) {
  const el = h('div', { class: 'lb-mg', style: { width: `${size}px`, height: `${size}px` }, role: 'img', 'aria-label': 'Strategy chart' });
  if (!grid?.actions?.length) return el;
  for (let k = 0; k < 169; k++) {
    const parts = miniCell(grid, k);
    el.append(h('i', { style: parts.length ? { background: parts.length === 1 ? parts[0].color : `linear-gradient(90deg, ${stops(parts)})` } : {} }));
  }
  return el;
}
function stops(parts) {
  let at = 0;
  const out = [];
  for (const p of parts) { out.push(`${p.color} ${at}%`, `${p.color} ${at + p.flex}%`); at += p.flex; }
  return out.join(', ');
}

function totalsEl(e) {
  return h('span', { class: 'lb-legend' }, (e.totals || []).map((a, i, list) => {
    const c = chartActions({ actions: list.map((x) => ({ ...x, allin: /^All-in|all-in/.test(x.label) })) })[i];
    return h('span', { title: a.label }, h('i', { class: 'lb-sw', style: { background: c.color } }), pct1(a.freq / 100));
  }));
}

/** The settings strip of an opened library spot: source · Expl · ante · tree · version · state · ★ · Re-solve from here. */
export function settingsStrip(e, { resolve, onFavourite } = {}) {
  const parts = [
    h('span', null, srcBadge(e)),
    h('span', { title: 'Exploitability, % of the pot' }, 'Expl ', h('b', null, e.expl_text)),
    h('span', { title: 'Who pays the ante and whether it comes out of the stacks' }, h('b', null, e.ante_text)),
    e.tree ? h('span', { title: 'Betting tree' }, h('b', null, e.tree)) : null,
    h('span', { title: e.source === 'theta' ? 'Theta version' : 'Pack date' }, h('b', null, e.version)),
  ];
  return h('div', { class: 'lb-setstrip', role: 'group', 'aria-label': 'Library spot' },
    h('div', { class: 'lb-set' }, parts),
    stateEl(e),
    starBtn(e, onFavourite),
    resolve ? h('button', { type: 'button', class: 'lb-btn pri sm', title: e.read_only ? 'Solve this spot with Theta, the line locked to the pack\'s ranges' : 'This spot\'s tree in the spot form', onclick: resolve }, 'Re-solve from here') : null);
}

// ---------- actions on a spot ----------

async function openSpot(e) {
  if (e.read_only) { location.hash = `#/library?spot=${encodeURIComponent(e.id)}`; return; }
  if (e.state === 'remote') { toast(`${e.title} is not downloaded yet.`); return; }
  store.set('library.opened', e);
  store.set('app.pendingOpen', { path: e.path, kind: 'preflop', as: 'preflop' });
  location.hash = '#/preflop';
}

/** Re-solve: a Theta spot's tree in the spot form; a reference spot solved at once, its line locked to the pack. */
export async function resolveSpot(e) {
  const folders = await libraryFolders();
  try {
    if (e.read_only) {
      const out = await run('library_spot', { ...spotsArgs({}, folders), id: e.id });
      const r = out.resolve;
      for (const n of r.notes || []) toast(n);
      store.set('library.resolve', { nash: r.nash, name: r.name, entry: e });
      location.hash = '#/preflop';
      return;
    }
    if (e.state === 'remote') { toast(`${e.title} is not downloaded yet.`); return; }
    const cfg = await run('hand_config', { path: e.path });
    store.set('library.resolve', { nash: cfg.nash, name: `${e.title} ${e.depth}bb`, entry: e, form: true });
    location.hash = '#/preflop';
  } catch (err) { toast(err, 'error'); }
}

async function toggleFavourite(e) {
  const folders = await libraryFolders();
  const out = await run('library_mark', { library: folders.library, id: e.id, favourite: !e.favourite });
  e.favourite = out.favourite;
  for (const w of out.warnings || []) toast(w, 'error');
  return out;
}

// ---------- Reference folders… ----------

export async function referenceFolders() {
  let list = (settings.get('libraryReference') || []).slice();
  const listEl = h('div', { class: 'lb-rows lb-refs' });
  const draw = () => clear(listEl, list.length ? list.map((p, i) => h('div', { class: 'lb-row' },
    h('span', { class: 'lb-row-main' }, h('span', { class: 'lb-row-t mono', title: p }, p)),
    h('button', { type: 'button', class: 'lb-btn ghost sm', 'aria-label': `Remove ${p}`, onclick: () => { list.splice(i, 1); draw(); } }, 'Remove'))) : h('p', { class: 'sh-empty' }, 'No reference folders.'));
  draw();
  const add = async () => {
    let p = null;
    if (desktop.isDesktop()) p = await desktop.chooseReferenceFolder().catch((err) => { toast(err, 'error'); return null; });
    else p = await askPath({ title: 'Reference folder', label: 'Folder', hint: 'Inside the theta folder (this server uses no other).' });
    if (p && !list.includes(p)) { list.push(p); draw(); }
  };
  const ok = await dialog({
    title: 'Reference folders',
    body: [h('p', { class: 'small muted' }, 'Range Library packs, saved GTOW and Octopi trees. Read-only; never copied into Theta.'),
      listEl, h('button', { type: 'button', class: 'lb-btn sm', onclick: add }, 'Add folder…')],
    buttons: [['Cancel', null], ['Save', true, 'primary']],
  });
  if (!ok) return false;
  settings.set('libraryReference', list);
  if (desktop.isDesktop()) {
    const kept = await desktop.keepReferenceFolders(list).catch(() => null);
    if (Array.isArray(kept)) settings.set('libraryReference', kept);
  }
  return true;
}

// ---------- the page ----------

const STATE_KEY = 'library.state';
const phone = () => typeof window !== 'undefined' && window.matchMedia?.('(max-width: 640px)').matches;

export function libraryPage() {
  const saved = store.get(STATE_KEY, {});
  const state = {
    path: saved.path || [], sources: saved.sources || [], view: saved.view || 'all', query: '', favourites: false, downloaded: false,
    selected: saved.selected || null, open: new Set(saved.open || []),
  };
  // From the Sims home: a search, or the favourites.
  state.query = store.get('library.query', '') || '';
  store.set('library.query', null);
  if (store.get('library.show', null) === 'favourites') { state.favourites = true; store.set('library.show', null); }
  let data = null;
  let detail = null;
  let folders = null;
  let busy = 0;
  let spotScreen = null;
  const save = () => store.set(STATE_KEY, { path: state.path, sources: state.sources, view: state.view, selected: state.selected, open: [...state.open] });

  const searchInput = h('input', { type: 'search', placeholder: 'Search spots', 'aria-label': 'Search spots', autocomplete: 'off', spellcheck: 'false', value: state.query });
  const searchBox = h('div', { class: 'lb-search', title: 'BTN vs BB 25bb ICM bubble (/)' }, lens(14), searchInput, h('kbd', null, '/'));
  let typed = null;
  searchInput.addEventListener('input', () => { clearTimeout(typed); typed = setTimeout(() => { state.query = searchInput.value; load(); }, 160); });
  searchInput.addEventListener('keydown', (e) => { if (e.key === 'Escape') { searchInput.value = ''; state.query = ''; load(); } });

  const treeEl = h('aside', { class: 'lb-panel la-tree', 'aria-label': 'Library tree' });
  const listEl = h('section', { class: 'lb-panel la-list', 'aria-label': 'Spots' });
  const detailEl = h('aside', { class: 'lb-panel la-detail', 'aria-label': 'Spot' });
  const countEl = h('span', { class: 'lb-count' });
  const newSim = h('a', { class: 'lb-link', href: '#/' }, 'New sim');
  const desk = h('div', { class: 'la-page lb-desk' },
    h('div', { class: 'lb-wrap la-head' }, h('div', { class: 'lb-h1row' }, h('h1', null, 'Library'), countEl, h('span', { class: 'bar-spacer' }), newSim)),
    h('div', { class: 'la-body' }, treeEl, listEl, detailEl));
  const phoneEl = h('div', { class: 'lb-phone' });
  const browser = h('div', { class: 'lb-browser' }, desk, phoneEl);
  const spotHost = h('div', { class: 'lb-spothost', hidden: true });
  const el = h('div', { class: 'page lb-page' }, browser, spotHost);

  // ---------- loading ----------

  async function load() {
    const my = ++busy;
    folders ??= await libraryFolders();
    const sel = selOf(data?.tree, state.path);
    const args = { ...spotsArgs({ sel, sources: state.sources, view: state.view, query: state.query, favourites: state.favourites, downloaded: state.downloaded }, folders), limit: 400, charts: phone() };
    try {
      const out = await run('library_spots', args);
      if (my !== busy) return;
      data = out;
      if (!state.selected || !out.spots.some((s) => s.id === state.selected)) state.selected = out.spots[0]?.id || out.near?.[0]?.spots?.[0]?.id || null;
      draw();
      loadDetail();
    } catch (e) { if (my === busy) toast(e, 'error'); }
  }
  async function loadDetail() {
    const id = state.selected;
    if (!id) { detail = null; drawDetail(); return; }
    try {
      const out = await run('library_spot', { ...spotsArgs({}, folders), id });
      if (id !== state.selected) return;
      detail = out;
      drawDetail();
    } catch (e) { detail = null; drawDetail(); toast(e, 'error'); }
  }

  // ---------- the tree ----------

  function nodeRow(level, n, path, isLeaf) {
    const key = path.join('/');
    const on = state.path.join('/') === key && !state.favourites && !state.downloaded;
    const open = state.open.has(key) || state.path.join('/').startsWith(`${key}/`);
    const row = h('button', {
      type: 'button', class: `la-node la-l${level}${on ? ' on' : ''}${open && !isLeaf ? ' open' : ''}`, 'aria-expanded': isLeaf ? null : String(open),
      onclick: () => {
        if (!isLeaf) { if (state.open.has(key) && on) state.open.delete(key); else state.open.add(key); }
        state.path = path; state.favourites = false; state.downloaded = false; state.query = ''; searchInput.value = '';
        save(); load();
      },
    }, h('span', { class: 'la-car', 'aria-hidden': 'true' }, isLeaf ? '' : open ? '▾' : '▸'), n.label, h('span', { class: 'la-n' }, n.count.toLocaleString('en-US')));
    const out = [row];
    if (open && !isLeaf) for (const c of n.children || []) out.push(...nodeRow(level + 1, c, [...path, c.id], !(c.children?.length)));
    return out;
  }
  function drawTree() {
    const t = data?.tree || [];
    const srcRows = (data?.sources || []).map((s) => {
      const on = !state.sources.length || state.sources.includes(s.id);
      const box = h('input', { type: 'checkbox', checked: on, 'aria-label': s.label });
      box.addEventListener('change', () => {
        const all = (data?.sources || []).map((x) => x.id);
        let next = state.sources.length ? state.sources.slice() : all.slice();
        next = box.checked ? [...new Set([...next, s.id])] : next.filter((x) => x !== s.id);
        state.sources = next.length === all.length ? [] : next;
        save(); load();
      });
      return h('label', { class: 'la-srcrow', title: s.reference ? 'Reference, read-only, from your folder' : 'Solved by Theta' }, box, s.label, h('span', { class: 'la-n' }, s.count.toLocaleString('en-US')));
    });
    const special = (label, icon, count, flag) => h('button', {
      type: 'button', class: `la-node${state[flag] ? ' on' : ''}`,
      onclick: () => { state.favourites = flag === 'favourites'; state.downloaded = flag === 'downloaded'; state.query = ''; searchInput.value = ''; load(); },
    }, h('span', { class: `la-car${flag === 'favourites' ? ' la-fav' : ''}`, 'aria-hidden': 'true' }, icon), label, h('span', { class: 'la-n' }, String(count)));
    clear(treeEl, searchBox,
      special('Favourites', '★', data?.counts?.favourites ?? 0, 'favourites'),
      special('Downloaded', '↓', (data?.counts?.included ?? 0) + (data?.counts?.downloaded ?? 0) + (data?.counts?.local ?? 0), 'downloaded'),
      h('div', { class: 'la-sec' }, 'FORMAT'),
      t.flatMap((n) => nodeRow(0, n, [n.id], !(n.children?.length))),
      h('div', { class: 'la-sec' }, 'SOURCES'),
      srcRows,
      h('div', { class: 'la-refs' }, h('button', { type: 'button', class: 'lb-link', title: 'Where Theta reads reference packs (never shipped)', onclick: async () => { if (await referenceFolders()) { folders = null; load(); } } }, 'Reference folders…')));
  }

  // ---------- the list ----------

  function crumbText() {
    if (state.favourites) return ['Favourites'];
    if (state.downloaded) return ['Downloaded'];
    const c = selCrumbs(selOf(data?.tree, state.path));
    return c.length ? c : ['All spots'];
  }
  function spotRow(e) {
    const tr = h('tr', { class: e.id === state.selected ? 'on' : '', tabindex: '0', 'aria-selected': e.id === state.selected ? 'true' : 'false' },
      h('td', { class: 'la-starcell' }, starBtn(e, async (x) => { await toggleFavourite(x); load(); })),
      h('td', null, h('div', { class: 'lb-spot' }, `${e.title}`), h('div', { class: 'lb-sub' }, `${e.sub} ${e.depth}bb`)),
      h('td', null, srcBadge(e)),
      h('td', { class: 'num', title: 'Exploitability, % of the pot' }, e.expl_text),
      h('td', { class: 'lb-sub', title: e.ante_text }, e.ante_short),
      h('td', null, stateEl(e)));
    const pick = () => { state.selected = e.id; save(); drawList(); loadDetail(); };
    tr.addEventListener('click', pick);
    tr.addEventListener('dblclick', () => openSpot(e));
    tr.addEventListener('keydown', (ev) => {
      if (ev.key === 'Enter') { ev.preventDefault(); openSpot(e); }
      if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') { ev.preventDefault(); const sib = ev.key === 'ArrowDown' ? tr.nextElementSibling : tr.previousElementSibling; if (sib?.tagName === 'TR' && !sib.classList.contains('lc-grp')) { sib.focus(); sib.click(); } }
    });
    return tr;
  }
  function drawList() {
    const viewSeg = h('div', { class: 'lb-seg', role: 'group', 'aria-label': 'Show' }, [['all', 'All'], ['downloaded', 'Downloaded'], ['theta', 'Theta only']].map(([id, t]) => h('button', {
      type: 'button', class: state.view === id ? 'on' : '', 'aria-pressed': state.view === id ? 'true' : 'false', onclick: () => { state.view = id; save(); load(); },
    }, t)));
    const tokens = data?.tokens || [];
    const crumb = state.query.trim()
      ? h('div', { class: 'la-crumb la-tokens' }, tokens.length ? tokens.map((t) => h('span', { class: 'lb-tok', title: t.field }, t.text)) : h('b', null, state.query))
      : h('div', { class: 'la-crumb' }, crumbText().map((c, i, a) => [i ? h('span', { 'aria-hidden': 'true' }, '›') : null, i === a.length - 1 ? h('b', null, c) : c]));
    const rows = (data?.spots || []).map(spotRow);
    const near = (data?.near || []).flatMap((g) => [h('tr', { class: 'lc-grp' }, h('td', { colspan: '6' }, g.label.toUpperCase())), ...g.spots.map(spotRow)]);
    const empty = !rows.length && !near.length;
    clear(listEl,
      h('div', { class: 'la-listh' }, crumb, h('span', { class: 'lb-small lb-muted' }, `${(data?.count ?? 0).toLocaleString('en-US')} spots`), h('span', { class: 'bar-spacer' }), viewSeg),
      h('div', { class: 'la-scroll' }, empty ? h('p', { class: 'sh-empty' }, data?.total ? 'No spots here.' : 'The library is empty: it shows sets of solved spots, and none comes with Theta yet. Your own solves are under Continue on the Sims page and in Files. A folder of solved sets can be added with "Reference folders…".')
        : h('table', { class: 'lb-tbl' },
          h('thead', null, h('tr', null, h('th', { 'aria-label': 'Favourite' }), h('th', null, 'Spot'), h('th', null, 'Source'), h('th', { class: 'num', title: 'Exploitability, % of the pot' }, 'Expl'), h('th', null, 'Ante'), h('th'))),
          h('tbody', null, rows, rows.length ? null : near))));
    clear(countEl, kvRow(['Spots', (data?.total ?? 0).toLocaleString('en-US')], ['Sources', String((data?.sources || []).filter((s) => s.count > 0).length)]));
    setCrumbs(['Library', '#/library'], [state.query.trim() || crumbText().join(' › ')]);
  }

  // ---------- the detail ----------

  function kv(e) {
    const row = (k, v, tip) => [h('dt', null, k), h('dd', { title: tip || null }, v)];
    return h('dl', { class: 'lb-kv' },
      row('Source', srcBadge(e), e.pack),
      row('Format', [e.format_label, e.stage_label, e.players_label, `${e.depth}bb`].filter(Boolean).join(', ')),
      row('Expl', e.expl_text, 'Exploitability, % of the pot'),
      row('Ante', e.ante_text),
      row('Tree', e.tree || '—'),
      row('Version', e.version),
      row('State', stateEl(e)),
      row('File', h('span', { class: 'mono lb-file' }, e.path.split(/[\\/]/).pop()), e.path));
  }
  function drawDetail() {
    const e = detail?.spot;
    if (!e) { clear(detailEl, h('p', { class: 'sh-empty' }, data?.total ? 'Pick a spot.' : '')); return; }
    const acts = chartActions(e.grid);
    const removeBtn = e.state === 'downloaded' ? h('button', { type: 'button', class: 'lb-btn ghost', title: 'Remove the download (it stays listed)', onclick: async () => {
      try { await run('library_mark', { library: folders.library, id: e.id, remove: true }); load(); } catch (err) { toast(err, 'error'); }
    } }, 'Remove') : null;
    clear(detailEl,
      h('div', { class: 'la-dh' },
        h('div', { class: 'lb-ph' }, h('h2', null, `${e.title} ${e.depth}bb`), starBtn(e, async (x) => { await toggleFavourite(x); load(); })),
        h('span', { class: 'lb-small lb-muted' }, kvRow(e.sub, e.format_label, e.stage_label, e.players_label))),
      h('div', { class: 'la-btns' },
        h('button', { type: 'button', class: 'lb-btn pri', onclick: () => openSpot(e) }, 'Open'),
        h('button', { type: 'button', class: 'lb-btn', title: e.read_only ? 'Solve this spot with Theta, the line locked to the pack\'s ranges' : 'This spot\'s tree in the spot form', onclick: () => resolveSpot(e) }, 'Re-solve…'),
        removeBtn),
      e.grid ? h('div', { class: 'la-chart' }, miniGrid(e.grid, 196),
        h('div', { class: 'la-acts' }, acts.map((a) => h('div', { class: 'la-act' }, h('span', null, h('i', { class: 'lb-sw', style: { background: a.color } }), a.label), h('b', null, pct1(a.freq)))))) : null,
      kv(e),
      detail.others?.length ? [h('div', { class: 'lb-ph' }, h('h3', null, 'Same spot, other sources')),
        h('div', { class: 'lb-rows' }, detail.others.map((o) => {
          const a = h('a', { class: 'lb-row la-other', href: '#/library', title: o.pack }, h('span', { class: 'lb-row-t' }, srcBadge(o)), h('span', { class: 'lb-row-r' }, totalsEl(o)));
          a.addEventListener('click', (ev) => { ev.preventDefault(); state.selected = o.id; drawList(); loadDetail(); });
          return a;
        }))] : null);
  }

  // ---------- phones: the drill-down ----------

  function drawPhone() {
    const sel = selOf(data?.tree, state.path);
    const crumbs = crumbText();
    const up = state.path.length ? h('a', { href: '#/library', onclick: (ev) => { ev.preventDefault(); state.path = state.path.slice(0, -1); save(); load(); } }, `‹ ${crumbs[0] || 'Library'}`) : null;
    const level = (() => { let l = data?.tree || []; for (const id of state.path) l = (l.find((n) => n.id === id) || {}).children || []; return l; })();
    const depths = sel.players ? depthsAt(data?.tree, sel) : [];
    const chips = depths.length ? h('div', { class: 'lb-hscroll' }, depths.map((d) => h('button', {
      type: 'button', class: `lb-chip${sel.depth === d.depth ? ' on' : ''}`,
      onclick: () => { state.path = [...state.path.slice(0, sel.depth ? -1 : undefined), d.id]; save(); load(); },
    }, d.label))) : null;
    const drill = !sel.players && level.length ? h('div', { class: 'lb-plist' }, level.filter((n) => n.count > 0).map((n) => h('button', {
      type: 'button', class: 'lb-row lb-drill', onclick: () => { state.path = [...state.path, n.id]; save(); load(); },
    }, h('span', { class: 'lb-row-t' }, n.label), h('span', { class: 'lb-row-r' }, `${n.count.toLocaleString('en-US')} ›`)))) : null;
    const rows = (sel.players || state.query.trim() || state.favourites) ? [...(data?.spots || []), ...(data?.near || []).flatMap((g) => g.spots)].slice(0, 60).map((e) => {
      const a = h('a', { class: 'lb-prow', href: '#/library' }, miniGrid(decodeChart(e.chart), 56),
        h('span', { class: 'lb-row-main' }, h('span', { class: 'lb-row-t' }, e.title), h('span', { class: 'lb-row-s' }, `${e.sub} ${e.depth}bb`),
          h('span', { class: 'lb-set' }, srcBadge(e), h('span', null, e.read_only ? e.version : `Expl ${e.expl_text}`))),
        h('span', { class: 'lb-pr' }, starBtn(e, async (x) => { await toggleFavourite(x); load(); }), stateEl(e)));
      a.addEventListener('click', (ev) => { ev.preventDefault(); openSpot(e); });
      return a;
    }) : [];
    const phSearch = h('input', { type: 'search', placeholder: 'Search spots', 'aria-label': 'Search spots', value: state.query, autocomplete: 'off' });
    phSearch.addEventListener('input', () => { clearTimeout(typed); typed = setTimeout(() => { state.query = phSearch.value; searchInput.value = phSearch.value; load(); }, 200); });
    clear(phoneEl, h('div', { class: 'lb-pwrap' },
      h('div', { class: 'lb-phead' }, h('h1', null, 'Library'), h('button', { type: 'button', class: 'lb-link', onclick: async () => { if (await referenceFolders()) { folders = null; load(); } } }, 'Sources')),
      h('div', { class: 'lb-search' }, lens(), phSearch),
      state.path.length ? h('div', { class: 'lb-pcrumb' }, up, crumbs.slice(1).map((c, i, a) => [h('span', { 'aria-hidden': 'true' }, '›'), i === a.length - 1 ? h('b', null, c) : c])) : null,
      chips, drill,
      rows.length ? h('div', { class: 'lb-plist' }, rows) : null));
  }

  function draw() {
    drawTree();
    drawList();
    drawPhone();
  }

  // ---------- a reference spot opened ----------

  async function showSpot(id) {
    browser.hidden = true;
    spotHost.hidden = false;
    clear(spotHost, h('p', { class: 'sh-empty' }, 'Loading…'));
    folders ??= await libraryFolders();
    let out;
    try { out = await run('library_spot', { ...spotsArgs({}, folders), id }); } catch (e) { clear(spotHost, problemEl(e, { small: true })); return; }
    const e = out.spot;
    spotScreen?.dispose();
    spotScreen = referenceScreen(e, folders);
    spotScreen.below = () => settingsStrip(e, { resolve: () => resolveSpot(e), onFavourite: async (x) => { await toggleFavourite(x); spotScreen.refresh(); } });
    clear(spotHost, spotScreen.el);
    setCrumbs(['Library', '#/library'], [`${e.title} ${e.depth}bb`]);
    await spotScreen.open(e.line).catch((err) => toast(err, 'error'));
  }
  function showBrowser() {
    spotScreen?.dispose();
    spotScreen = null;
    spotHost.hidden = true;
    browser.hidden = false;
    load();
  }
  const onHash = () => {
    const m = location.hash.match(/[?&]spot=([^&]+)/);
    if (m) showSpot(decodeURIComponent(m[1]));
    else if (/^#\/library/.test(location.hash)) showBrowser();
  };
  window.addEventListener('hashchange', onHash);
  onHash();

  function onKey(e) {
    if (spotScreen && !spotHost.hidden) return spotScreen.onKey(e);
    if (e.key === '/' && document.activeElement !== searchInput) { searchInput.focus(); return true; }
    return false;
  }
  return { el, onKey, dispose: () => { window.removeEventListener('hashchange', onHash); spotScreen?.dispose(); } };
}

/** A reference pack's line on the Sims screen: the strategy at every decision of the pack (no EV, EQ or EQR). */
function referenceScreen(e, folders) {
  const players = e.players;
  const seats = seatLabels(players);
  const stacks = {};
  const join = (line, tok) => (line ? `${line}-${tok}` : tok);
  async function nodeAt(line) {
    const out = await run('library_spot', { ...spotsArgs({}, folders), id: e.id, line });
    if (!line) seats.forEach((p, i) => { stacks[p] = out.table.stacks[i] + out.table.bets[i]; });
    if (out.node) return preflopNode(refNode(out, { players, line }));
    return preflopEnd({ path: line, seats, bb: 1, state: out.table });
  }
  const adapter = {
    root: () => '',
    prefixes: (line) => { const t = tokensOf(line); return Array.from({ length: t.length + 1 }, (_, i) => t.slice(0, i).join('-')); },
    child: (line, token) => join(line, token),
    stepOf: (line) => { const t = tokensOf(line); return t[t.length - 1] || null; },
    node: (line) => nodeAt(line),
    strip: (line, cur) => preflopStrip(line, { cur, stacks }),
    spot: () => ({ title: `${e.title} ${e.depth}bb`, sub: [e.format_label, e.stage_label, e.players_label].filter(Boolean), sub2: e.ante_text, tag: e.source_label, tagTip: `Reference, read-only\n${e.pack}` }),
    back: () => ({ href: '#/library', label: 'Library', title: 'Back to the Library' }),
    edit: () => resolveSpot(e),
    cardTools: (nd) => (nd?.type === 'decision' ? [{ label: 'Re-solve from here', title: 'Solve this spot with Theta, the line locked to the pack\'s ranges', run: () => resolveSpot({ ...e, id: `${e.id.replace(/#[^#]*$/, "")}#${nd.path}` }) }] : []),
    panels: [
      { id: 'hand', title: 'Hand', column: 'side', draw: (c) => handPanel(c, { evLabel: 'EV' }) },
      { id: 'table', title: 'Table', column: 'mid', draw: (c) => tablePanel(c) },
    ],
  };
  function tablePanel(c) {
    const nd = c.node;
    const st = nd.state;
    if (!st) return null;
    const did = {};
    for (const s of c.line.slice(0, c.cur)) {
      if (s.node.type !== 'decision') continue;
      const a = s.node.actions.find((x) => x.token === s.token);
      if (a) did[s.node.actor] = a.label;
    }
    return h('div', null,
      h('div', { class: 'sm-ph' }, h('h2', null, 'Table'), h('span', { class: 'sm-psub' }, `Pot ${bb(st.pot)}`)),
      h('table', { class: 'sm-tbl sp-table' }, h('tbody', null, seats.map((p, i) => {
        const isActor = nd.type === 'decision' && i === nd.actorIndex;
        return h('tr', { class: `${isActor ? 'sp-actor' : ''}${st.folded[i] ? ' sp-folded' : ''}` },
          h('td', null, h('b', null, p)), h('td', { class: 'sp-did' }, isActor ? 'To act' : did[p] || (st.folded[i] ? 'Fold' : i === players - 1 ? 'Posted 1bb' : i === players - 2 ? 'Posted 0.5bb' : '')),
          h('td', null, st.all_in[i] ? 'all-in' : bb(st.stacks[i])));
      }))));
  }
  const screen = createSimScreen(adapter);
  screen.el.classList.add('sp-pre', 'lb-refscreen');
  return screen;
}

export function lens(size = 16) {
  const ns = 'http://www.w3.org/2000/svg';
  const s = document.createElementNS(ns, 'svg');
  s.setAttribute('width', size); s.setAttribute('height', size); s.setAttribute('viewBox', '0 0 16 16'); s.setAttribute('aria-hidden', 'true');
  s.innerHTML = '<circle cx="7" cy="7" r="4.8" fill="none" stroke="#6B6B6B" stroke-width="1.6"/><path d="M10.6 10.6 L14 14" stroke="#6B6B6B" stroke-width="1.8" stroke-linecap="round"/>';
  return s;
}

