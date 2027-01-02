// theta app: the flop report (operation postflop_report, as a job). The spot of the postflop form
// (pot, stack, ranges, model, rake) is solved on a set of flops with a small tree and low accuracy;
// the table gives OOP's first action and IP's reply to a check on each flop, and the averages
// overall and by texture (high card, paired, suits, connected), weighted by how many flops each
// stands for. Estimate first, then Run (progress per flop, the table fills as flops finish);
// reports are cached by the server; Export CSV; click a flop to put it on the board.
//
// After GTOpen's reports (github.com/MatthewPDingle/GTOpen, Apache-2.0; theta's own code): "In
// short" on top of an open report (the server's in_short, from the report's numbers); "Takes
// about / roughly" from the pace of earlier reports (report_queue estimate); one report runs at a
// time and Run reads "Add to queue" while one runs (report_queue on the server: the queue
// outlives this dialog and a restart); Standard report sizes (the shared report bet menu). Tree: GTO Wizard's
// library flop menu (sizes "gtow", the default), the standard sizes, or the Setup form's.
//
//   openReport({ spot, onPick(flop), pos, onUnit })    pos { oop, ip } the positions, if known; onUnit() when the switch bb / Chips was used
//   reportUnit()                               'bb' (the default for every game, the owner 2026-12-26) or 'chips': how reports show amounts. The spot and
//                                                 every answer are in the game's own chips
//   reportPrefs(), reportArgs(spot, pref, flops)   the saved report settings and a report's arguments from them
//                                                 (the Sims report page, simsreport.js, runs its reports with them)

import { qualityNote } from './qualitynote.js';
import { SOLVER } from './defaults.js';
import { decorate } from './actions.js';
import { h, clear, fmt, field, num, select, segmented, icon, ICONS, progressBar, runJob, store, toast, problemEl } from './ui.js';
import { argumentsOf } from './refusals.js';
import { about, problemOf, skippedText, weakerBeside, weakerSide } from './problem.js';
import { above, ruleWords } from './stoprule.js';
import { run as call } from './api.js';
import { advancedSection } from './advanced.js';
import { isChanged } from './advancedmodel.js';
import { REPORT_GROUPS, addBestSize, addReport, forPositions, lossText, notInBestSize, reportSettings } from './reportsettings.js';
import { openPatterns } from './patterns.js';
import { compareReports } from './simsreportmodel.js';
import { endReport, queueRows, readQueue } from './reportqueue.js';
import { unitOf } from './answerunit.js';
import { unitSwitch } from './amountswitch.js';
import { REASONS, COSTS, partWords } from './whymodel.js';
import { isPaused } from './paused.js';

/** Finished reports of this page visit, for Compare (newest first). */
const DONE = [];

export const reportUnit = () => (store.get('report.unit', 'bb') === 'chips' ? 'chips' : 'bb');
export const setReportUnit = (unit) => store.set('report.unit', unit);

/** The saved report settings (flop set, the tree's bet menu, accuracy, iteration cap, WHY). */
export function reportPrefs(pos) {
  const pref = store.get('report.settings', { flops: 'quick', sizes: 'gtow', accuracy: SOLVER.reportAccuracy });
  // The iteration cap: 0 = auto (each flop solves until its first decisions settle; the server's safety cap). A new key, so
  // the old saved 300 does not carry over.
  if (pref.cap == null) pref.cap = 0;
  pref.more ??= {};
  // The tree's bet menu: 'gtow' (GTO Wizard's library flop menu, the default since 2026-12-19), 'standard' or 'spot'
  // (the Setup form's sizes). A new key: the old Standard checkbox does not carry over.
  if (!['gtow', 'standard', 'spot'].includes(pref.sizes)) pref.sizes = 'gtow';
  return forPositions(pref, pos);
}

/** What the queue answers to a report added, and what of its file could not be read (the reports that waited there are gone from it). */
export function sayAdded(r) {
  toast(r.ahead ? `Added to the queue (${r.ahead} ahead)` : 'Report started');
  for (const w of r.warnings || []) toast(w, 'error');
}
/** Flops of the set "quick", one per texture. */
const QUICK_FLOPS = 13;
/** The bet menu of a report in words: its own, or the one of the Setup form. */
export const menuName = (sizes) => ({ gtow: 'GTO Wizard sizes', standard: 'standard sizes' }[sizes] ?? 'the sizes of your spot');
/** A report's name in the queue (the server's own, in the page's unit). */
export function labelOf(args) {
  const flops = Array.isArray(args.flops) ? args.flops.length : Number(/\d+$/.exec(args.flops)?.[0] ?? QUICK_FLOPS);
  return `${amountsText(args.spot)}, ${flops.toLocaleString('en-US')} flops, ${menuName(args.sizes)}`;
}

