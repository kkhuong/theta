// Hand import and Quick Analyze (HRC's File > Import and its hand selection
// editor): hand-history files or the rows of a tracker database become a tab
// with the tournaments, the hands and the import log; a hand opens in the hand
// setup, and Quick Analyze reviews the hero's push-or-fold decisions against
// Nash ranges.
//
//   importFiles()                        "Import from Hand History Files..."
//   openImport({ files })                a tab for files on the server
//   openImport({ tracker, source })      a tab for tracker hands (views/tracker-import.js)
//
// The operations: import_hands (path, include_text), review_hands, and for a
// tracker tracker_import. A tab is restored after a reload by reading its
// files again; the results of Quick Analyze are not kept.

import { fs, run, splitPath } from '../api.js';
import { registerCommand, registerKeys, runCommand } from '../commands.js';
import { h, clear, copyText, debounce, field, pct, plain, showError, signed, uid } from '../dom.js';
import { openWizard } from '../files.js';
import { seatNames } from '../hand.js';
import { bus, prefs, setStatus } from '../state.js';
import { boardEl, parseCards } from '../widgets/cards.js';
import { pickFile } from '../widgets/filepicker.js';
import { inkOn } from '../widgets/gridcanvas.js';
import { createGrid, CLASS_INDEX, CLASS_NAMES } from '../widgets/grid.js';
import { popupMenu } from '../widgets/menu.js';
import { messageDialog, openModal } from '../widgets/modal.js';
import { parseNumberList } from '../widgets/schema-form.js';
import { createTabs } from '../widgets/tabs.js';
import { toast } from '../widgets/toast.js';
import { openTab, registerView } from '../workspace.js';
import { displayArg } from './preferences.js';
import { pickStructure } from './wizard-basic.js';

// The keys of the hands table (handled below), for Help > Keyboard Shortcuts.
registerKeys('Imported hands', [['↑ ↓ Home End', 'move between hands'], ['Enter or double click', 'Open Hand'], ['Shift+F10 or right click', 'Open Hand, Quick Analyze, Show History'], ['Click on a column head', 'sort']], 45);

/** The sites HRC's import reads, as its wizard lists them. */
export const SUPPORTED_FORMATS = 'PokerStars, Full Tilt, PartyPoker, iPoker, Ongame, Cake, Merge, 888, Winamax, Bovada, Winning, PKR, GG and CoinPoker tournament hand histories (.txt, .xml)';
export const HISTORY_FILTERS = [{ label: 'Hand histories', ext: ['txt', 'xml'] }];

/** Largest text sent in one request: the server takes bodies up to 1 MB, and JSON escaping adds to the text. */
const CHUNK_CHARS = 350_000;
const PAGE = 400;

const QA_DEFAULTS = { payouts: '50, 30, 20', bounty: 0, warning: 0.1, mistake: -0.2, maxBb: 10, strict: true, parallel: true };
const qaSettings = () => ({ ...QA_DEFAULTS, ...(prefs.get('quickAnalyze') || {}) });

// ---- what a hand shows ----

const heroOf = (hand) => (hand.hero != null ? hand.players?.[hand.hero] : null);
const positionOf = (hand) => (hand.hero != null ? seatNames(hand.players.length, hand.skip_sb)[hand.hero] ?? '' : '');
const levelOf = (hand) => `${plain(hand.small_blind, 2)}/${plain(hand.big_blind, 2)}${hand.ante ? `/${plain(hand.ante, 2)}` : ''}`;
const inBb = (chips, hand) => (chips != null && hand.big_blind > 0 ? chips / hand.big_blind : null);
/** The hero's first action before the flop, as HRC's Action column shows it. */
function actionOf(hand) {
  const first = (hand.actions || []).find((a) => a.street === 0 && a.player === hand.hero);
  if (!first) return '';
  const word = { fold: 'Fold', check: 'Check', call: 'Call', raise: 'Raise' }[first.action] || first.action;
  if (first.all_in) return first.action === 'raise' ? 'Push' : 'Call all-in';
  return first.amount != null && first.action === 'raise' ? `${word} ${plain(first.amount, 2)}` : word;
}
const buyinText = (t) => (t && (t.buy_in || t.fee) ? `${plain(t.buy_in ?? 0, 2)}+${plain(t.fee ?? 0, 2)}` : '');

/** The verdict of a reviewed hand as an icon with a text for screen readers and the tooltip HRC shows. */
function verdictIcon(hand, review) {
  if (!review) return h('span', { class: 'qa-icon none', title: 'Run Quick Analyze for this tournament to calculate details.' }, '');
  if (review.error) return h('span', { class: 'qa-icon error', title: 'An error occured while analyzing this hand. Please check if your tracker imported the hand correctly.', role: 'img', 'aria-label': 'analysis failed' }, '!');
  if (review.skipped) return h('span', { class: 'qa-icon skipped', title: `Hand not analyzed: ${review.skipped || 'Unspecified reason'}`, role: 'img', 'aria-label': 'not analyzed' }, '–');
  const tip = review.range != null ? `[${review.decision}] ${review.range}` : 'Nothing to decide: nobody entered the pot';
  const text = { good: ['✓', 'good'], warning: ['▲', 'warning'], mistake: ['✕', 'mistake'] }[review.verdict] || ['', ''];
  return h('span', { class: `qa-icon ${review.verdict}`, title: tip, role: 'img', 'aria-label': text[1] }, text[0]);
}

// ---- the hands table ----

/**
 * A sortable, filterable table of hands. `rows()` gives the hands to show, `reviewOf(hand)` the
 * Quick Analyze result of one. Rows are selected with a click or the arrow keys; Enter or a
 * double-click opens.
 */
