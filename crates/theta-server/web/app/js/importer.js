// theta app: the Import page (#/import, I). Tournament hand histories, from files (several at once,
// sent from this computer or picked in the theta folder), pasted text or a tracker database
// (tracker.js), read by import_hands; browsed by tournament and hand (sort, filter, pages of 400);
// Quick analyze (review_hands): the hero's push / call decisions against the push-or-fold
// equilibrium under ICM, with verdicts and EQDiff; a hand's detail with its Nash range on the grid
// (the hero's hand pinned); Open in Preflop puts the hand's stacks and blinds in the spot form;
// Show history. Keys in the hands list: ↑ ↓ Home End move, Enter or Alt+O opens the hand in
// Preflop, H shows its history; Alt+A Quick analyze.

import { run, fs, splitPath } from './api.js';
import { h, clear, fmt, field, listField, num, button, segmented, select, dialog, progressBar, store, toast, copyText, handoff, showProblem, problemEl } from './ui.js';
import { blindsOf, payerOf } from './typed.js';
import { POSITIONS, seatLabels } from './positions.js';
import { CLASS_INDEX } from './range.js';
import { decorate } from './actions.js';
import { createRangeViewer, cardsText } from './rangeviewer.js';
import { settings } from './settings.js';
import { pickServerFile } from './filebrowser.js';
import { listText, prizesIn } from './typed.js';
import { trackerImportDialog, trackerOffered } from './tracker.js';

/** The largest text sent in one request (the server takes bodies up to 1 MB; JSON escaping adds). */
const CHUNK_CHARS = 350_000;
const PAGE = 400;
const QA_DEFAULTS = { payouts: '50, 30, 20', bounty: 0, warning: 0.1, mistake: -0.2, maxBb: 10, strict: true };
export const SUPPORTED = 'PokerStars, Full Tilt, PartyPoker, iPoker, Ongame, Cake, Merge, 888, Winamax, Bovada, Winning, PKR, GG and CoinPoker tournament hand histories (.txt, .xml)';

const heroOf = (x) => (x.hero != null ? x.players?.[x.hero] : null);
const positionOf = (x) => (x.hero != null ? seatLabels(x.players.length)[x.hero] ?? '' : '');
const plain = (v, d = 2) => (v == null ? '' : Number.isInteger(v) ? String(v) : fmt.num(v, d));
const blindsIn = (x) => {
  const blinds = { sb: x.small_blind ?? 0, bb: x.big_blind ?? 0, ante: x.ante ?? 0, payer: payerOf(x.nash?.ante_type) };
  // (Where the hand does not say who posts the ante, neither does this.)
  return blinds.ante > 0 && !x.nash?.ante_type ? `${blindsOf({ ...blinds, ante: 0 }, plain)} ante ${plain(x.ante)}` : blindsOf(blinds, plain);
};
const inBb = (chips, x) => (chips != null && x.big_blind > 0 ? chips / x.big_blind : null);
const buyinText = (t) => (t && (t.buy_in || t.fee) ? `${plain(t.buy_in ?? 0)}+${plain(t.fee ?? 0)}` : '');
const diffText = (p) => (p == null ? '' : `${fmt.signed(p, 2)}%`);
function actionOf(x) {
  const first = (x.actions || []).find((a) => a.street === 0 && a.player === x.hero);
  if (!first) return '';
  const word = { fold: 'Fold', check: 'Check', call: 'Call', raise: 'Raise' }[first.action] || first.action;
  if (first.all_in) return first.action === 'raise' ? 'Push' : 'Call all-in';
  return first.amount != null && first.action === 'raise' ? `${word} ${plain(first.amount)}` : word;
}

/** The arguments of review_hands: the two limits are percentages of the prizes in play (normalize) or of the total. */
export function reviewArgs(s, normalize) {
  const total = normalize ? 1 : s.payouts.reduce((a, b) => a + b, 0) || 1;
  return { payouts: s.payouts, bounty: s.bounty || 0, max_effective_bb: s.maxBb, strict: s.strict, normalize, warning_percent: s.warning * total, mistake_percent: s.mistake * total };
}

/**
 * A hand of an import as the Preflop spot form takes it (handoff.spot): the form fills itself from `nash` alone, so the
 * prizes (and a knockout bounty) go into its equity model. Without prizes the form is in chip EV.
 */
export function spotHandoff(x, { payouts, bounty, ...extra } = {}) {
  const nash = structuredClone(x.nash);
  if (payouts?.length > 1) nash.equity = { model: 'icm', payouts: [...payouts], ...(bounty > 0 ? { bounty: { type: 'knockout', amount: bounty } } : {}) };
  return { nash, name: x.name || `Hand ${x.id}`, hero: x.hero, history: x.text || null, source: x.source || null, ...extra };
}