/** postflop_report's arguments for a spot and the settings; the settle check stays on (the report default). */
export function reportArgs(spot, pref, flops = pref.flops) {
  const s = { ...spot, accuracy: Number(pref.accuracy) || SOLVER.reportAccuracy };
  delete s.max_iterations;
  delete s.time_limit;
  if (Math.round(pref.cap) > 0) s.max_iterations = Math.round(pref.cap);
  delete s.threads;
  delete s.settle;
  return addReport({ spot: s, flops, ...(pref.sizes !== 'spot' ? { sizes: pref.sizes } : {}), ...(pref.why ? { why: true } : {}) }, pref.more, pref.sizes);
}

/** "pot 5.5 bb, stack 97.5 bb": a spot's amounts in the page's unit. */
function amountsText(spot) {
  const { suffix, per } = unitOf(spot, reportUnit());
  return `pot ${fmt.bb(spot?.pot / per)} ${suffix.trim()}, stack ${fmt.bb(spot?.stack / per)} ${suffix.trim()}`;
}

export function openReport({ spot, onPick, pos = {}, onUnit = () => {} }) {
  const pref = reportPrefs(pos);
  const d = h('dialog', { class: 'dlg', style: { width: 'min(1080px, calc(100vw - 32px))' } });
  const bodyEl = h('div', { class: 'dlg-body rp' });
  let job = null;
  let poll = null;
  // The reports this page queued (report_queue ids), shown when they finish.
  const watching = new Set(store.get('report.watching', []));
  let shownId = null;
  let busy = false;
  let shown = null; // the running report that Stop stands beside
  let doneOpen = false;
  const lostEl = h('div', null);
  const close = () => { job?.cancel(); clearInterval(poll); d.close(); d.remove(); };
  d.append(h('header', null, h('h2', null, 'Flop report'), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))), bodyEl);
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();

  const flopsSel = select([['quick', 'Quick: 13 flops, one per texture'], ['flops44', '44 flops standing for all 22100'], ['subset47', '47 flops (a subset of the 1755)'], ['subset95', '95 flops'], ['subset184', '184 flops'], ['flops1755', 'All 1755 distinct flops (long)']], pref.flops, (v) => { pref.flops = v; saveP(); });
  const treeSel = select([['gtow', 'GTO Wizard sizes'], ['standard', 'Standard report sizes'], ['spot', 'Setup form sizes']], pref.sizes, (v) => { pref.sizes = v; saveP(); adv?.refresh(); });
  treeSel.title = 'GTO Wizard sizes: OOP b33 / all-in; IP after a check b20 / b33 / b55 / b83 / b125 / all-in; raises 33 / 55 % / all-in; turn and river b75 / all-in. Standard: flop b33 / b75, turn and river b75, no raises. Setup form: the sizes of the Setup form.';
  const accIn = num(pref.accuracy, { label: 'Accuracy', min: 0.1, step: 0.5, onInput: (v) => { pref.accuracy = v; saveP(); } });
  const itIn = num(pref.cap, { min: 0, step: 100, onInput: (v) => { pref.cap = v; saveP(); } });
  const estEl = h('p', { class: 'small muted' });
  const pb = progressBar();
  pb.el.hidden = true;
  const results = h('div', { class: 'rp-results' });
  const runBtn = h('button', { type: 'button', class: 'btn primary' }, 'Run report');
  const stopBtn = h('button', { type: 'button', class: 'btn', hidden: true, title: 'Stop the running report only; the next one in the queue then starts' }, 'STOP');
  const queueEl = h('div', { class: 'rp-queue small' });
  const takesEl = h('span', { class: 'small muted' });
  const newEl = h('span');
  const sayNew = () => { newEl.textContent = `New report: ${amountsText(spot)} (the Setup spot). `; };
  sayNew();
  let drawBest = null; // Best size on screen, drawn again in the other unit
  let last = null; // the report on screen
  const estBtn = h('button', { type: 'button', class: 'btn' }, 'Estimate time');
  const whyBox = h('input', { type: 'checkbox', checked: !!pref.why });
  whyBox.addEventListener('change', () => { pref.why = whyBox.checked; saveP(); });
  const sizeBtn = h('button', { type: 'button', class: 'btn', 'data-starts': true, title: 'Solve every flop once per candidate size of OOP\'s first bet (25, 33, 50, 75, 125%): the best size per flop and the sizes the solves cannot separate' }, 'Best size…');
  sizeBtn.addEventListener('click', () => bestSize());
  const patBtn = h('button', { type: 'button', class: 'btn', title: 'Where each player bets most and least, by kind of flop, then by turn and river card' }, 'Patterns…');
  patBtn.addEventListener('click', () => { try { openPatterns({ args: args(), pos }); } catch (e) { toast(e, 'error'); } });
  // The Advanced section (reportsettings.js): what differs from the defaults is in `pref.more`, so the Sims report page has it too.
  let adv = null;
  const advBox = h('div');
  const drawAdv = (models) => {
    const list = reportSettings({ models, pos });
    adv = advancedSection({ id: 'report', settings: list, groups: REPORT_GROUPS, form: () => ({ ...pref.more, sizes: pref.sizes }), onChange: (k, v) => { pref.more[k] = v; if (!isChanged(list.find((s) => s.key === k), pref.more)) delete pref.more[k]; saveP(); } });
    clear(advBox, adv.el);
  };
  drawAdv(pref.more.villain ? [{ name: pref.more.villain }] : []);
  if (!isPaused('playerModels')) call('model_list', {}).then((r) => drawAdv(r.models || []), () => {});
  let groupBy = store.get('report.groupBy', 'texture');
  let compareWith = null;
  runBtn.addEventListener('click', () => start());
  estBtn.addEventListener('click', () => estimate());
  function saveP() { store.set('report.settings', pref); takes(); }

  const args = () => argumentsOf(d, () => reportArgs(spot, pref));

  // "Takes about" (the pace of the newest report of this spot) or "Takes roughly" (any spot); nothing before the first report.
  let takesSeq = 0;
  async function takes() {
    const seq = ++takesSeq;
    try {
      const e = await call('report_queue', { action: 'estimate', args: args() });
      if (seq === takesSeq) takesEl.textContent = e.text ? `${e.text}${e.kind === 'roughly' ? ' (from another spot: a rough guide)' : ''}` : '';
    } catch { if (seq === takesSeq) takesEl.textContent = ''; }
  }

  clear(bodyEl,
    h('div', { class: 'row', style: { alignItems: 'center', gap: '12px' } }, h('p', { class: 'small muted' }, 'The ranges, blinds and model of the postflop form. Each flop is solved in turn with all threads; one tree in memory at a time.'), unitSwitch(reportUnit(), (u) => { setReportUnit(u); sayNew(); if (drawBest) drawBest(); else if (last) drawResults(last); onUnit(); })),
    h('div', { class: 'grid4 rp-form' }, field('Flops', flopsSel), field('Tree', treeSel), field('Accuracy (% pot)', accIn), field('Max iterations (0 auto)', itIn)),
    h('label', { class: 'chk small', title: 'On every flop, also split why each kind of hand bets (value, bluff, denial, draw) at OOP\'s first decision and IP\'s after a check; adds a split per flop' }, whyBox, ' Explain the bets (WHY)'),
    advBox,
    h('p', { class: 'small muted' }, newEl, takesEl),
    h('div', { class: 'row', style: { alignItems: 'center' } }, estBtn, runBtn, sizeBtn, patBtn, stopBtn, estEl),
    pb.el, lostEl, queueEl, results);
  takes();
  watchQueue();

  async function estimate() {
    estEl.textContent = 'Building the first flop\'s tree and timing a few iterations…';
    try {
      const r = await runJob('postflop_report', { ...args(), estimate_only: true }).promise;
      estEl.textContent = r.cached ? 'This report is in the cache: Run shows it at once.' : `${r.flops} flops, about ${fmt.time(r.per_flop_seconds)} each, ${fmt.time(r.total_seconds)} in all, ${fmt.num((r.memory_bytes || 0) / 1e6, 0)} MB per tree${r.fits_in_memory === false ? ', does NOT fit in memory' : ''}`;
    } catch (e) { clear(estEl, problemEl(e)); }
  }

  // ---------- the queue (report_queue on the server) ----------
  const saveWatch = () => store.set('report.watching', [...watching].slice(-20));
  async function start() {
    if (job) return;
    try {
      const a = args();
      const r = await call('report_queue', { action: 'add', args: a, label: labelOf(a) });
      watching.add(r.id); saveWatch();
      sayAdded(r);
      refresh();
    } catch (e) { toast(e, 'error'); }
  }
  function watchQueue() { refresh(); poll = setInterval(refresh, 1000); }
  async function refresh() {
    if (busy) return;
    busy = true;
    try {
      const q = await readQueue();
      clear(lostEl);
      const running = q.running;
      shown = running?.id ?? null;
      runBtn.textContent = running ? 'Add to queue' : 'Run report';
      if (!job) { stopBtn.hidden = !running; pb.el.hidden = !running; }
      if (running && !job) {
        const p = running.progress || {};
        pb.set(p.fraction ?? null, `${running.stopping ? 'Stopping… ' : ''}${running.label}: ${p.status || 'starting'}${p.elapsed_s != null ? `, ${fmt.time(p.elapsed_s)}` : ''}${Number.isFinite(p.remaining_s) ? `, ~${fmt.time(p.remaining_s)} left` : ''}`);
        if (watching.has(running.id) && shownId == null) {
          const st = await call('report_queue', { action: 'result', id: running.id });
          if (st.progress?.partial?.length) drawResults({ flops: st.progress.partial, partial: true, skipped_flops: st.progress.skipped_flops });
        }
      }
      clear(queueEl, queueRows({ ...q, running: null }, { changed: refresh, open: async (id) => drawResults(await call('report_queue', { action: 'result', id })), opened: doneOpen, onToggle: (x) => { doneOpen = x; } }));
      // A report of this page finished: show it (the newest), keep it for Compare.
      for (const dn of [...(q.done || [])].reverse()) { // oldest first: the newest is drawn last
        if (!watching.has(dn.id)) continue;
        watching.delete(dn.id); saveWatch();
        if (!dn.ok) { toast(about('Report', problemOf(dn)), 'error'); continue; }
        const r = await call('report_queue', { action: 'result', id: dn.id });
        if (!r.cancelled) { DONE.unshift({ at: new Date().toLocaleTimeString(), report: r }); DONE.length = Math.min(DONE.length, 8); }
        shownId = dn.id;
        drawResults(r);
        hooks.onReport?.(r, args());
        toast(r.cancelled ? 'Stopped: the flops done so far' : r.cached ? 'From the cache' : `Report done in ${fmt.time(r.seconds)}`);
        takes();
        shownId = null;
      }
    } catch (e) { clear(lostEl, problemEl(e, { small: true })); } finally { busy = false; } // (Asked again next second.)
  }
  stopBtn.addEventListener('click', async () => {
    if (job) { job.cancel(); return; } // Best size runs as a job of its own.
    try { if (shown) await endReport(shown); refresh(); } catch (e) { toast(e, 'error'); }
  });

  async function bestSize() {
    if (job) return;
    let best;
    try { const a = args(); best = addBestSize({ spot: a.spot, flops: a.flops, ...(a.sizes ? { size_menu: a.sizes } : {}) }, pref.more, pref.sizes); } catch (e) { toast(e, 'error'); return; }
    runBtn.disabled = true; estBtn.disabled = true; sizeBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(0, 'Best size: starting…');
    job = runJob('postflop_best_size', best, (p) => pb.set(p.fraction ?? null, p.status || ''));
    try {
      const r = await job.promise;
      const sizes = r.sizes || [];
      drawBest = () => {
        const { suffix, per } = (best.spot.equity?.model ?? 'chip_ev') === 'chip_ev' ? unitOf(best.spot, reportUnit()) : { suffix: '', per: 1 };
        clear(results,
        h('h3', { class: 'sec-t' }, `Best size of ${String(r.player).toUpperCase()}'s first flop bet`),
        h('div', { class: 'row', style: { gap: '16px', flexWrap: 'wrap' } },
          h('dl', { class: 'kv' }, (r.best_mix || []).flatMap((m) => [h('dt', null, `${m.size}% best on`), h('dd', null, fmt.pct1(m.share))])),
          h('dl', { class: 'kv' }, (r.one_size || []).flatMap((m) => [h('dt', null, `Always ${m.size}% loses`), h('dd', null, lossText(fmt.num(m.ev_loss / per, 3), best.spot, suffix.trim()))]))),
        h('p', { class: 'small muted' }, `${r.unseparable} of ${r.flops?.length} flops: two or more sizes within the solves' combined exploitability (marked ≈): the solves cannot separate them. Each size: its EV against the best one${suffix ? `, in ${suffix.trim()}` : ', in prize money'}.${notInBestSize(pref.more)}`),
        h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
          h('thead', null, h('tr', null, h('th', null, 'Flop'), h('th', { class: 'num' }, 'Best'), sizes.map((sz) => h('th', { class: 'num' }, `${sz}%`)))),
          h('tbody', null, (r.flops || []).map((x) => h('tr', null, h('td', { class: 'mono' }, x.flop), h('td', { class: 'num' }, `${x.best}%`),
            sizes.map((sz) => { const e = x.sizes.find((y) => y.size === sz); const tie = x.tie.includes(sz); return h('td', { class: `num${sz === x.best ? ' rp-best' : ''}`, title: e ? `EV ${fmt.num(e.ev / per, 3)}${suffix} (±${fmt.num(e.exploitability / per, 3)})` : '' }, e ? `${tie && sz !== x.best ? '≈ ' : ''}${fmt.signed((e.ev - x.best_ev) / per, 2)}` : '–'); })))))));
      };
      drawBest();
    } catch (e) { toast(e, 'error'); } finally {
      job = null; runBtn.disabled = false; estBtn.disabled = false; sizeBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
    }
  }

  let sortKey = null;
  let sortDir = -1;
  function drawResults(r) {
    last = r;
    drawBest = null;
    const rows = r.flops || [];
    // Action columns from the rows (the same sizes on every flop).
    const keysOf = (get) => { const out = []; for (const x of rows) for (const a of get(x) || []) if (!out.some((o) => o.key === a.key)) out.push({ key: a.key, label: a.label }); return out; };
    const oopKeys = keysOf((x) => x.oop.actions);
    const ipKeys = keysOf((x) => x.ip.actions_after_check);
    const deco = (keys) => decorate(keys.map((k) => ({ ...k, kind: k.key === 'allin' ? 'allin' : k.key.startsWith('bet') ? 'bet' : k.key.startsWith('raise') ? 'raise' : k.key, size: Number(k.key.split(' ')[1]) || 1e9 })));
    const dOop = deco(oopKeys);
    const dIp = deco(ipKeys);
    const freq = (list, key) => list?.find((a) => a.key === key)?.frequency ?? 0;
    const bar = (list, dd) => h('span', { class: 'st-strat', title: dd.map((a) => `${a.label} ${fmt.pct(freq(list, a.key))}`).join('\n') }, dd.map((a) => h('span', { style: { width: `${freq(list, a.key) * 100}%`, background: a.color } })));
    const legend = (dd, who) => h('div', { class: 'rp-legend small' }, h('b', null, who), dd.map((a) => h('span', null, h('span', { class: 'sw', style: { background: a.color } }), a.label)));

    // Summary by texture (from the server's aggregate, or computed from the partial rows).
    const agg = r.partial ? null : r;
    const groupRows = [];
    if (agg?.overall) groupRows.push(['All flops', agg.overall]);
    const cap = (x) => x.charAt(0).toUpperCase() + x.slice(1);
    if (groupBy === 'class') {
      // By hand class: each class's share of the range and its actions, over the flops.
      const lo = agg?.by_class?.oop || [];
      const li = agg?.by_class?.ip_after_check || [];
      for (const c of lo) {
        const ic = li.find((x) => x.group === c.group);
        groupRows.push([c.group, { flops: agg.overall?.flops, weight: (agg.overall?.weight || 1) * c.share, oop_equity: null, oop: c.actions, ip_after_check: ic?.actions }]);
      }
    } else for (const g of agg?.groups || []) groupRows.push([g.by === 'high' ? (g.value === '9 or lower' ? 'Low (9 or lower)' : `${g.value}-high`) : g.by === 'connected' ? `Unpaired, ${g.value}` : cap(g.value), g.summary]);
    const asList = (vals, keys) => keys.map((k, i) => ({ key: k.key, frequency: vals?.[i] ?? 0 }));
    const sumTable = agg ? h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, h('th', null, groupBy === 'class' ? 'Hand class' : 'Texture'), h('th', { class: 'num' }, 'Flops'), h('th', { class: 'num' }, groupBy === 'class' ? 'Share' : 'Weight'), h('th', { class: 'num' }, 'OOP eq'), h('th', null, 'OOP first action'), dOop.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))), h('th', null, 'IP after check'), dIp.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))))),
      h('tbody', null, groupRows.map(([name, s]) => {
        const lo = asList(s.oop, agg.oop_actions); const li = asList(s.ip_after_check, agg.ip_actions);
        return h('tr', null, h('td', null, name), h('td', { class: 'num' }, s.flops), h('td', { class: 'num' }, fmt.pct(s.weight / (agg.overall?.weight || 1))), h('td', { class: 'num' }, fmt.pct1(s.oop_equity)),
          h('td', { class: 'rp-barcell' }, bar(lo, dOop)), dOop.map((a) => h('td', { class: 'num' }, fmt.pct(freq(lo, a.key)))),
          h('td', { class: 'rp-barcell' }, bar(li, dIp)), dIp.map((a) => h('td', { class: 'num' }, fmt.pct(freq(li, a.key)))));
      }))) : null;

    const val = (x) => {
      if (!sortKey) return 0;
      if (sortKey === 'flop') return x.flop;
      if (sortKey === 'w') return x.weight;
      if (sortKey === 'eq') return x.oop.equity ?? 0;
      if (sortKey === 'eqr') return x.oop.eqr ?? 0;
      if (sortKey === 'ieqr') return x.ip.eqr ?? 0;
      if (sortKey.startsWith('o:')) return freq(x.oop.actions, sortKey.slice(2));
      return freq(x.ip.actions_after_check, sortKey.slice(2));
    };
    const sorted = sortKey ? [...rows].sort((a, b) => (sortKey === 'flop' ? sortDir * String(a.flop).localeCompare(String(b.flop)) : sortDir * (val(a) - val(b)))) : rows;
    const th = (key, label, cls = 'num') => { const t = h('th', { class: `${cls} sortable`, 'aria-sort': sortKey === key ? (sortDir < 0 ? 'descending' : 'ascending') : null, tabindex: 0 }, label); t.addEventListener('click', () => { if (sortKey === key) sortDir = -sortDir; else { sortKey = key; sortDir = -1; } drawResults(last); }); return t; };
    // EQR columns only where some flop has one (none under ICM without a chip EV).
    const withEqr = rows.some((x) => x.oop?.eqr != null || x.ip?.eqr != null);
    const flopTable = h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, th('flop', 'Flop', ''), h('th', null, 'Texture'), th('w', 'Weight'), th('eq', 'OOP eq'), withEqr ? [th('eqr', h('span', { title: 'OOP\'s equity realisation at the root: EV / (EQ x pot) (no bet outstanding: the whole pot)' }, 'OOP EQR')), th('ieqr', h('span', { title: 'IP\'s equity realisation at the root: EV / (EQ x pot) (no bet outstanding: the whole pot)' }, 'IP EQR'))] : null, h('th', null, 'OOP'), dOop.map((a) => th(`o:${a.key}`, h('span', { class: 'sw', style: { background: a.color }, title: a.label }))), h('th', null, 'IP after check'), dIp.map((a) => th(`i:${a.key}`, h('span', { class: 'sw', style: { background: a.color }, title: a.label }))))),
      h('tbody', null, sorted.map((x) => {
        const tr = h('tr', { class: 'st-row', tabindex: 0, title: 'Put this flop on the board' },
          h('td', { class: 'mono' }, x.flop, unsettledBadge(x), unsureBadge(x)), h('td', { class: 'small muted' }, textureText(x.texture)), h('td', { class: 'num' }, fmt.num(x.weight, 0)), h('td', { class: 'num' }, fmt.pct1(x.oop.equity)),
          withEqr ? [h('td', { class: 'num' }, fmt.pct(x.oop.eqr)), h('td', { class: 'num' }, fmt.pct(x.ip.eqr))] : null,
          h('td', { class: 'rp-barcell' }, bar(x.oop.actions, dOop)), dOop.map((a) => h('td', { class: 'num' }, fmt.pct(freq(x.oop.actions, a.key)))),
          h('td', { class: 'rp-barcell' }, bar(x.ip.actions_after_check, dIp)), dIp.map((a) => h('td', { class: 'num' }, fmt.pct(freq(x.ip.actions_after_check, a.key)))));
        tr.addEventListener('click', () => { onPick?.(x.flop); close(); });
        return tr;
      })));
    const csvBtn = h('button', { type: 'button', class: 'btn sm ghost' }, icon(ICONS.download), h('span', null, 'CSV'));
    csvBtn.addEventListener('click', () => exportCsv(rows, oopKeys, ipKeys, freq));
    clear(results,
      r.villain_model ? h('p', { class: 'note' }, modelLine(r.villain_model)) : null,
      agg?.in_short ? inShort(agg.in_short, (flop) => { onPick?.(flop); close(); }) : null,
      qualityNote(r.quality),
      h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('div', null, legend(dOop, 'OOP'), legend(dIp, 'IP after a check')), csvBtn),
      agg ? h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } },
        segmented([['texture', 'By texture'], ['class', 'By hand class'], ...(agg.why?.oop || agg.why?.ip_after_check ? [['why', 'Insights']] : [])], groupBy, (v) => { groupBy = v; store.set('report.groupBy', v); drawResults(last); }, { label: 'Group by', small: true }),
        DONE.filter((d) => d.report !== r).length ? h('label', { class: 'small muted row', style: { alignItems: 'center', gap: '4px' } }, 'Compare with', select([['', 'none'], ...DONE.filter((d) => d.report !== r).map((d, i) => [String(i), `${d.at}, ${d.report.flops?.length} flops, ${amountsText(d.report.spot)}`])], compareWith == null ? '' : String(compareWith), (v) => { compareWith = v === '' ? null : Number(v); drawResults(last); })) : null) : null,
      groupBy === 'why' && agg?.why ? whyTables(agg.why) : sumTable ? [h('h3', { class: 'sec-t' }, groupBy === 'class' ? 'By hand class (weighted over the flops)' : 'By texture (weighted)'), h('div', { class: 'rp-scroll' }, sumTable)] : h('p', { class: 'small muted' }, `${rows.length} flops done…`),
      agg && compareWith != null ? compareTable(r, DONE.filter((d) => d.report !== r)[compareWith]?.report) : null,
      h('h3', { class: 'sec-t' }, `Every flop (${rows.length})`, unsettledCount(rows), unsureCount(rows)), skippedText(r) ? h('p', { class: 'small muted' }, skippedText(r)) : null, r.least_exact?.flop ? h('p', { class: 'small muted', title: weakerSide(r.least_exact)?.tip }, `Least exact flop by its weaker side${r.least_exact.against_model ? ' against the model' : ''}: ${r.least_exact.flop}, ${fmt.num(r.least_exact.exploitability_pct, 2)}% of the pot on average${weakerBeside(r.least_exact)}${above(r.least_exact, r.accuracy_of, r.spot?.accuracy) ? `, above the target ${fmt.num(r.spot.accuracy, 1)}%${ruleWords(r.accuracy_of)}` : ''}`) : null, h('div', { class: 'rp-scroll' }, flopTable),
      r.partial ? null : h('p', { class: 'small faint' }, `Accuracy ${fmt.num(r.spot?.accuracy, 1)}% of the pot${r.spot?.settle === false ? '' : ', settled'}; cap ${r.spot?.max_iterations} it a flop; ${r.cached ? 'from the cache' : `${fmt.time(r.seconds)}`}`));
  }
}