function handsTable({ label, withTournament, rows, reviewOf, onSelect, onOpen, onMenu }) {
  const columns = [
    { id: 'diff', title: 'Diff%', numeric: true, tip: 'EQDiff of the hero\'s play in percent: what it gained over the alternative; negative is a mistake',
      value: (x) => reviewOf(x)?.percent ?? null,
      render: (x) => { const r = reviewOf(x); return [verdictIcon(x, r), r?.percent != null ? ` ${signed(r.percent, 2)}` : '']; } },
    { id: 'date', title: 'Date', value: (x) => x.date || '', render: (x) => (x.date || '').slice(0, 16) },
    { id: 'cards', title: 'Cards', value: (x) => (x.hero_hand ? -CLASS_INDEX.get(x.hero_hand) : 1), render: (x) => { const cards = heroOf(x)?.cards; return cards ? boardEl(parseCards(cards)) : x.hero_hand || ''; } },
    { id: 'action', title: 'Action', value: (x) => actionOf(x), render: (x) => { const a = actionOf(x); return a === 'Fold' ? h('span', { class: 'dim' }, a) : a; } },
    { id: 'pos', title: 'Pos.', value: (x) => (x.hero != null ? x.players.length - x.hero : 99), render: positionOf },
    { id: 'stack', title: 'Stack', numeric: true, tip: 'The hero\'s stack in big blinds', value: (x) => inBb(heroOf(x)?.stack, x), render: (x) => { const v = inBb(heroOf(x)?.stack, x); return v == null ? '' : plain(v, 1); } },
    { id: 'eff', title: 'BB(eff)', numeric: true, tip: 'The hero\'s effective stack in big blinds', value: (x) => inBb(x.effective_stack, x), render: (x) => { const v = inBb(x.effective_stack, x); return v == null || v <= 0 ? '' : plain(v, 1); } },
    { id: 'players', title: 'Players', numeric: true, value: (x) => x.players.length, render: (x) => String(x.players.length) },
    { id: 'level', title: 'Level', value: (x) => x.big_blind, render: levelOf },
  ];
  if (withTournament) columns.push({ id: 'tournament', title: 'Tournament', value: (x) => x.tournament?.id || '', render: (x) => x.tournament?.id || '' });

  let sort = { id: 'date', dir: 1 };
  let shown = PAGE;
  let selected = null;
  let visible = [];

  const search = h('input', { type: 'search', placeholder: 'Filter: cards, position, action, tournament', 'aria-label': `${label}: filter` });
  const position = h('select', { 'aria-label': 'Position' }, h('option', { value: '' }, 'Any position'));
  const result = h('select', { 'aria-label': 'Quick Analyze result' }, [['', 'Any result'], ['analyzed', 'Analyzed'], ['flagged', 'Mistakes and warnings'], ['mistake', 'Mistakes'], ['warning', 'Warnings'], ['good', 'Good plays'], ['none', 'Not analyzed']].map(([v, t]) => h('option', { value: v }, t)));
  const maxBb = h('input', { type: 'number', min: 0, step: 'any', placeholder: 'Max. BB(eff)', 'aria-label': 'Largest effective stack in big blinds', class: 'import-maxbb' });
  const pushFold = h('input', { type: 'checkbox', id: uid('pf') });
  const count = h('span', { class: 'hint', role: 'status' });
  const head = h('tr');
  const body = h('tbody');
  const more = h('button', { type: 'button', class: 'small', hidden: true, onclick: () => { shown += PAGE; draw(); } }, 'Show more');
  const table = h('table', { class: 'data import-hands', 'aria-label': label }, h('thead', null, head), body);

  function filtered() {
    const text = search.value.trim().toLowerCase();
    const limit = Number(maxBb.value);
    return rows().filter((x) => {
      if (position.value && positionOf(x) !== position.value) return false;
      if (pushFold.checked && !x.push_or_fold) return false;
      if (maxBb.value.trim() !== '' && Number.isFinite(limit)) { const eff = inBb(x.effective_stack, x); if (eff == null || eff > limit) return false; }
      const r = reviewOf(x);
      const verdict = r && !r.skipped && !r.error ? r.verdict : null;
      if (result.value === 'analyzed' && !verdict) return false;
      if (result.value === 'none' && verdict) return false;
      if (result.value === 'flagged' && verdict !== 'mistake' && verdict !== 'warning') return false;
      if (['mistake', 'warning', 'good'].includes(result.value) && verdict !== result.value) return false;
      if (text) {
        const hay = `${x.hero_hand || ''} ${heroOf(x)?.cards || ''} ${positionOf(x)} ${actionOf(x)} ${x.tournament?.id || ''} ${x.id || ''} ${x.site || ''} ${(x.date || '')}`.toLowerCase();
        if (!text.split(/\s+/).every((word) => hay.includes(word))) return false;
      }
      return true;
    });
  }

  function draw() {
    const all = rows();
    // Positions on offer follow the hands.
    const names = [...new Set(all.map(positionOf).filter(Boolean))];
    const keep = position.value;
    clear(position).append(h('option', { value: '' }, 'Any position'), ...names.map((n) => h('option', { value: n }, n)));
    position.value = names.includes(keep) ? keep : '';

    const column = columns.find((c) => c.id === sort.id) || columns[1];
    const list = filtered();
    const keyed = list.map((x) => [column.value(x), x]);
    keyed.sort((a, b) => {
      // Hands without a value come last, whichever way the column is sorted.
      if (a[0] == null || b[0] == null) return (a[0] == null) - (b[0] == null);
      return (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0) * sort.dir || a[1].n - b[1].n;
    });
    visible = keyed.map((k) => k[1]);

    clear(head).append(...columns.map((c) => {
      const active = c.id === sort.id;
      return h('th', { scope: 'col', class: c.numeric ? 'numeric' : '', 'aria-sort': active ? (sort.dir > 0 ? 'ascending' : 'descending') : 'none', title: c.tip || null },
        h('button', { type: 'button', class: 'link sort-button', onclick: () => { sort = { id: c.id, dir: active ? -sort.dir : (c.numeric ? -1 : 1) }; draw(); } },
          typeof c.title === 'function' ? c.title() : c.title, active ? (sort.dir > 0 ? ' ▲' : ' ▼') : ''));
    }));
    clear(body);
    const tabStop = visible.includes(selected) ? selected : visible[0];
    for (const x of visible.slice(0, shown)) {
      const tr = h('tr', { tabIndex: x === tabStop ? 0 : -1, 'aria-selected': String(x === selected), class: `qa-row ${reviewOf(x)?.verdict || ''}` },
        columns.map((c) => h('td', { class: c.numeric ? 'numeric' : '' }, c.render(x))));
      tr.dataset.n = x.n;
      body.append(tr);
    }
    if (!visible.length) body.append(h('tr', null, h('td', { colSpan: columns.length, class: 'hint' }, all.length ? 'No hand matches the filters.' : 'No hands.')));
    more.hidden = visible.length <= shown;
    count.textContent = `${visible.length} of ${all.length} hands${visible.length > shown ? `, the first ${shown} shown` : ''}`;
  }

  const handAt = (target) => { const tr = target.closest?.('tr[data-n]'); return tr ? visible.find((x) => x.n === Number(tr.dataset.n)) : null; };
  function select(x, focus = true) {
    selected = x;
    for (const tr of body.children) {
      const on = Number(tr.dataset.n) === x.n;
      tr.setAttribute('aria-selected', String(on));
      tr.tabIndex = on ? 0 : -1;
      if (on && focus) { tr.focus(); tr.scrollIntoView({ block: 'nearest' }); }
    }
    onSelect?.(x);
  }
  body.addEventListener('click', (e) => { const x = handAt(e.target); if (x) select(x); });
  body.addEventListener('dblclick', (e) => { const x = handAt(e.target); if (x) { select(x); onOpen?.(x); } });
  body.addEventListener('contextmenu', (e) => { const x = handAt(e.target); if (x && onMenu) { e.preventDefault(); select(x); onMenu(x, { x: e.clientX, y: e.clientY }); } });
  body.addEventListener('keydown', (e) => {
    const x = handAt(e.target);
    if (!x) return;
    const at = visible.indexOf(x);
    const to = e.key === 'ArrowDown' ? at + 1 : e.key === 'ArrowUp' ? at - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? Math.min(visible.length, shown) - 1 : null;
    if (to != null) {
      e.preventDefault();
      if (to >= shown && to < visible.length) { shown += PAGE; draw(); }
      if (visible[to]) select(visible[to]);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      onOpen?.(x);
    } else if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) {
      e.preventDefault();
      const box = e.target.closest('tr').getBoundingClientRect();
      onMenu?.(x, { x: box.left + 40, y: box.bottom });
    }
  });
  const refilter = debounce(() => { shown = PAGE; draw(); }, 120);
  for (const el of [search, maxBb]) el.addEventListener('input', refilter);
  for (const el of [position, result, pushFold]) el.addEventListener('change', refilter);

  const el = h('div', { class: 'import-table' },
    h('div', { class: 'tool-row import-filters' }, search, position, result, maxBb,
      h('span', { class: 'field check inline-check' }, pushFold, h('label', { for: pushFold.id, title: 'Hands in which every action before the flop was a fold, an all-in or a call of one' }, 'Push-or-fold only')),
      h('span', { class: 'spacer' }), count),
    h('div', { class: 'table-wrap import-scroll-table' }, table), more);
  return { el, draw, selected: () => (visible.includes(selected) ? selected : null), reset() { shown = PAGE; selected = null; draw(); } };
}