export function importPage() {
  const hands = [];
  const reviews = new Map();
  const log = [];
  let tournaments = [];
  let current = null;
  let scope = 'tournament'; // which hands the list shows: this tournament or all
  let sel = null; // hand n
  let shown = PAGE;
  let sort = { id: 'date', dir: 1 };
  const filter = { text: '', pos: '', result: '', maxBb: '', pushFold: false };
  let busy = null;

  // ---------- left: sources ----------
  const fileInput = h('input', { type: 'file', multiple: true, accept: '.txt,.xml,.log', hidden: true });
  const drop = h('label', { class: 'mh-drop', tabindex: 0 }, h('b', null, 'Drop hand-history files'), h('span', { class: 'small muted' }, 'or click to choose them (several at once)'), fileInput);
  const paste = h('textarea', { class: 'mono', rows: 4, placeholder: 'or paste hands here', spellcheck: 'false', 'aria-label': 'Pasted hand histories' });
  const pb = progressBar();
  pb.el.hidden = true;
  const err = h('p', { class: 'err', hidden: true, role: 'alert' });
  const logEl = h('pre', { class: 'mono small im-log', tabindex: 0, 'aria-label': 'Import log' });
  /** What the last import did not read, for the page to say (the log says it by file). @type {{ cash: number, unread: number, reasons: Map<string, number> }} */
  let missed = { cash: 0, unread: 0, reasons: new Map() };
  const missedEl = h('div', { class: 'note', hidden: true, role: 'status' });
  function sayMissed() {
    const { cash, unread, reasons } = missed;
    const lines = [
      cash ? `${cash} cash hand${cash === 1 ? '' : 's'} left out: only tournament hands are read.` : '',
      unread > 0 ? `${unread} piece${unread === 1 ? '' : 's'} of text could not be read as a hand: cut short, or not in a form Theta knows.` : '',
      ...[...reasons].map(([why, n]) => `${n} hand${n === 1 ? '' : 's'} left out: ${why}.`),
    ].filter(Boolean);
    clear(missedEl, lines.map((l) => h('p', null, l)));
    missedEl.hidden = !lines.length;
  }
  const say = (line) => { log.push(line); logEl.textContent = log.join('\n'); };
  fileInput.addEventListener('change', async () => { const files = [...(fileInput.files || [])]; fileInput.value = ''; await importBrowserFiles(files); });
  drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  drop.addEventListener('dragleave', () => drop.classList.remove('over'));
  drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); importBrowserFiles([...(e.dataTransfer?.files || [])]); });
  const left = h('aside', { class: 'pane pane-l', 'aria-label': 'Hand histories' },
    h('div', { class: 'pane-head' }, h('h2', null, 'Import')),
    h('div', { class: 'pane-body' },
      h('div', { class: 'sec' }, drop,
        h('div', { class: 'row' }, button('Theta folder…', () => pickOnServer(), { kind: 'sm', title: 'Hand histories already in the theta folder' }), trackerOffered() ? button('From a tracker…', () => fromTracker(), { kind: 'sm', title: 'PokerTracker 4 or Hold\'em Manager 2 (theta-tracker)' }) : null),
        paste, button('Import the pasted text', () => importText(paste.value, 'Pasted text'), { kind: 'sm' }),
        h('p', { class: 'small faint' }, `Reads ${SUPPORTED}.`)),
      h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Quick analyze'),
        h('p', { class: 'small muted' }, 'The hero\'s push, call and overcall decisions against the push-or-fold equilibrium of their stacks under ICM.'),
        button('Quick analyze…', () => quickAnalyze(), { kind: 'primary', keys: '⌥A' })),
      h('details', { class: 'sec' }, h('summary', { class: 'sec-t' }, 'Import log'), logEl)),
    h('div', { class: 'solve-bar' }, err, pb.el));

  // ---------- middle: tournaments and hands ----------
  const summary = h('p', { class: 'small muted', 'aria-live': 'polite' });
  const tourBody = h('tbody');
  const tourTable = h('table', { class: 'tbl im-tours' },
    h('thead', null, h('tr', null, ['Tournament', 'Buy-in', 'Players', 'Start', 'End', 'Hands', 'Mistakes / warnings', 'EQDiff'].map((t) => h('th', { class: /Players|Hands|EQDiff|Mistakes/.test(t) ? 'num' : null }, t)))), tourBody);
  const COLS = [
    { id: 'verdict', title: 'Diff%', num: true, value: (x) => reviews.get(x.n)?.percent ?? -1e9 },
    { id: 'date', title: 'Date', value: (x) => x.date || '' },
    { id: 'cards', title: 'Cards', value: (x) => (x.hero_hand ? -(CLASS_INDEX.get(x.hero_hand) ?? 0) : 1) },
    { id: 'action', title: 'Action', value: (x) => actionOf(x) },
    { id: 'pos', title: 'Pos.', value: (x) => (x.hero != null ? x.players.length - x.hero : 99) },
    { id: 'eff', title: 'BB (eff)', num: true, value: (x) => inBb(x.effective_stack, x) ?? 1e9 },
    { id: 'players', title: 'Players', num: true, value: (x) => x.players.length },
    { id: 'level', title: 'Level', num: true, value: (x) => x.big_blind },
    { id: 'tournament', title: 'Tournament', value: (x) => x.tournament?.id || '' },
  ];
  const headRow = h('tr');
  const handBody = h('tbody');
  const handTable = h('table', { class: 'tbl im-hands' }, h('thead', null, headRow), handBody);
  const handWrap = h('div', { class: 'im-hands-wrap', tabindex: 0, role: 'grid', 'aria-label': 'Hands (arrows move, Enter opens in Preflop, H the history)' }, handTable);
  const count = h('span', { class: 'small muted' });
  const more = button('Show more', () => { shown += PAGE; drawHands(); }, { kind: 'ghost sm' });
  const textIn = h('input', { type: 'search', placeholder: 'Search: cards, position, action, tournament', 'aria-label': 'Search the hands', spellcheck: 'false' });
  textIn.addEventListener('input', () => { filter.text = textIn.value.trim().toLowerCase(); shown = PAGE; drawHands(); });
  const posSel = select([['', 'Any position'], ...['BTN', 'SB', 'BB', ...POSITIONS.slice(3)].map((p) => [p, p])], '', (v) => { filter.pos = v; shown = PAGE; drawHands(); }, { label: 'Position' });
  const resSel = select([['', 'Any result'], ['analyzed', 'Analyzed'], ['none', 'Not analyzed'], ['flagged', 'Mistakes and warnings'], ['mistake', 'Mistakes'], ['warning', 'Warnings'], ['good', 'Good']], '', (v) => { filter.result = v; shown = PAGE; drawHands(); }, { label: 'Result' });
  const maxIn = num('', { min: 0, step: 1, label: 'Max BB (eff)', width: '70px', onInput: (v) => { filter.maxBb = v ?? ''; shown = PAGE; drawHands(); } });
  maxIn.placeholder = 'max bb';
  const pfBox = h('input', { type: 'checkbox' });
  pfBox.addEventListener('change', () => { filter.pushFold = pfBox.checked; shown = PAGE; drawHands(); });
  const scopeSeg = segmented([['tournament', 'This tournament'], ['all', 'All hands']], scope, (v) => { scope = v; shown = PAGE; drawHands(); }, { label: 'Hands of', small: true });
  const center = h('section', { class: 'center', 'aria-label': 'Imported hands' }, h('div', { class: 'center-body im-center' },
    h('div', { class: 'sec' }, missedEl, summary, h('div', { class: 'im-tours-wrap' }, tourTable)),
    h('div', { class: 'sec' },
      h('div', { class: 'im-filters' }, scopeSeg, textIn, posSel, resSel, maxIn, h('label', { class: 'chk small' }, pfBox, ' Push or fold only'),
        h('span', { class: 'bar-spacer' }),
        button('Open in Preflop', () => openHand(), { kind: 'sm', title: 'The hand\'s stacks, blinds and antes in the Preflop spot form (Enter, ⌥O)' }),
        button('Show history', () => showHistory(), { kind: 'sm', title: 'H' })),
      handWrap, h('div', { class: 'row' }, count, more))));

  // ---------- right: the hand ----------
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Hand' }, h('div', { class: 'pane-head' }, h('h2', null, 'Hand')), sideBody);
  const el = h('div', { class: 'study' }, left, center, side);

  // ---------- importing ----------
  function add(result, source, path) {
    for (const x of result.hands || []) hands.push({ ...x, n: hands.length, source, path });
    say(`${source}: ${(result.hands || []).length} hand${(result.hands || []).length === 1 ? '' : 's'} imported`);
    for (const r of result.rejected || []) { say(`  rejected (${r.site || 'unknown site'}): ${r.reason}`); missed.reasons.set(r.reason, (missed.reasons.get(r.reason) ?? 0) + 1); }
    missed.cash += result.cash_hands || 0;
    missed.unread += Math.max(0, (result.unrecognized || 0) - (result.cash_hands || 0));
    if (result.not_solvable) say(`  ${result.not_solvable} cannot be solved: the antes follow no rule the solver has`);
    if (result.unrecognized) say(`  ${result.unrecognized} piece${result.unrecognized === 1 ? '' : 's'} of text not recognized as a hand`);
  }
  async function withBusy(label, fn) {
    missed = { cash: 0, unread: 0, reasons: new Map() };
    err.hidden = true;
    pb.el.hidden = false;
    pb.set(null, label);
    try { await fn(); } catch (e) { showProblem(err, e); say(e.message); } finally { pb.el.hidden = true; }
    sayMissed();
    group();
    drawAll();
  }
  async function importPaths(paths) {
    await withBusy('Reading the hands…', async () => {
      for (const path of paths) {
        if (hands.some((x) => x.path === path)) { say(`${splitPath(path).name}: already imported`); continue; }
        add(await run('import_hands', { path, include_text: true }), splitPath(path).name, path);
      }
    });
  }
  async function importBrowserFiles(files) {
    if (!files.length) return;
    const paths = [];
    await withBusy('Sending the files…', async () => {
      for (const f of files) {
        const body = typeof f.arrayBuffer === 'function' ? await f.arrayBuffer() : f;
        paths.push((await fs.upload(f.name, body)).path);
      }
    });
    await importPaths(paths);
  }
  async function importText(text, source) {
    if (!text.trim()) { toast('Paste hand histories first.'); return; }
    await withBusy('Reading the hands…', async () => { add(await run('import_hands', { text, include_text: true }), source, null); });
  }
  async function pickOnServer() {
    const paths = await pickServerFile({ title: 'Hand histories in the theta folder', exts: ['txt', 'xml', 'log'], multiple: true });
    if (paths?.length) await importPaths(paths);
  }
  async function fromTracker() {
    const got = await trackerImportDialog();
    if (!got) return;
    await withBusy('Reading the tracker rows…', async () => {
      if (got.hands) { add({ hands: got.hands }, got.title, null); return; }
      // Rows go in parts: the server takes bodies up to 1 MB.
      const parts = [];
      let part = [];
      let size = 0;
      for (const row of got.rows) {
        const len = JSON.stringify(row).length;
        if (part.length && size + len > CHUNK_CHARS) { parts.push(part); part = []; size = 0; }
        part.push(row);
        size += len;
      }
      if (part.length) parts.push(part);
      for (const some of parts) {
        const r = await run('tracker_import', { tracker: got.tracker, rows: some, time_offset: got.time_offset || 0, include_text: true });
        if (r.log) say(r.log);
        add(r, got.title, null);
      }
    });
  }

  function group() {
    const map = new Map();
    for (const x of hands) {
      const t = x.tournament;
      const key = t?.id ? `${x.site}:${t.id}` : `file:${x.source}`;
      if (!map.has(key)) map.set(key, { key, id: t?.id || `(no tournament) ${x.source}`, site: x.site, buyin: buyinText(t), entrants: 0, first: null, last: null, hands: [], settings: null });
      const g = map.get(key);
      g.hands.push(x);
      g.entrants = Math.max(g.entrants, t?.entrants || 0, x.players.length);
      for (const d of [t?.first_hand, t?.last_hand, x.date].filter(Boolean)) {
        if (!g.first || d < g.first) g.first = d;
        if (!g.last || d > g.last) g.last = d;
      }
    }
    const old = new Map(tournaments.map((t) => [t.key, t.settings]));
    tournaments = [...map.values()];
    for (const t of tournaments) t.settings = old.get(t.key) || null;
    current = tournaments.find((t) => t.key === current?.key) || tournaments[0] || null;
  }

  // ---------- drawing ----------
  function stats(list) {
    let reviewed = 0; let mistakes = 0; let warnings = 0; let lost = 0;
    for (const x of list) {
      const r = reviews.get(x.n);
      if (!r || r.skipped || r.error || r.percent == null) continue;
      reviewed++;
      if (r.verdict === 'mistake') { mistakes++; lost += r.percent; }
      if (r.verdict === 'warning') { warnings++; lost += r.percent; }
    }
    return { reviewed, mistakes, warnings, lost };
  }
  function drawAll() {
    const s = stats(hands);
    summary.textContent = hands.length
      ? `${hands.length} hands in ${tournaments.length} tournament${tournaments.length === 1 ? '' : 's'}.${s.reviewed ? ` Quick analyze: ${s.reviewed} analyzed, ${s.mistakes} mistakes, ${s.warnings} warnings, EQDiff of the flagged plays ${diffText(s.lost)}.` : ' Not analyzed yet.'}`
      : 'No hands yet: drop hand-history files on the left, pick them in the theta folder or paste them.';
    clear(tourBody, tournaments.map((t) => {
      const st = stats(t.hands);
      const tr = h('tr', { class: `im-tour${t === current ? ' on' : ''}`, tabindex: 0, 'aria-selected': String(t === current), title: 'Show this tournament\'s hands' },
        h('td', null, t.id), h('td', null, t.buyin), h('td', { class: 'num' }, t.entrants ? String(t.entrants) : ''),
        h('td', null, (t.first || '').slice(0, 16)), h('td', null, (t.first || '').slice(0, 10) === (t.last || '').slice(0, 10) ? (t.last || '').slice(11, 16) : (t.last || '').slice(0, 16)),
        h('td', { class: 'num' }, String(t.hands.length)),
        h('td', { class: 'num' }, t.settings ? `${st.mistakes} / ${st.warnings}` : ''),
        h('td', { class: 'num' }, t.settings && st.reviewed ? diffText(st.lost) : ''));
      const pick = () => { current = t; scope = 'tournament'; scopeSeg.setValue('tournament'); shown = PAGE; drawAll(); };
      tr.addEventListener('click', pick);
      tr.addEventListener('keydown', (e) => { if (e.key === 'Enter') pick(); });
      return tr;
    }));
    drawHands();
    drawDetail();
  }
  function visible() {
    const base = scope === 'tournament' && current ? current.hands : hands;
    const limit = filter.maxBb === '' ? null : Number(filter.maxBb);
    const list = base.filter((x) => {
      if (filter.pushFold && !x.push_or_fold) return false;
      if (limit != null && Number.isFinite(limit)) { const eff = inBb(x.effective_stack, x); if (eff == null || eff > limit) return false; }
      if (filter.pos && positionOf(x) !== filter.pos) return false;
      const v = reviews.get(x.n)?.verdict;
      if (filter.result === 'analyzed' && !v) return false;
      if (filter.result === 'none' && v) return false;
      if (filter.result === 'flagged' && v !== 'mistake' && v !== 'warning') return false;
      if (['mistake', 'warning', 'good'].includes(filter.result) && v !== filter.result) return false;
      if (filter.text) {
        const hay = `${x.hero_hand || ''} ${heroOf(x)?.cards || ''} ${positionOf(x)} ${actionOf(x)} ${x.tournament?.id || ''} ${x.id || ''} ${x.site || ''} ${x.date || ''}`.toLowerCase();
        if (!filter.text.split(/\s+/).every((w) => hay.includes(w))) return false;
      }
      return true;
    });
    const col = COLS.find((c) => c.id === sort.id) || COLS[1];
    return list.map((x) => [col.value(x), x]).sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0) * sort.dir || a[1].n - b[1].n).map((p) => p[1]);
  }
  function verdictCell(x) {
    const r = reviews.get(x.n);
    if (!r) return h('td', { class: 'num faint' }, '');
    if (r.error) return h('td', { class: 'num im-v-err', title: r.error }, 'error');
    if (r.skipped) return h('td', { class: 'num faint', title: `Not analyzed: ${r.skipped}` }, '–');
    return h('td', { class: `num im-v im-v-${r.verdict}`, title: r.range != null ? `[${r.decision}] ${r.range}` : 'Nothing to decide' }, h('span', { class: 'im-dot', 'aria-hidden': 'true' }), ` ${r.percent != null ? fmt.signed(r.percent, 2) : ''}`, h('span', { class: 'sr-only' }, ` ${r.verdict}`));
  }
  function drawHands() {
    clear(headRow, COLS.map((c) => {
      const on = c.id === sort.id;
      const th = h('th', { class: `sortable${c.num ? ' num' : ''}`, 'aria-sort': on ? (sort.dir > 0 ? 'ascending' : 'descending') : 'none', tabindex: 0 }, c.title);
      const flip = () => { sort = { id: c.id, dir: on ? -sort.dir : (c.num ? -1 : 1) }; drawHands(); };
      th.addEventListener('click', flip);
      th.addEventListener('keydown', (e) => { if (e.key === 'Enter') flip(); });
      return th;
    }));
    const list = visible();
    if (sel != null && !list.some((x) => x.n === sel)) sel = list[0]?.n ?? null;
    if (sel == null) sel = list[0]?.n ?? null;
    clear(handBody, list.slice(0, shown).map((x) => {
      const hero = heroOf(x);
      const tr = h('tr', { class: `im-hand${x.n === sel ? ' on' : ''}`, 'data-n': x.n, 'aria-selected': String(x.n === sel) },
        verdictCell(x),
        h('td', { class: 'small' }, (x.date || '').slice(0, 16)),
        h('td', null, hero?.cards ? cardsText(hero.cards) : x.hero_hand || ''),
        h('td', null, actionOf(x)), h('td', null, positionOf(x)),
        h('td', { class: 'num' }, fmt.num(inBb(x.effective_stack, x), 1)),
        h('td', { class: 'num' }, String(x.players.length)), h('td', { class: 'num' }, blindsIn(x)),
        h('td', { class: 'small' }, x.tournament?.id || ''));
      tr.addEventListener('click', () => { sel = x.n; drawHands(); drawDetail(); });
      tr.addEventListener('dblclick', () => openHand(x));
      return tr;
    }));
    count.textContent = `${list.length} of ${hands.length} hands${list.length > shown ? `, the first ${shown} shown` : ''}`;
    more.hidden = list.length <= shown;
  }
  handWrap.addEventListener('keydown', (e) => {
    const list = visible().slice(0, shown);
    const i = list.findIndex((x) => x.n === sel);
    let j = null;
    if (e.key === 'ArrowDown') j = Math.min(list.length - 1, i + 1);
    else if (e.key === 'ArrowUp') j = Math.max(0, i - 1);
    else if (e.key === 'Home') j = 0;
    else if (e.key === 'End') j = list.length - 1;
    else if (e.key === 'Enter') { openHand(); e.preventDefault(); e.stopPropagation(); return; }
    else if (e.key === 'h' && !e.metaKey && !e.ctrlKey) { showHistory(); e.preventDefault(); e.stopPropagation(); return; }
    if (j == null || !list[j]) return;
    sel = list[j].n;
    drawHands();
    drawDetail();
    handBody.querySelector('tr.on')?.scrollIntoView?.({ block: 'nearest' });
    e.preventDefault();
    e.stopPropagation();
  });

  const selected = () => hands.find((x) => x.n === sel) || null;
  let detailSeq = 0;
  async function drawDetail() {
    const x = selected();
    const mine = ++detailSeq;
    if (!x) { clear(sideBody, h('p', { class: 'small muted' }, 'Pick a hand to see its players, actions and, after Quick analyze, its verdict and Nash range.')); return; }
    const names = seatLabels(x.players.length);
    const r = reviews.get(x.n);
    const facts = h('div', { class: 'sec' });
    const grid = h('div', { class: 'sec' });
    clear(sideBody,
      h('div', { class: 'sec' },
        h('div', { class: 'sec-t' }, `Hand ${x.id ?? x.name ?? ''}`),
        h('p', { class: 'small muted' }, `${x.site || ''}, ${x.date || 'no date'}, level ${blindsIn(x)}, ${x.players.length} players${x.board?.length ? `, board ${x.board.join(' ')}` : ''}.`),
        h('div', { class: 'row' }, button('Open in Preflop', () => openHand(x), { kind: 'sm primary' }), button('Show history', () => showHistory(x), { kind: 'sm', disabled: !x.text }))),
      // The Nash grid and the verdict come first, the players after: the grid shows whole without a scroll.
      grid, facts,
      h('div', { class: 'sec' }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Seat'), h('th', null, 'Player'), h('th', { class: 'num' }, 'Stack'), h('th', { class: 'num' }, 'BB'), h('th', null, 'Preflop'))),
        h('tbody', null, x.players.map((p, i) => {
          const did = (x.actions || []).filter((a) => a.street === 0 && a.player === i).map((a) => `${a.action}${a.amount != null ? ` ${plain(a.amount)}` : ''}${a.all_in ? ' (all-in)' : ''}`).join(', ');
          return h('tr', { class: i === x.hero ? 'im-hero' : null }, h('td', null, names[i] || ''), h('td', null, p.name, i === x.hero ? ' (hero) ' : ' ', p.cards ? cardsText(p.cards) : null),
            h('td', { class: 'num' }, plain(p.stack)), h('td', { class: 'num' }, x.big_blind > 0 ? fmt.num(p.stack / x.big_blind, 1) : ''), h('td', { class: 'small' }, did));
        })))));
    if (!r) { facts.append(h('p', { class: 'small muted' }, 'Run Quick analyze for this tournament to grade the hero\'s decision.')); return; }
    if (r.error) { facts.append(h('p', { class: 'err' }, `This hand could not be analyzed: ${r.error}`)); return; }
    if (r.skipped) { facts.append(h('p', { class: 'small muted' }, `Not analyzed: ${r.skipped}`)); return; }
    const unit = r.table ? 'in percent of the prizes in play (table equity)' : 'in percent of the total regular prizes';
    facts.append(h('div', { class: 'sec-t' }, 'Quick analyze'), h('dl', { class: 'kv im-facts' },
      h('dt', null, 'Decision'), h('dd', null, `${r.decision} with ${r.hero_hand}; in the pot: ${(r.seats || []).map((s) => names[s] ?? s).join(', ')}`),
      h('dt', null, 'Hero played'), h('dd', null, r.played ? r.decision : 'fold'),
      h('dt', null, 'Nash range'), h('dd', null, r.range != null ? `${r.range || 'no hands'}${r.in_range != null ? ` (${r.hero_hand} ${r.in_range ? 'in' : 'not in'} it)` : ''}` : 'nothing to decide'),
      h('dt', null, 'EQDiff'), h('dd', null, r.percent != null ? `${diffText(r.percent)} ${unit}` : ''),
      h('dt', null, 'Verdict'), h('dd', { class: `im-v im-v-${r.verdict}` }, r.verdict)));
    if (r.range == null || !x.text) return;
    grid.append(h('p', { class: 'small muted' }, 'Reading the decision in detail…'));
    try {
      const s = tournaments.find((t) => t.hands.includes(x))?.settings || qaSettings();
      const full = x.full || (await run('review_hands', { text: x.text, ...reviewArgs(s, r.table), full: true }).catch(() => null))?.hands?.[0];
      if (mine !== detailSeq) return;
      if (!full?.range_by_class) { clear(grid, h('p', { class: 'small muted' }, 'The per-hand values of this decision are not available (the hand cannot be read on its own).')); return; }
      x.full = full;
      const heroK = CLASS_INDEX.get(r.hero_hand);
      const deco = decorate([{ kind: 'allin', label: r.decision[0].toUpperCase() + r.decision.slice(1) }, { kind: 'fold', label: 'Fold' }]);
      const scale = r.scale ?? 1;
      const cells = Array.from({ length: 169 }, (_, k) => {
        const f = full.range_by_class[k] ?? 0;
        const gain = (full.ev_by_class?.[k] ?? 0) * scale;
        return { w: 1, s: [f, 1 - f], aev: [gain, 0], ev: f * gain };
      });
      const rv = createRangeViewer({ title: `Nash ${r.decision} range`, compact: false });
      rv.set({ actions: deco, cells, unit: '%' });
      clear(grid, h('div', { class: 'sec-t' }, `Nash ${r.decision} range, ${r.hero_hand} pinned`), rv.el, rv.detailEl,
        h('p', { class: 'small faint' }, `EV is what a ${r.decision} gains over a fold with each hand, ${unit}.`));
      if (heroK != null) rv.select(heroK);
    } catch (e) { if (mine === detailSeq) clear(grid, problemEl(e, { small: true })); }
  }

  // ---------- one hand ----------
  function openHand(x = selected()) {
    if (!x) { toast('Pick a hand first.'); return; }
    if (!x.nash) { toast(x?.not_solvable ? `This hand cannot be solved: ${x.not_solvable}.` : 'This hand has no stacks and blinds to set up.', 'error'); return; }
    const s = tournaments.find((t) => t.hands.includes(x))?.settings;
    handoff.spot = spotHandoff(x, s ? { payouts: s.payouts, bounty: s.bounty || 0 } : {});
    toast(`Hand ${x.id ?? ''}: its stacks and blinds are in the Preflop spot form, ${s ? `with the prizes of the analysis (${listText(s.payouts)})` : 'in chip EV: a hand history does not say the prizes'}`);
    location.hash = '#/preflop';
  }
  function showHistory(x = selected()) {
    if (!x) { toast('Pick a hand first.'); return; }
    if (!x.text) { toast('The text of this hand was not kept by the import.'); return; }
    const pre = h('pre', { class: 'mono im-history', tabindex: 0 }, x.text);
    dialog({ title: `History of hand ${x.id ?? x.name ?? ''}`, width: 760, body: [pre, h('div', { class: 'row' }, button('Copy', () => copyText(x.text, 'History copied'), { kind: 'sm', ico: 'copy' }))] });
  }

  // ---------- quick analyze ----------
  const qaSettings = () => ({ ...QA_DEFAULTS, ...store.get('import.qa', {}), payouts: prizesIn(store.get('import.qa', {}).payoutsText ?? QA_DEFAULTS.payouts) });
  async function qaDialog() {
    const saved = { ...QA_DEFAULTS, payoutsText: QA_DEFAULTS.payouts, ...store.get('import.qa', {}) };
    let sc = current && tournaments.length > 1 ? 'one' : 'all';
    const scopeSeg2 = segmented([...(current ? [['one', `Tournament ${current.id} (${current.hands.length} hands)`]] : []), ['all', `All ${tournaments.length} tournaments (${hands.length} hands), the same prizes`]], sc, (v) => { sc = v; }, { label: 'Analyze' });
    const prizes = listField(h('textarea', { class: 'mono', rows: 3, spellcheck: 'false', 'aria-label': 'Prizes, first place first' }, saved.payoutsText));
    const label = h('small', { class: 'fld-h' });
    const bounty = num(saved.bounty || '', { min: 0, label: 'Knockout bounty per player' });
    const warning = num(saved.warning, { label: 'EQDiff% warning' });
    const mistake = num(saved.mistake, { label: 'EQDiff% mistake' });
    const maxBb = num(saved.maxBb, { min: 1, label: 'Max effective BB' });
    const strict = h('input', { type: 'checkbox', checked: saved.strict });
    const errEl = h('p', { class: 'err', hidden: true, role: 'alert' });
    const describe = () => {
      let list;
      let knockout;
      try { list = prizesIn(prizes.value, 'Prizes'); knockout = Number(bounty.value) > 0; } catch (e) { label.textContent = e.message; return; }
      label.textContent = list.length ? `${list.length} places paid, ${plain(list.reduce((a, b) => a + b, 0))} in prizes${knockout ? ', KO' : ''}` : 'Enter the prizes.';
    };
    prizes.addEventListener('input', describe);
    bounty.addEventListener('input', describe);
    describe();
    const body = [
      h('p', { class: 'small muted' }, 'Reviews the hero\'s push, call and overcall decisions against the Nash ranges of a push-or-fold game with ICM. The prizes belong to a tournament: analyze one at a time, or all with the same prizes.'),
      field('Analyze', scopeSeg2),
      h('label', { class: 'fld' }, h('span', { class: 'fld-l' }, 'ICM prizes, first place first'), prizes, label),
      field('Knockout bounty per player', bounty, 'In the prizes\' unit; empty or 0 for none (PKO is not supported here).'),
      h('div', { class: 'grid3' }, field('EQDiff% warning', warning, 'A play below this is a warning'), field('EQDiff% mistake', mistake, 'Below this, a mistake'), field('Max. effective BB', maxBb)),
      h('label', { class: 'chk' }, strict, ' Strict all-in filter (leave out hands whose action is not push or fold)'),
      h('p', { class: 'small faint' }, `EQDiff in ${settings.get('equityDisplay') === 'prizes' ? 'percent of the total regular prizes' : 'percent of the prizes in play (table equity)'} (Settings: Regular prizes % for the other).`),
      errEl,
    ];
    for (;;) {
      const ok = await dialog({ title: 'Quick analyze', body, width: 560, buttons: [['Cancel', null], ['Analyze', true, 'primary']] });
      if (!ok) return null;
      let payouts = [];
      let problem = null;
      try { payouts = prizesIn(prizes.value, 'Prizes'); } catch (e) { problem = e.message; }
      const v = { scope: sc, payouts, bounty: Number(bounty.value) || 0, warning: Number(warning.value), mistake: Number(mistake.value), maxBb: Number(maxBb.value), strict: strict.checked };
      if (problem) { /* said below */ } else if (!payouts.length) problem = 'Enter the ICM prizes, first place first.';
      else if (![v.warning, v.mistake, v.maxBb].every(Number.isFinite) || v.maxBb <= 0) problem = 'EQDiff% warning, EQDiff% mistake and max. effective BB must be numbers.';
      else if (v.mistake > v.warning) problem = 'EQDiff% mistake must not be above EQDiff% warning.';
      if (!problem) { store.set('import.qa', { payoutsText: prizes.value, bounty: v.bounty, warning: v.warning, mistake: v.mistake, maxBb: v.maxBb, strict: v.strict }); return v; }
      errEl.textContent = problem;
      errEl.hidden = false;
    }
  }
  async function quickAnalyze() {
    if (busy) return;
    if (!hands.length) { toast('Import hands first.', 'error'); return; }
    const s = await qaDialog();
    if (!s) return;
    const normalize = settings.get('equityDisplay') !== 'prizes';
    const targets = s.scope === 'one' && current ? [current] : tournaments;
    const inScope = new Set(targets.flatMap((t) => t.hands.map((x) => x.n)));
    const args = reviewArgs(s, normalize);
    const scale = normalize ? 100 : 100 / (s.payouts.reduce((a, b) => a + b, 0) || 1);
    // Files are reviewed whole (a hand of a file is not always readable alone); pasted and tracker hands as text, in parts.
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
    for (const x of loose) { if (size + x.text.length > CHUNK_CHARS) flush(); part.push(x); size += x.text.length; }
    flush();
    if (!jobs.length) { toast('These hands have no text to analyze.', 'error'); return; }
    const state = { cancelled: false, done: 0 };
    busy = state;
    err.hidden = true;
    pb.el.hidden = false;
    const failures = [];
    let processed = 0;
    const t0 = Date.now();
    for (const job of jobs) {
      if (state.cancelled) break;
      pb.set(state.done / jobs.length, `Quick analyze: ${state.done} of ${jobs.length} parts`);
      try {
        const rows = (await run('review_hands', job.args)).hands || [];
        const aligned = rows.length === job.list.length && rows.every((r, i) => r.id == null || job.list[i].id == null || r.id === job.list[i].id);
        const byId = aligned ? null : new Map(rows.filter((r) => r.id != null).map((r) => [r.id, r]));
        job.list.forEach((x, i) => {
          const r = aligned ? rows[i] : byId.get(x.id);
          if (r && inScope.has(x.n)) { reviews.set(x.n, { ...r, scale, table: normalize, percent: r.eq_diff != null ? r.eq_diff * scale : null }); x.full = null; processed++; }
        });
      } catch (e) { failures.push(`${job.label}: ${e.message}`); }
      state.done++;
    }
    for (const t of targets) t.settings = s;
    busy = null;
    pb.el.hidden = true;
    const st = stats(hands.filter((x) => inScope.has(x.n)));
    const line = `Quick analyze: ${processed} hands in ${fmt.num((Date.now() - t0) / 1000, 1)} s, ${st.reviewed} analyzed, ${st.mistakes} mistakes, ${st.warnings} warnings`;
    say(line);
    for (const f of failures) say(`  failed: ${f}`);
    toast(line);
    if (failures.length) { err.textContent = `Quick analyze failed for ${failures.join('; ')}`; err.hidden = false; }
    drawAll();
  }

  function onKey(e) {
    if (e.altKey && (e.key === 'a' || e.key === 'å' || e.code === 'KeyA')) { quickAnalyze(); return true; }
    if (e.altKey && (e.key === 'o' || e.key === 'ø' || e.code === 'KeyO')) { openHand(); return true; }
    return false;
  }

  drawAll();
  // A hand history picked on the Files page.
  const pending = store.get('app.pendingImport', null);
  if (Array.isArray(pending) && pending.length) { store.set('app.pendingImport', null); importPaths(pending); }
  return { el, onKey, dispose: () => { if (busy) busy.cancelled = true; } };
}