/** "Unsettled" on a flop whose first decisions were still moving when its solve hit the cap (settle_warning,
 *  the settled-root check); the numbers in the tooltip. */
function unsettledBadge(x) {
  const w = x?.settle_warning;
  if (x?.settled !== false) return null;
  const tip = w ? `Moved ${w.movement_pp == null ? '–' : fmt.num(w.movement_pp, 1)} pts\nBand ${fmt.num(w.band_pp, 1)} pts\n${fmt.num(w.iterations, 0)} it` : 'First decisions still moving at the cap';
  return [' ', h('span', { class: 'pill warn', title: tip }, 'Unsettled')];
}

/** A flop where the default bunching can be clearly wrong: the server's sentence in the tooltip. */
const unsureBadge = (x) => (x?.bunching_warning ? [' ', h('span', { class: 'pill warn', title: x.bunching_warning }, 'Bunching unsure')] : null);
function unsureCount(rows) {
  const u = rows.filter((x) => x.bunching_warning);
  return u.length ? [' ', h('span', { class: 'pill warn', title: `The default bunching can be clearly wrong on ${u.map((x) => x.flop).join(', ')}` }, `Bunching unsure on ${u.length}`)] : null;
}

/** How many flops ended unsettled, next to the per-flop table's heading; the flops in the tooltip. */
function unsettledCount(rows) {
  const u = rows.filter((x) => x.settled === false);
  return u.length ? [' ', h('span', { class: 'pill warn', title: u.map((x) => x.flop).join(', ') }, `${u.length} unsettled`)] : null;
}