// ---- the Quick Analyze settings ----

/** `scopes` are [value, label] pairs to choose what is analyzed; resolves to the settings with `scope`, or null. */
async function quickAnalyzeDialog(scopes) {
  const s = qaSettings();
  const scopeName = uid('scope');
  const scopeInputs = scopes.map(([value], i) => h('input', { type: 'radio', name: scopeName, id: uid('sc'), value, checked: i === 0 }));
  const prizes = h('textarea', { rows: 4, spellcheck: false, value: [].concat(s.payouts).join(', '), placeholder: 'One prize per place: 50, 30, 20' });
  const label = h('span', { class: 'structure-label' });
  const bounty = h('input', { type: 'number', min: 0, step: 'any', value: s.bounty || '' });
  const warning = h('input', { type: 'number', step: 'any', value: s.warning });
  const mistake = h('input', { type: 'number', step: 'any', value: s.mistake });
  const maxBb = h('input', { type: 'number', min: 0, step: 'any', value: s.maxBb });
  const strict = h('input', { type: 'checkbox', checked: s.strict });
  const parallel = h('input', { type: 'checkbox', checked: s.parallel });
  let pko = false;
  const describe = () => {
    try {
      const list = parseNumberList(prizes.value);
      label.textContent = list.length ? `${list.length} place${list.length === 1 ? '' : 's'} paid, ${plain(list.reduce((a, b) => a + b, 0), 2)} in prizes${Number(bounty.value) > 0 ? ', KO' : ''}` : 'Enter prizes or pick a structure.';
    } catch { label.textContent = 'The prizes are not all numbers.'; }
  };
  prizes.addEventListener('input', () => { pko = false; describe(); });
  bounty.addEventListener('input', describe);
  describe();
  const body = h('div', { class: 'qa-dialog' },
    h('p', { class: 'hint' }, 'Reviews the hero\'s push, call and overcall decisions against the Nash ranges of a push-or-fold game with ICM. HRC analyzes one tournament at a time, because the prizes belong to the tournament.'),
    h('fieldset', { class: 'choices' }, h('legend', null, 'Analyze'),
      scopes.map(([, label], i) => h('div', { class: 'field check' }, scopeInputs[i], h('label', { for: scopeInputs[i].id }, label)))),
    h('fieldset', null, h('legend', null, 'ICM Prizes'),
      h('div', { class: 'field' }, h('label', { for: (prizes.id = uid('qa')) }, 'Prizes, from first place down'), prizes, h('p', { class: 'hint' }, label)),
      h('div', { class: 'tool-row' }, h('button', {
        type: 'button', class: 'small',
        async onclick() {
          const picked = await pickStructure();
          if (!picked) return;
          prizes.value = picked.payouts.join(', ');
          pko = picked.bounty_type === 'pko';
          bounty.value = picked.bounty_type === 'ko' ? picked.bounty ?? '' : '';
          describe();
          modal.showError(pko ? 'Quick Analyze does not support progressive knockout (PKO) structures. Pick another structure, or change the prizes to analyze without bounties.' : '');
        },
      }, 'Pick a structure...')),
      field('Knockout bounty per player', bounty, 'In the unit of the prizes; empty or 0 for none.')),
    h('fieldset', null, h('legend', null, 'Options'),
      h('div', { class: 'field-row two' }, field('EQDiff% Warning', warning, 'A play below this is marked as a warning.'), field('EQDiff% Mistake', mistake, 'A play below this is marked as a mistake.'))),
    h('fieldset', null, h('legend', null, 'Filters'),
      field('Max. effective BB', maxBb, 'Hands in which the hero\'s effective stack is deeper are not analyzed.'),
      field('Strict all-in filter', strict, 'Excludes hands more aggressively if action is not push-or-fold.')),
    h('fieldset', null, h('legend', null, 'Performance'),
      field('Use Multi-Threading', parallel, 'If enabled, Quick Analyze sends several requests at once and runs faster but locks up more resources. Disable to have it run with minimal disruption.')));
  const modal = openModal({
    title: 'Quick Analyze Settings', width: 560, body,
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Analyze', primary: true,
      onClick(m) {
        if (pko) { m.showError('Quick Analyze does not support progressive knockout (PKO) structures.'); return false; }
        let payouts;
        try { payouts = parseNumberList(prizes.value); } catch (e) { m.showError(`Prizes: ${e.message}.`); return false; }
        if (!payouts.length) { m.showError('Enter the ICM prizes, or pick a structure.'); return false; }
        const values = { scope: scopeInputs.find((i) => i.checked)?.value, payouts, bounty: Number(bounty.value) || 0, warning: Number(warning.value), mistake: Number(mistake.value), maxBb: Number(maxBb.value), strict: strict.checked, parallel: parallel.checked };
        if (![values.warning, values.mistake, values.maxBb].every(Number.isFinite) || values.maxBb <= 0) { m.showError('EQDiff% Warning, EQDiff% Mistake and Max. effective BB must be numbers.'); return false; }
        if (values.mistake > values.warning) { m.showError('EQDiff% Mistake must not be above EQDiff% Warning.'); return false; }
        prefs.set('quickAnalyze', { ...values, scope: undefined });
        return values;
      },
    }],
  });
  return (await modal.result) ?? null;
}