/** "In short": the report's main points in words, per decision (the server's in_short); a flop named in it picks that flop. */
function inShort(v, onFlop) {
  const open = store.get('report.inShortOpen', true);
  const d = h('details', { class: 'rp-short', open });
  d.addEventListener('toggle', () => store.set('report.inShortOpen', d.open));
  const line = (text) => {
    // Flops in the text ("Kh7d2c") become links.
    const parts = String(text).split(/\b([2-9TJQKA][cdhs][2-9TJQKA][cdhs][2-9TJQKA][cdhs])\b/);
    return h('li', null, parts.map((p, i) => (i % 2 ? h('a', { href: '#', onclick: (e) => { e.preventDefault(); onFlop(p); } }, p) : p)));
  };
  d.append(h('summary', null, h('b', null, 'In short')),
    ...['oop', 'ip_after_check'].map((k) => (v[k]?.lines?.length ? h('div', null, h('h4', { class: 'sec-t' }, k === 'oop' ? 'OOP, first to act' : 'IP, after a check'), h('ul', null, v[k].lines.map(line))) : '')),
    h('p', { class: 'small faint' }, `From the report's own numbers, each flop weighted by how often it comes; a kind of flop is named when the report has at least ${v.min_flops_per_kind ?? 3} flops of it.`));
  return d;
}