/**
 * The arguments of review_hands for the settings. The two limits are percentages in the display
 * unit: of the prizes in play (normalize), or of the total regular prizes, in which the operation
 * compares in the unit of the prizes.
 */
function reviewArgs(s, normalize) {
  const total = normalize ? 1 : s.payouts.reduce((a, b) => a + b, 0) || 1;
  return { payouts: s.payouts, bounty: s.bounty || 0, max_effective_bb: s.maxBb, strict: s.strict, normalize, warning_percent: s.warning * total, mistake_percent: s.mistake * total };
}

// ---- the view ----

function createImport(tab) {
  const params = tab.params;
  /** Every hand, in import order; `n` is its index. */
  let hands = [];
  /** [{ key, id, site, buyin, entrants, first, last, hands: [], settings }] */
  let tournaments = [];
  const log = [];
  /** Quick Analyze result per hand index. */
  const reviews = new Map();
  let normalize = displayArg() === 'table_equity';
  let current = null; // the selected tournament
  let busy = null; // { cancel } while Quick Analyze runs

  const error = h('div', { class: 'error', role: 'alert', hidden: true });
  const title = h('h1', null, 'Import');
  const summary = h('p', { class: 'hand-summary' });
  const progress = h('div', { class: 'run-banner', hidden: true });
  const logBox = h('pre', { class: 'output mono import-log', tabIndex: 0, 'aria-label': 'Import log' });
  const detail = h('div', { class: 'panel qa-detail' });
  const tournamentBody = h('tbody');
  const say = (line) => { log.push(line); logBox.textContent = log.join('\n'); };

  const menuFor = (x, at) => popupMenu([
    { label: 'Open Hand', keys: 'Alt+O', onSelect: () => openHand(x) },
    { label: 'Show History', disabled: !x.text, onSelect: () => showHistory(x) },
    'separator',
    { label: 'Quick Analyze...', keys: 'Alt+A', onSelect: () => quickAnalyze() },
  ], { ...at, label: 'Hand commands' });
  const common = { reviewOf: (x) => reviews.get(x.n), onSelect: (x) => drawDetail(x), onOpen: (x) => openHand(x), onMenu: menuFor };
  const tournamentHands = handsTable({ ...common, label: 'Hands of the selected tournament', withTournament: false, rows: () => current?.hands || [] });
  const allHands = handsTable({ ...common, label: 'All hands', withTournament: true, rows: () => hands });
  /** The tab strip of the result; set further down, after the parts it shows exist. */
  let tabs = null;
  const activeTable = () => (tabs?.current() === 'hands' ? allHands : tournamentHands);
  const selectedHand = () => activeTable().selected();

  // ---- loading ----
  function group() {
    const map = new Map();
    for (const x of hands) {
      const t = x.tournament;
      const key = t?.id ? `${x.site}:${t.id}` : `file:${x.source}`;
      if (!map.has(key)) map.set(key, { key, id: t?.id || `(no tournament number) ${x.source}`, site: x.site, buyin: buyinText(t), entrants: 0, first: null, last: null, hands: [], settings: null });
      const g = map.get(key);
      g.hands.push(x);
      g.entrants = Math.max(g.entrants, t?.entrants || 0, x.players.length);
      const dates = [t?.first_hand, t?.last_hand, x.date].filter(Boolean);
      for (const d of dates) { if (!g.first || d < g.first) g.first = d; if (!g.last || d > g.last) g.last = d; }
    }
    // Settings of an earlier Quick Analyze stay with their tournament.
    for (const g of map.values()) g.settings = tournaments.find((t) => t.key === g.key)?.settings || null;
    tournaments = [...map.values()].sort((a, b) => (b.last || '').localeCompare(a.last || ''));
    current = tournaments.find((t) => t.key === current?.key) || tournaments[0] || null;
  }

  function add(result, source, path) {
    for (const x of result.hands || []) hands.push({ ...x, n: hands.length, source, path });
  }

  async function loadFile(path) {
    const name = splitPath(path).name;
    try {
      const result = await run('import_hands', { path, include_text: true });
      add(result, name, path);
      say(`${name}: ${result.hands.length} hand${result.hands.length === 1 ? '' : 's'} imported`);
      for (const r of result.rejected || []) say(`  rejected (${r.site || 'unknown site'}): ${r.reason}`);
      if (result.unrecognized) say(`  ${result.unrecognized} piece${result.unrecognized === 1 ? '' : 's'} of text not recognized as a hand`);
    } catch (e) {
      say(`${name}: ${e.message}`);
    }
  }

  async function loadTracker(source) {
    const data = JSON.parse(await fs.readText(source));
    const tracker = data.tracker || params.tracker;
    if (Array.isArray(data.hands)) {
      // What "theta-tracker import" printed: the hands are converted already.
      add({ hands: data.hands }, tracker, null);
      say(`${data.hands.length} hands read from the output of theta-tracker`);
      if (data.log) say(data.log);
      return;
    }
    const rows = data.rows || [];
    // The rows carry whole hand histories: converted in parts that fit a request.
    let part = [];
    let size = 0;
    const parts = [];
    for (const row of rows) {
      const length = JSON.stringify(row).length;
      if (part.length && size + length > CHUNK_CHARS) { parts.push(part); part = []; size = 0; }
      part.push(row);
      size += length;
    }
    if (part.length) parts.push(part);
    for (const [i, some] of parts.entries()) {
      setStatus(`Converting tracker rows: part ${i + 1} of ${parts.length}`);
      const result = await run('tracker_import', { tracker, rows: some, time_offset: data.time_offset || 0, include_text: true });
      add(result, tracker, null);
      if (result.log) say(result.log);
    }
    say(`${rows.length} rows of the ${tracker === 'hem2' ? 'Hold\'em Manager 2' : 'PokerTracker 4'} query converted`);
  }

  async function load() {
    showError(error, '');
    title.textContent = params.title || 'Import';
    summary.textContent = 'Reading...';
    try {
      if (params.source) await loadTracker(params.source);
      for (const path of params.files || []) {
        setStatus(`Importing ${path}...`);
        await loadFile(path);
      }
      group();
      say(params.source ? `Successfully loaded ${hands.length} hands from database` : `Successfully imported ${hands.length} hands`);
      setStatus(`${hands.length} hands imported`);
      if (!hands.length) showError(error, `No hand was recognised. Supported are ${SUPPORTED_FORMATS}. The Import Log says what was found.`);
    } catch (e) {
      showError(error, e.message);
      say(e.message);
    }
    drawAll();
    if (!hands.length) tabs.show('log');
  }

  // ---- drawing ----
  function stats(list) {
    let reviewed = 0; let mistakes = 0; let warnings = 0; let total = 0; let lost = 0;
    for (const x of list) {
      const r = reviews.get(x.n);
      if (!r || r.skipped || r.error || r.percent == null) continue;
      reviewed++;
      total += r.percent;
      if (r.verdict === 'mistake') { mistakes++; lost += r.percent; }
      if (r.verdict === 'warning') { warnings++; lost += r.percent; }
    }
    return { reviewed, mistakes, warnings, total, lost };
  }
  /** An EQDiff that is in percent already (of the prizes in play, or of the regular prizes: the Equity Display preference). */
  const diffText = (percent) => `${signed(percent, 2)}%`;
  const unitText = (r) => (r.table ? 'in percent of the prizes in play (Table Equity)' : 'in percent of the total regular prizes');

  const sameDay = (t) => !!t.first && !!t.last && t.first.slice(0, 10) === t.last.slice(0, 10);
  function drawTournaments() {
    clear(tournamentBody);
    for (const t of tournaments) {
      const s = stats(t.hands);
      const pick = h('button', { type: 'button', class: 'link', 'aria-pressed': String(t === current), onclick: () => { current = t; tournamentHands.reset(); drawTournaments(); drawDetail(null); } }, t.id);
      tournamentBody.append(h('tr', { 'aria-selected': String(t === current) },
        h('th', { scope: 'row' }, pick), h('td', null, t.buyin), h('td', { class: 'numeric' }, t.entrants ? String(t.entrants) : ''),
        h('td', null, (t.first || '').slice(0, 16)), h('td', null, sameDay(t) ? (t.last || '').slice(11, 16) : (t.last || '').slice(0, 16)), h('td', { class: 'numeric' }, String(t.hands.length)),
        h('td', { class: 'numeric', title: t.settings ? `${s.reviewed} hands analyzed, ${s.warnings} warnings` : 'Not analyzed yet' }, t.settings ? `${s.mistakes} / ${s.warnings}` : ''),
        h('td', { class: 'numeric' }, t.settings && s.reviewed ? diffText(s.lost) : '')));
    }
    if (!tournaments.length) tournamentBody.append(h('tr', null, h('td', { colSpan: 8, class: 'hint' }, 'No tournaments.')));
  }

  function drawAll() {
    const s = stats(hands);
    const sources = params.files?.length ? `${params.files.length} file${params.files.length === 1 ? '' : 's'}` : 'a tracker database';
    title.textContent = params.title || 'Import';
    summary.textContent = `${hands.length} hands in ${tournaments.length} tournament${tournaments.length === 1 ? '' : 's'} from ${sources}.`
      + (s.reviewed ? ` Quick Analyze: ${s.reviewed} hands analyzed, ${s.mistakes} mistakes, ${s.warnings} warnings, EQDiff of the flagged plays ${diffText(s.lost)}.` : ' Not analyzed yet.');
    drawTournaments();
    tournamentHands.draw();
    allHands.draw();
    drawButtons();
    bus.emit('tabs');
  }

  // ---- one hand ----
  function openHand(x = selectedHand()) {
    if (!x) return toast('Select a hand first.', 'error');
    if (!x.nash) return toast('This hand has no stacks and blinds to set up.', 'error');
    const args = structuredClone(x.nash);
    const settings = tournaments.find((t) => t.hands.includes(x))?.settings;
    const notes = [`From the hand history ${x.name || x.id}${x.source ? ` (${x.source})` : ''}: the hero is ${heroOf(x)?.name || 'unknown'} in ${positionOf(x) || '?'}${heroOf(x)?.cards ? ` holding ${heroOf(x).cards}` : ''}.`];
    if (settings) {
      args.equity = { model: 'icm', payouts: settings.payouts };
      if (settings.bounty > 0) args.equity.bounty = { type: 'knockout', amount: settings.bounty };
      notes.push('The equity model is ICM with the prizes of Quick Analyze.');
    } else if (x.bounties) {
      notes.push(`Bounties of the players in the history: ${x.bounties.join(', ')}.`);
    }
    const history = x.text ? { text: x.text, name: x.name || x.id || '', players: x.players || [] } : null;
    return openWizard({ args, engine: 'monte_carlo', name: x.name || `Hand ${x.id}`, notes, history });
  }

  function showHistory(x = selectedHand()) {
    if (!x) return toast('Select a hand first.', 'error');
    if (!x.text) return messageDialog('The text of this hand was not kept by the import.', { title: 'History' });
    const pre = h('pre', { class: 'output mono history-text', tabIndex: 0 }, x.text);
    return openModal({
      title: `History for Hand ${x.id ?? x.name ?? ''}`, width: 820, body: pre,
      buttons: [{ label: 'Copy', onClick: async () => { toast((await copyText(x.text)) ? 'History copied' : 'The browser refused to copy'); return false; } }, { label: 'Close', primary: true, value: true }],
    }).result;
  }

  let detailSequence = 0;
  async function drawDetail(x) {
    const mine = ++detailSequence;
    clear(detail);
    drawButtons();
    if (!x) {
      detail.append(h('p', { class: 'hint' }, 'Select a hand to see it. Double-click or Enter opens it in the hand setup.'));
      return;
    }
    const r = reviews.get(x.n);
    const hero = heroOf(x);
    const names = seatNames(x.players.length, x.skip_sb);
    detail.append(
      h('div', { class: 'panel-head' }, h('h2', null, `Hand ${x.id ?? x.name}`), h('span', { class: 'spacer' }),
        h('button', { type: 'button', class: 'small', onclick: () => openHand(x) }, 'Open Hand'),
        h('button', { type: 'button', class: 'small', disabled: !x.text, onclick: () => showHistory(x) }, 'Show History')),
      h('p', { class: 'hint' }, `${x.site}, ${x.date || 'no date'}, level ${levelOf(x)}, ${x.players.length} players${x.board?.length ? `, board ${x.board.join(' ')}` : ''}.`),
      h('div', { class: 'table-wrap' }, h('table', { class: 'data qa-players' },
        h('thead', null, h('tr', null, ['Pos.', 'Player', 'Stack', 'BB', 'Before the flop'].map((t, i) => h('th', { scope: 'col', class: i === 2 || i === 3 ? 'numeric' : '' }, t)))),
        h('tbody', null, x.players.map((p, i) => {
          const did = (x.actions || []).filter((a) => a.street === 0 && a.player === i).map((a) => `${a.action}${a.amount != null ? ` ${plain(a.amount, 2)}` : ''}${a.all_in ? ' (all-in)' : ''}`).join(', ');
          return h('tr', { class: i === x.hero ? 'acting' : '' }, h('th', { scope: 'row' }, names[i] || ''), h('td', null, p.name, i === x.hero ? ' (hero)' : '', p.cards ? [' ', boardEl(parseCards(p.cards))] : ''),
            h('td', { class: 'numeric' }, plain(p.stack, 2)), h('td', { class: 'numeric' }, x.big_blind > 0 ? plain(p.stack / x.big_blind, 1) : ''), h('td', null, did));
        })))));
    if (!r) {
      detail.append(h('p', { class: 'note' }, 'Run Quick Analyze for this tournament to calculate details.'));
      return;
    }
    if (r.error) return void detail.append(h('p', { class: 'note warn' }, `An error occured while analyzing this hand: ${r.error}`));
    if (r.skipped) return void detail.append(h('p', { class: 'note' }, `Hand not analyzed: ${r.skipped}`));
    const played = r.played ? r.decision : 'fold';
    const facts = h('table', { class: 'data settings qa-facts' }, h('tbody', null, [
      ['Decision', `${r.decision} with ${r.hero_hand}${hero?.cards ? ` (${hero.cards})` : ''}; players in the pot: ${(r.seats || []).map((s) => names[s] ?? s).join(', ')}`],
      ['Hero\'s play', played],
      ['Nash range', r.range != null ? `${r.range || 'no hands'}${r.in_range != null ? ` (${r.hero_hand} is ${r.in_range ? 'in' : 'not in'} it)` : ''}` : 'nothing to decide: nobody entered the pot'],
      ['EQDiff', r.percent != null ? `${diffText(r.percent)}: what the play gained over the alternative, ${unitText(r)}` : ''],
      ['Verdict', r.verdict],
    ].map(([k, v]) => h('tr', null, h('th', { scope: 'row' }, k), h('td', null, v)))));
    detail.append(facts);
    if (r.range == null || !x.text) return;
    // The per-class values of this one decision: the Nash range and the gain of playing each hand.
    const box = h('div', { class: 'qa-grid' }, h('p', { class: 'hint' }, 'Calculating the decision in detail...'));
    detail.append(box);
    try {
      const settings = tournaments.find((t) => t.hands.includes(x))?.settings || qaSettings();
      let full = x.full || (await run('review_hands', { text: x.text, ...reviewArgs(settings, r.table), full: true }).catch(() => null))?.hands?.[0];
      if (!full?.range_by_class && x.path) {
        // Not every hand can be read on its own (the tournament may be in the head of its file):
        // then the whole file is reviewed in detail, once, for all of its hands.
        const inFile = hands.filter((y) => y.path === x.path);
        if (inFile.length <= 2000) {
          const rows = (await run('review_hands', { path: x.path, ...reviewArgs(settings, r.table), full: true })).hands || [];
          if (rows.length === inFile.length) inFile.forEach((y, i) => { if (rows[i].range_by_class && tournaments.find((t) => t.hands.includes(y))?.settings === settings) y.full = rows[i]; });
          full = x.full;
        }
      }
      if (mine !== detailSequence) return;
      if (!full?.range_by_class) { clear(box).append(h('p', { class: 'hint' }, 'The per-hand values of this decision are not available: the hand cannot be read on its own, and its file is too large to review in detail.')); return; }
      x.full = full;
      const heroIndex = CLASS_INDEX.get(r.hero_hand);
      const gains = full.ev_by_class.map((v) => v * r.scale);
      const span = Math.max(1e-9, ...gains.map((v) => Math.abs(v)));
      const readout = h('p', { class: 'readout' });
      const hover = (i) => {
        if (i == null) { readout.textContent = `The hero held ${r.hero_hand}.`; return; }
        readout.replaceChildren(h('strong', null, CLASS_NAMES[i]), ` ${r.decision} ${pct(full.range_by_class[i])} of the time in the Nash range; ${r.decision} over fold ${diffText(gains[i])}${i === heroIndex ? ' (the hero\'s hand)' : ''}`);
      };
      const grid = createGrid({ label: `Nash ${r.decision} range and EQDiff per hand`, onHover: hover });
      const legend = h('p', { class: 'legend' });
      let mode = prefs.get('quickAnalyzeGrid') === 'gain' ? 'gain' : 'range';
      const paint = () => {
        legend.textContent = mode === 'range'
          ? `The hands of the Nash ${r.decision} range; the hero's hand is marked.`
          : `What a ${r.decision} gains over a fold with each hand, ${unitText(r)}: the EV High colour is a gain, the EV Low colour a loss.`;
        grid.paint((i) => {
          const mark = i === heroIndex ? 'hero' : null;
          if (mode === 'range') {
            const w = full.range_by_class[i];
            if (!(w > 0) && i !== heroIndex) return null;
            return { fraction: w, color: 'var(--range-fill)', on: 'var(--on-series-1)', value: mark, describe: `${CLASS_NAMES[i]}: ${pct(w)} ${r.decision}${mark ? ' (the hero\'s hand)' : ''}` };
          }
          const v = gains[i];
          const strength = Math.round(Math.min(1, Math.abs(v) / span) * 100);
          return {
            fraction: 1, color: `color-mix(in oklab, var(--${v >= 0 ? 'pos' : 'neg'}) ${strength}%, var(--mid))`, on: inkOn(`color-mix(in oklab, var(--${v >= 0 ? 'pos' : 'neg'}) ${strength}%, var(--mid))`),
            value: v.toFixed(1), describe: `${CLASS_NAMES[i]}: ${diffText(v)}${mark ? ' (the hero\'s hand)' : ''}`,
          };
        });
      };
      const pick = h('div', { class: 'segmented', role: 'radiogroup', 'aria-label': 'What the grid shows' },
        [['range', `Nash ${r.decision} range`], ['gain', 'EQDiff% per hand']].map(([value, text]) => {
          const radio = h('input', { type: 'radio', name: `qa-grid-${x.n}`, value, checked: value === mode });
          radio.addEventListener('change', () => { mode = value; prefs.set('quickAnalyzeGrid', mode); paint(); });
          return h('label', null, radio, h('span', null, text));
        }));
      clear(box).append(h('div', { class: 'grid-tools' }, pick), legend, grid.el, readout);
      hover(null);
      paint();
    } catch (e) {
      if (mine === detailSequence) clear(box).append(h('p', { class: 'hint' }, `The decision could not be calculated in detail: ${e.message}`));
    }
  }

  // ---- Quick Analyze ----
  async function quickAnalyze() {
    if (busy) return;
    if (!hands.length) return void toast('There are no hands to analyze.', 'error');
    const scopes = [];
    if (current) scopes.push(['one', `Tournament ${current.id} (${current.hands.length} hand${current.hands.length === 1 ? '' : 's'})`]);
    if (tournaments.length > 1 || !current) scopes.push(['all', `All ${tournaments.length} tournaments (${hands.length} hands), with the same prizes`]);
    const settings = await quickAnalyzeDialog(scopes);
    if (!settings) return;
    normalize = displayArg() === 'table_equity';
    const targets = settings.scope === 'one' && current ? [current] : tournaments;
    const inScope = new Set(targets.flatMap((t) => t.hands.map((x) => x.n)));
    const args = reviewArgs(settings, normalize);
    // review_hands gives eq_diff as a fraction of the prizes in play, or in the unit of the prizes.
    const scale = normalize ? 100 : 100 / (settings.payouts.reduce((a, b) => a + b, 0) || 1);

    // Files are reviewed whole (a hand of a file is not always readable on its own: iPoker and
    // Merge keep the tournament in a header); tracker hands are sent as text, in parts.
    const jobs = [];
    const files = new Map();
    const loose = [];
    for (const x of hands) {
      if (!inScope.has(x.n)) continue;
      if (x.path) { if (!files.has(x.path)) files.set(x.path, hands.filter((y) => y.path === x.path)); } else if (x.text) loose.push(x);
    }
    for (const [path, list] of files) jobs.push({ label: splitPath(path).name, list, args: { path, ...args } });
    let part = [];
    let size = 0;
    const flush = () => { if (part.length) jobs.push({ label: `${part.length} hands`, list: part, args: { text: part.map((x) => x.text).join('\n\n\n'), ...args } }); part = []; size = 0; };
    for (const x of loose) {
      if (size + x.text.length > CHUNK_CHARS) flush();
      part.push(x);
      size += x.text.length;
    }
    flush();
    if (!jobs.length) return void toast('These hands have no text to analyze.', 'error');

    const started = performance.now();
    const state = { cancelled: false, done: 0 };
    busy = { cancel: () => { state.cancelled = true; drawProgress(); } };
    const bar = h('div', { class: 'progress' }, h('span'));
    const text = h('span', { class: 'run-status' });
    const cancel = h('button', { type: 'button', class: 'small', onclick: () => busy?.cancel() }, 'Cancel');
    clear(progress).append(h('div', { class: 'run-line' }, h('strong', null, 'Quick Analyze'), text, cancel), bar);
    progress.hidden = false;
    function drawProgress() {
      bar.firstChild.style.width = `${Math.round((state.done / jobs.length) * 100)}%`;
      text.textContent = state.cancelled ? 'Stopping after the requests that are running...' : `${state.done} of ${jobs.length} ${jobs.length === 1 ? 'part' : 'parts'} done`;
      cancel.disabled = state.cancelled;
    }
    drawProgress();
    drawButtons();
    let processed = 0;
    const failures = [];
    async function runJob(job) {
      if (state.cancelled) return;
      try {
        const result = await run('review_hands', job.args);
        const rows = result.hands || [];
        // The review lists the hands as the import did; ids confirm it, and match the hands if it did not.
        const aligned = rows.length === job.list.length && rows.every((r, i) => r.id == null || job.list[i].id == null || r.id === job.list[i].id);
        const byId = aligned ? null : new Map(rows.filter((r) => r.id != null).map((r) => [r.id, r]));
        job.list.forEach((x, i) => {
          const r = aligned ? rows[i] : byId.get(x.id);
          if (r && inScope.has(x.n)) { reviews.set(x.n, { ...r, scale, table: normalize, percent: r.eq_diff != null ? r.eq_diff * scale : null }); x.full = null; processed++; }
        });
      } catch (e) {
        failures.push(`${job.label}: ${e.message}`);
      }
      state.done++;
      drawProgress();
    }
    const queue = [...jobs];
    const workers = Array.from({ length: settings.parallel ? Math.min(4, jobs.length) : 1 }, async () => { while (queue.length && !state.cancelled) await runJob(queue.shift()); });
    await Promise.all(workers);
    for (const t of targets) t.settings = settings;
    busy = null;
    progress.hidden = true;
    const ms = Math.round(performance.now() - started);
    const s = stats(hands.filter((x) => inScope.has(x.n)));
    const line = `Quick analyze processed ${processed} hands in ${ms} ms${state.cancelled ? ' (stopped)' : ''}: ${s.reviewed} analyzed, ${s.mistakes} mistakes, ${s.warnings} warnings`;
    say(line);
    for (const f of failures) say(`  failed: ${f}`);
    setStatus(line);
    if (failures.length) showError(error, `Quick Analyze failed for ${failures.join('; ')}`);
    drawAll();
    drawDetail(selectedHand());
  }

  async function addFiles() {
    const picked = await pickFile({ title: 'Add hand history files', filters: HISTORY_FILTERS, multiple: true, start: prefs.get('importDir') || undefined });
    if (!picked?.length) return;
    params.files = [...(params.files || []), ...picked.filter((p) => !(params.files || []).includes(p))];
    for (const path of picked) if (!hands.some((x) => x.path === path)) await loadFile(path);
    group();
    say(`Successfully imported ${hands.length} hands`);
    drawAll();
    openTab({ kind: 'import', id: tab.id, params });
  }

  // ---- layout ----
  const buttons = h('div', { class: 'hand-buttons' });
  function drawButtons() {
    const x = hands.length ? selectedHand() : null;
    clear(buttons).append(...[
      h('button', { type: 'button', class: 'primary', disabled: !hands.length || !!busy, title: 'Review the hero\'s push-or-fold decisions against Nash ranges (Alt+A)', onclick: () => quickAnalyze() }, 'Quick Analyze...'),
      h('button', { type: 'button', disabled: !x, title: 'Open the selected hand in the hand setup (Alt+O)', onclick: () => openHand() }, 'Open Hand'),
      h('button', { type: 'button', disabled: !x?.text, onclick: () => showHistory() }, 'Show History'),
      params.source ? null : h('button', { type: 'button', onclick: () => addFiles().catch((e) => showError(error, e.message)) }, 'Add Files...'),
    ].filter(Boolean));
  }

  tabs = createTabs({
    label: 'Import result', className: 'import-tabs',
    onChange: () => { drawDetail(null); },
    tabs: [
      {
        id: 'tournaments', title: 'Tournaments',
        create: () => h('div', null,
          h('div', { class: 'table-wrap import-tournaments' }, h('table', { class: 'data', 'aria-label': 'Tournaments' },
            h('thead', null, h('tr', null, [['Tournament'], ['Buyin'], ['Players', 1], ['Start'], ['End'], ['Hands', 1], ['Mist. / Warn.', 1, 'Mistakes and warnings found by Quick Analyze'], ['EQDiff', 1, 'Sum of the EQDiff of the plays marked as mistake or warning']].map(([t, n, tip]) => h('th', { scope: 'col', class: n ? 'numeric' : '', title: tip || null }, t)))),
            tournamentBody)),
          h('h3', { class: 'import-sub' }, 'Hands of the selected tournament'), tournamentHands.el),
      },
      { id: 'hands', title: 'Hands', create: () => allHands.el },
      { id: 'log', title: 'Import Log', create: () => logBox },
    ],
  });

  const el = h('div', { class: 'import-view' },
    h('div', { class: 'panel hand-head' }, h('div', { class: 'hand-head-text' }, title, summary), buttons),
    progress, error,
    h('div', { class: 'import-main' }, h('div', { class: 'panel import-lists' }, tabs.el), detail));
  drawButtons();
  drawDetail(null);
  load();

  return {
    el,
    quickAnalyze, openHand, showHistory,
    hasHands: () => hands.length > 0,
    hasSelection: () => !!selectedHand(),
    canClose: async () => { busy?.cancel(); return true; },
  };
}