/** WHY over the flops: per kind of hand, its share, how often it bets and what a bet gains per betting combo. */
function whyTables(why) {
  const table = (w, who) => {
    if (!w) return null;
    const lines = w.lines || [];
    let max = 1e-9;
    for (const l of lines) { const p = l.bet_parts || {}; max = Math.max(max, REASONS.reduce((s, q) => s + Math.max(0, p[q.key] ?? 0), 0), COSTS.reduce((s, q) => s - Math.min(0, p[q.key] ?? 0), 0)); }
    return [h('h3', { class: 'sec-t' }, `Insights: why ${who} bets (${w.flops} flops; per betting combo, % of the pot)`),
      h('div', { class: 'why-key small' }, REASONS.map((q) => h('span', { title: partWords(q.key).tip }, h('span', { class: 'sw', style: { background: q.color } }), q.label)), h('span', null, h('span', { class: 'sw', style: { background: 'var(--text-3)' } }), 'Costs')),
      h('div', { class: 'why-lines' }, lines.map((l) => {
        const p = l.bet_parts || {};
        const gain = h('span', { class: 'why-gain' }, REASONS.map((q) => (p[q.key] > 0 ? h('span', { style: { width: `${(p[q.key] / max) * 100}%`, background: q.color }, title: `${q.label} ${fmt.signed(p[q.key] * 100, 1)}%` }) : null)));
        const cost = h('span', { class: 'why-cost' }, COSTS.map((q) => (p[q.key] < 0 ? h('span', { style: { width: `${(-p[q.key] / max) * 100}%`, background: 'var(--text-3)' }, title: `${q.label} ${fmt.signed(p[q.key] * 100, 1)}%` }) : null)));
        const net = Object.values(p).reduce((a, b) => a + (b ?? 0), 0);
        return h('div', { class: 'why-line', title: `${l.kind}: ${fmt.pct1(l.share)} of the range, bets ${fmt.pct1(l.frequency)} (on ${l.flops} flops)` },
          h('span', { class: 'why-k' }, l.kind), h('span', { class: 'why-f num' }, fmt.pct(l.frequency)), h('span', { class: 'why-bar' }, cost, h('span', { class: 'why-zero' }), gain), h('span', { class: 'why-n num' }, fmt.signed(net * 100, 1)));
      }))];
  };
  return [table(why.oop, 'OOP'), table(why.ip_after_check, 'IP after a check')];
}

/** Two reports on the flops both have: OOP's bet frequency (all sizes) and EV share of the pot, and IP's after a check. */
function compareTable(a, b) {
  if (!b) return null;
  const both = compareReports(a, b);
  if (!both.rows.length) return h('p', { class: 'small muted' }, 'The two reports have no flop in common.');
  const num = (text) => h('td', { class: 'num' }, text);
  const pair = ([x, y]) => [num(fmt.pct(x)), num(fmt.pct(y)), num(fmt.signed((y - x) * 100, 1))];
  const rows = both.rows.map((x) => h('tr', null, h('td', { class: 'mono' }, x.flop), pair(x.oop), pair(x.ip), both.ev ? num(x.ev == null ? '–' : fmt.signed(x.ev * 100, 2)) : null));
  return [h('h3', { class: 'sec-t' }, `Compared with the other report (${rows.length} flops in common; on average OOP bets ${fmt.signed(both.oop * 100, 1)} points, IP after a check ${fmt.signed(both.ip * 100, 1)})`),
    h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Flop'), ['OOP bets', 'other', 'pts', 'IP bets', 'other', 'pts'].map((x) => h('th', { class: 'num' }, x)), both.ev ? h('th', { class: 'num', title: 'OOP\'s EV as a share of the pot, other minus this' }, 'OOP EV % pot') : null)),
      h('tbody', null, rows)))];
}