/** Opens (or shows again) the import of some files, or of tracker hands kept in a file of the server. */
export function openImport({ files, source, tracker, title }) {
  const key = source || (files || []).join('|');
  let hash = 0;
  for (const c of key) hash = (hash * 31 + c.charCodeAt(0)) | 0;
  const name = title || (source ? 'Import: tracker database' : files.length === 1 ? `Import: ${splitPath(files[0]).name}` : `Import: ${files.length} files`);
  return openTab({ kind: 'import', id: `import:${(hash >>> 0).toString(36)}`, params: { files, source, tracker, title: name } });
}

/** "Import from Hand History Files": pick one or more files on the server, or send them up. */
export async function importFiles() {
  const picked = await pickFile({ title: 'Import from Hand History Files', filters: HISTORY_FILTERS, multiple: true, okLabel: 'Import', start: prefs.get('importDir') || undefined });
  if (!picked?.length) return null;
  return openImport({ files: picked });
}

/** HRC's File > Import: the choice between the two sources. */
async function importChoice() {
  const choice = await openModal({
    title: 'Import Hands or Tournaments', width: 520,
    body: h('div', { class: 'import-choice' },
      h('p', { class: 'hint' }, `Supported formats: ${SUPPORTED_FORMATS}.`)),
    buttons: [{ label: 'Cancel', value: null }, { label: 'Tracker Database...', value: 'tracker' }, { label: 'HandHistory File(s)...', primary: true, value: 'files' }],
  }).result;
  if (choice === 'files') await importFiles();
  if (choice === 'tracker') runCommand('file.importTracker');
}