/** "IP plays as nit; OOP trusts the read 50%": whose strategy the report's numbers are against. */
export function modelLine(m) {
  const other = m.player === 'oop' ? 'IP' : 'OOP';
  return `${String(m.player).toUpperCase()} plays as ${m.model}; ${other} ${m.trust == null || m.trust >= 1 ? 'takes the read as true' : `trusts the read ${fmt.pct(m.trust)}`}.`;
}

function textureText(t) {
  if (!t) return '';
  return [t.high === '9 or lower' ? 'low' : `${t.high}-high`, t.pairing === 'unpaired' ? null : t.pairing, t.suits, t.connected ? 'connected' : null].filter(Boolean).join(', ');
}

function exportCsv(rows, oopKeys, ipKeys, freq) {
  const head = ['flop', 'weight', 'high', 'pairing', 'suits', 'connected', 'oop_equity', 'ip_equity', 'oop_eqr', 'ip_eqr', ...oopKeys.map((k) => `oop ${k.label}`), ...ipKeys.map((k) => `ip after check ${k.label}`)];
  const lines = [head.join(',')].concat(rows.map((x) => [x.flop, x.weight, x.texture?.high, x.texture?.pairing, x.texture?.suits, x.texture?.connected, x.oop.equity, x.ip.equity, x.oop.eqr ?? '', x.ip.eqr ?? '',
    ...oopKeys.map((k) => freq(x.oop.actions, k.key)), ...ipKeys.map((k) => freq(x.ip.actions_after_check, k.key))].join(',')));
  const a = h('a', { href: URL.createObjectURL(new Blob([`${lines.join('\n')}\n`], { type: 'text/csv' })), download: 'theta-flop-report.csv' });
  document.body.append(a); a.click(); a.remove();
}


/**
 * What the page does around the next report dialog (postflop/sims.js): onReport(report, request) when a report finishes.
 */
const hooks = {};
export function reportHooks(x) { Object.assign(hooks, { onReport: null }, x); }