export function registerImport() {
  registerView('import', { title: (p) => p.title || 'Import', create: createImport });
  const view = (ctx) => (ctx.tab?.kind === 'import' ? ctx.tab.view : null);
  registerCommand({ id: 'file.import', title: 'Import...', toolbarTitle: 'Import', menu: 'File', group: 2, order: 30, description: 'Import hands from hand-history files or from a tracker database', run: importChoice });
  registerCommand({ id: 'file.importFiles', title: 'Import from Hand History Files...', menu: 'File', group: 2, order: 40, description: `Read ${SUPPORTED_FORMATS}`, run: importFiles });
  registerCommand({ id: 'import.openHand', scope: 'import', title: 'Open Hand', menu: 'Hand', group: 7, order: 10, keys: 'Alt+O', description: 'Open the selected imported hand in the hand setup', enabled: (ctx) => !!view(ctx)?.hasSelection(), run: (ctx) => view(ctx).openHand() });
  registerCommand({ id: 'import.showHistory', scope: 'import', title: 'Show History', menu: 'Hand', group: 7, order: 20, description: 'The original text of the selected imported hand', enabled: (ctx) => !!view(ctx)?.hasSelection(), run: (ctx) => view(ctx).showHistory() });
  registerCommand({ id: 'import.quickAnalyze', scope: 'import', title: 'Quick Analyze...', menu: 'Hand', group: 7, order: 30, keys: 'Alt+A', description: 'Review the hero\'s push-or-fold decisions of imported hands against Nash ranges', enabled: (ctx) => !!view(ctx)?.hasHands(), run: (ctx) => view(ctx).quickAnalyze() });
}
