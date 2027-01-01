// theta app: the Sims reports (the redesign's StudyReport, TurnReport and RiverReport boards), opened from the strip's
// FLOP / TURN / RIVER card, from a decision's Report tool, or from a report file. One page under the strip: on the
// left the line as a tree (the earlier streets as steps, each opening its street's report; the report's two
// decisions, OOP first and IP after the check, each with its mix over every flop or card; an action goes one step
// deeper: OOP's check to IP's decision, IP's bet to the next street's report after OOP calls); on the right the
// report: EV | EQ | EQR, Flops | Textures (Cards | Groups on the turn and river), a rank picker, Pairing and
// Connectivity on the flop, then one column per suit pattern (flop) or card group (turn, river) with a mix bar per
// row, sortable by board, by any action's frequency or by the number; the Textures / Groups tab is the weighted
// table of both players' EV, EQ and EQR. Unsettled flops (the settled-root check) carry the Unsettled badge, and so do
// the averages that include them; a turn or river report carries its solve's verdict.
//
// Data: the flop report is postflop_report (run through report_queue with report.js's settings, the settle check on);
// the turn report is two postflop_turn_cards reads; the river report one postflop_node read per river card and
// decision. A report file (postflop_report_save) keeps the flop report, `turn` ({flop: turn report}) and `river`
// ({"flop turn": river report}) as simsreportmodel.js docs.
//
//   const r = createReports({ screen, host, handle, pos, info, model, solveInfo, spot, pickFlop, settings, onChange, onClose })
//   r.flop(report?, request?); r.turn(path); r.river(path); r.file(doc); r.setFlop(report, request); r.close(); r.dispose()

import { run } from './api.js';
import { h, clear, toast } from './ui.js';
import { unitSwitch } from './amountswitch.js';
import { labelOf, sayAdded, reportUnit, setReportUnit, modelLine, reportPrefs, reportArgs } from './report.js';
import { openPatterns } from './patterns.js';
import { about, problemOf } from './problem.js';
import { bb, pct, cardText, postflopNode, postflopSteps, unitSuffix, isCard, boardCards } from './simsmodel.js';
import { fromFlopReport, fromTurnCards, fromRiverNodes, keepRow, sortRows, average, columnsOf, groupRowsOf, settleVerdict, valueOf, metricText, barPct } from './simsreportmodel.js';
import { isPaused } from './paused.js';

const SETS = [['quick', '13', 13], ['flops44', '44', 44], ['subset95', '95', 95], ['subset184', '184', 184], ['flops1755', '1,755', 1755]];
const RANKS = 'AKQJT98765432';
const keep = {
  get(k, d) { try { const v = JSON.parse(localStorage.getItem(`theta.sims.report.${k}`)); return v ?? d; } catch { return d; } },
  set(k, v) { try { localStorage.setItem(`theta.sims.report.${k}`, JSON.stringify(v)); } catch { /* refused */ } },
};
const sameFlop = (a, b) => [...String(a || '').matchAll(/[2-9TJQKA][cdhs]/gi)].map((m) => m[0].toLowerCase()).sort().join() === [...String(b || '').matchAll(/[2-9TJQKA][cdhs]/gi)].map((m) => m[0].toLowerCase()).sort().join();

/** A card in the four-colour deck. */
function chip(id, cls = 'sr-c') {
  const c = cardText(id);
  return h('span', { class: cls, style: { background: c.color } }, c.t);
}
/** A mix bar: the actions' frequencies most aggressive first, the share written where it fits. */
function mixBar(acts, freqs, { labels = true, min = 9 } = {}) {
  return h('span', { class: 'sr-mix', 'aria-hidden': 'true' }, acts.filter((a) => freqs[a.index] > 0).map((a) => h('span', { style: { flex: `0 0 ${freqs[a.index] * 100}%`, background: a.color, color: a.ink } }, labels && freqs[a.index] * 100 >= min ? barPct(freqs[a.index]) : '')));
}
const mixTip = (name, acts, freqs) => `${name}: ${acts.map((a) => `${a.label} at ${pct(freqs[a.index])} frequency`).join(', ')}`;

/** An action of a node as a report key (bet 55, raise 33, allin, check, call, fold). */
const keyOf = (a) => (a.raw?.allin || a.kind === 'allin' ? 'allin' : a.kind === 'bet' || a.kind === 'raise' ? `${a.kind} ${Math.round(a.raw?.pct_pot ?? 0)}` : a.kind);

export function createReports(o) {
  const { screen = null, host = null, pos = { oop: 'OOP', ip: 'IP' }, info = {}, model = 'chip' } = o;
  const handle = () => (typeof o.handle === 'function' ? o.handle() : o.handle);
  const ctx = { pos, stack: info.stack, model, get unit() { return reportUnit(); } };
  let flopRaw = null; // the flop report (postflop_report's answer, or the rows so far)
  let request = null;
  const turns = {}; // { flop: turn doc }
  const rivers = {}; // { "flop turn": river doc }
  let cur = null; // { kind, side, doc }
  let running = null; // { id, progress }
  let poll = null;
  let set = null;
  const nodes = new Map();
  const v = { metric: keep.get('metric', 'ev'), tab: 'rows', slots: [], pair: 'all', conn: 'all', sort: { key: 'board', dir: 1 } };
  const el = h('div', { class: 'sr-page' });

  const changed = () => o.onChange?.({ flop: flopRaw && !flopRaw.partial ? flopRaw : null, request, turn: Object.keys(turns).length ? { ...turns } : null, river: Object.keys(rivers).length ? { ...rivers } : null });

  async function nodeAt(path) {
    if (!nodes.has(path)) nodes.set(path, run('postflop_node', { handle: handle(), line: path }).then((raw) => postflopNode(raw, ctx)));
    try { return await nodes.get(path); } catch (e) { nodes.delete(path); throw e; }
  }
  /** The streets of a line up to a chance node: [{ street, cards, text, via: { first, reply }, end }]. */
  async function stepsOf(path) {
    const toks = postflopSteps(path);
    const out = [];
    let street = { street: 'Flop', cards: boardCards(info.board).slice(0, 3), parts: [], via: {}, end: null };
    let p = 'r:0';
    for (const t of toks) {
      if (isCard(t)) {
        street.end = p;
        out.push(street);
        street = { street: street.street === 'Flop' ? 'Turn' : 'River', cards: [t], parts: [], via: {}, end: null };
        p = `${p}:${t}`;
        continue;
      }
      const n = await nodeAt(p);
      const a = n.actions?.find((x) => x.token === t);
      if (a) {
        street.parts.push(`${n.actor} ${a.short}`);
        if (n.actorKey === 'oop' && !street.via.first) street.via.first = keyOf(a);
        else if (n.actorKey === 'ip' && !street.via.reply) street.via.reply = keyOf(a);
      }
      p = `${p}:${t}`;
    }
    street.end = p;
    out.push(street);
    return out.map((s) => ({ street: s.street, cards: s.cards, text: s.parts.join(', '), via: s.via, end: s.end }));
  }
  function settleOfSolve() {
    const s = o.solveInfo?.() || null;
    return settleVerdict(s);
  }

  // ---------- opening ----------

  function show(kind, side, doc) {
    if (!cur || cur.kind !== kind || cur.doc !== doc) { v.slots = []; v.sort = { key: 'board', dir: 1 }; }
    cur = { kind, side, doc };
    v.tab = keep.get(`tab.${kind}`, 'rows');
    draw();
    const street = kind === 'flop' ? 'FLOP' : kind === 'turn' ? 'TURN' : 'RIVER';
    if (screen) screen.overlay(el, { street });
    else if (host && el.parentNode !== host) clear(host, el);
  }
  /** The flop report again, in the unit of now. (Turn and river reports are read from the tree, in the page's.) */
  function redraw() {
    if (cur?.kind !== 'flop') return;
    // (The rows of a running one come again within a second.)
    if (!cur.doc?.partial) cur.doc = flopDoc();
    draw();
  }
  function flopDoc() {
    return flopRaw ? fromFlopReport(flopRaw, ctx) : null;
  }
  /** The flop report: the one given, the last one, or an empty page to run one. side: 'first' | 'reply'. */
  function openFlop(r = null, req = null, side = 'first') {
    if (r) { flopRaw = r; request = req; changed(); }
    show('flop', side, flopDoc());
  }
  async function openTurn(path, side = 'first') {
    let doc = Object.values(turns).find((d) => d.line === path && (!info.board || sameFlop(d.flop, info.board)));
    if (!doc) {
      if (!handle()) { toast('Solve the spot first.'); return; }
      show('turn', side, { kind: 'turn', loading: 'Reading every turn card…', rows: [], first: { acts: [] }, reply: { acts: [] } });
      try {
        const steps = await stepsOf(path);
        const fst = await run('postflop_turn_cards', { handle: handle(), line: path, after: '' });
        let rep = null;
        try { rep = await run('postflop_turn_cards', { handle: handle(), line: path, after: 'c' }); } catch { /* OOP cannot check here */ }
        doc = fromTurnCards(fst, rep, { ...ctx, line: path, model, settle: settleOfSolve(), accuracy: o.solveInfo?.()?.exploitability_pct ?? null });
        doc.steps = steps;
        doc.flop = info.board;
        doc.via = steps[0]?.via || {};
        turns[boardCards(info.board).join('')] = doc;
        changed();
      } catch (e) { toast(e, 'error'); if (cur?.kind === 'turn' && cur.doc.loading) close(); return; }
    }
    show('turn', side, doc);
  }
  async function openRiver(path, side = 'first') {
    let doc = Object.values(rivers).find((d) => d.line === path && (!info.board || sameFlop(d.flop, info.board)));
    if (!doc) {
      if (!handle()) { toast('Solve the spot first.'); return; }
      show('river', side, { kind: 'river', loading: 'Reading every river card…', rows: [], first: { acts: [] }, reply: { acts: [] } });
      try {
        const steps = await stepsOf(path);
        const chance = await run('postflop_node', { handle: handle(), line: path });
        const cards = chance.cards || [];
        const firstN = {};
        const replyN = {};
        const queue = [...cards];
        let done = 0;
        await Promise.all(Array.from({ length: 6 }, async () => {
          while (queue.length) {
            const c = queue.shift();
            try { firstN[c] = await run('postflop_node', { handle: handle(), line: `${path}:${c}` }); } catch { /* a card that cannot come */ }
            try { replyN[c] = await run('postflop_node', { handle: handle(), line: `${path}:${c}:c` }); } catch { /* no check here */ }
            done++;
            if (cur?.kind === 'river' && cur.doc.loading) { cur.doc.loading = `Reading every river card… ${done}/${cards.length}`; drawLoading(); }
          }
        }));
        doc = fromRiverNodes(chance, firstN, replyN, { ...ctx, line: path, model, settle: settleOfSolve(), accuracy: o.solveInfo?.()?.exploitability_pct ?? null });
        doc.steps = steps;
        doc.flop = info.board;
        doc.card = steps[1]?.cards?.[0] || null;
        doc.via = steps[1]?.via || {};
        rivers[`${boardCards(info.board).join('')} ${doc.card || ''}`] = doc;
        changed();
      } catch (e) { toast(e, 'error'); if (cur?.kind === 'river' && cur.doc.loading) close(); return; }
    }
    show('river', side, doc);
  }
  /** A report file: the flop report, and the turn and river reports it keeps. */
  function openFile(d) {
    flopRaw = d.flop || null;
    request = d.request || null;
    for (const [k, x] of Object.entries(d.turn || {})) if (x?.kind === 'turn' && Array.isArray(x.rows)) turns[k] = x;
    for (const [k, x] of Object.entries(d.river || {})) if (x?.kind === 'river' && Array.isArray(x.rows)) rivers[k] = x;
    show('flop', 'first', flopDoc());
  }
  function close() {
    cur = null;
    if (screen) screen.overlay(null);
    o.onClose?.();
  }
  function toggle(kind, fn) {
    if (cur?.kind === kind && screen?.overlaid === el) { close(); return; }
    fn();
  }

  function patterns() {
    const pref = reportPrefs(pos);
    try { openPatterns({ args: reportArgs(o.spot(), pref, set && set !== 'cur' ? set : pref.flops), pos }); } catch (e) { toast(e, 'error'); }
  }

  // ---------- running a flop report (report_queue) ----------

  async function start() {
    let args;
    try { args = reportArgs(o.spot(), reportPrefs(pos), set); } catch (e) { toast(e, 'error'); return; }
    try {
      const r = await run('report_queue', { action: 'add', args, label: labelOf(args) });
      running = { id: r.id, args, progress: null };
      sayAdded(r);
      clearInterval(poll);
      poll = setInterval(tick, 1000);
      draw();
    } catch (e) { toast(e, 'error'); }
  }
  let ticking = false;
  async function tick() {
    if (!running || ticking) return;
    ticking = true;
    try {
      const q = await run('report_queue', { action: 'list' });
      const done = (q.done || []).find((d) => d.id === running.id);
      if (done) {
        const { args } = running;
        running = null;
        clearInterval(poll);
        if (!done.ok) { toast(about('Report', problemOf(done)), 'error'); draw(); return; }
        const r = await run('report_queue', { action: 'result', id: done.id });
        set = null;
        if (cur?.kind === 'flop') openFlop(r, args, cur.side);
        else { flopRaw = r; request = args; changed(); }
        toast(r.cancelled ? 'Stopped: the flops done so far' : 'Report done');
        return;
      }
      if (q.running?.id === running.id) {
        running.progress = q.running.progress || null;
        const st = await run('report_queue', { action: 'result', id: running.id });
        if (st.progress?.partial?.length && cur?.kind === 'flop') { cur.doc = fromFlopReport({ flops: st.progress.partial, partial: true, skipped_flops: st.progress.skipped_flops, spot: running.args.spot }, ctx); }
      } else running.progress = { status: `waiting (${(q.waiting || []).findIndex((w) => w.id === running.id) + 1} in the queue)` };
      if (cur?.kind === 'flop') draw();
    } catch { /* busy or restarting: next second */ } finally { ticking = false; }
  }
  async function stop() {
    try { await run('report_queue', { action: 'stop' }); } catch (e) { toast(e, 'error'); }
  }

  // ---------- the next street's report from the tree ----------

  /** What IP's bet in this report leads to: { tip, go } or null. */
  function nextOf(doc, act) {
    if (act.kind !== 'bet') return null;
    if (doc.kind === 'flop') {
      const stored = Object.values(turns).find((d) => d.via?.first === 'check' && d.via?.reply === act.key);
      if (stored && !handle()) return { tip: `Turn report on ${stored.flop} after ${pos.oop} calls`, go: () => show('turn', 'first', stored) };
      if (!handle() || !info.board) return null;
      return { tip: `Turn report on ${boardCards(info.board).join('')} after ${pos.oop} calls`, go: () => nextStreet('r:0', act.key, openTurn) };
    }
    if (doc.kind === 'turn') {
      const card = doc.line ? screen?.line?.map((s) => s.path).find((p) => p.startsWith(`${doc.line}:`) && isCard(p.slice(doc.line.length + 1).split(':')[0]))?.slice(doc.line.length + 1, doc.line.length + 3) : null;
      const stored = Object.values(rivers).find((d) => d.via?.first === 'check' && d.via?.reply === act.key && (!card || d.card === card) && (!doc.line || String(d.line).startsWith(`${doc.line}:`)));
      if (stored && (!handle() || !card)) return { tip: `River report after ${cardText(stored.card).t}, ${pos.oop} calls`, go: () => show('river', 'first', stored) };
      if (!handle() || !card) return null;
      return { tip: `River report after ${cardText(card).t}, ${pos.oop} calls`, go: () => nextStreet(`${doc.line}:${card}`, act.key, openRiver) };
    }
    return null;
  }
  /** OOP checks, IP takes `key`, OOP calls: the chance node after it, opened with `open`. */
  async function nextStreet(at, key, open) {
    try {
      const n0 = await nodeAt(at);
      const chk = n0.actions.find((a) => a.kind === 'check');
      if (!chk) throw new Error(`${pos.oop} cannot check here`);
      const n1 = await nodeAt(`${at}:${chk.token}`);
      const bet = n1.actions.find((a) => keyOf(a) === key);
      if (!bet) throw new Error(`No ${key.replace('bet ', 'b')} in this tree`);
      const n2 = await nodeAt(`${at}:${chk.token}:${bet.token}`);
      const call = n2.actions.find((a) => a.kind === 'call');
      if (!call) throw new Error(`${pos.oop} cannot call here`);
      await open(`${at}:${chk.token}:${bet.token}:${call.token}`);
    } catch (e) { toast(e, 'error'); }
  }

  /** A row's spot: the solved flop or card on the Sims screen; another flop goes to the setup. */
  function openRow(doc, row, side) {
    if (doc.kind === 'flop') {
      if (handle() && sameFlop(row.id, info.board) && screen) { screen.open(side === 'reply' ? 'r:0:c' : 'r:0'); return; }
      o.pickFlop?.(row.id);
      return;
    }
    if (!handle() || !doc.line || !screen) return;
    screen.open(`${doc.line}:${row.id}${side === 'reply' ? ':c' : ''}`);
  }
  const rowTip = (doc, row) => (doc.kind === 'flop'
    ? (handle() && sameFlop(row.id, info.board) ? 'Go to this flop' : 'Set up this flop')
    : handle() && doc.line ? `Go to the ${doc.kind} ${cardText(row.id).t}` : '');

  // ---------- drawing ----------

  function drawLoading() {
    const n = el.querySelector('.sr-loading');
    if (n) n.textContent = cur.doc.loading;
  }

  function draw() {
    if (!cur) return;
    const { kind, side } = cur;
    const doc = cur.doc;
    const isFlop = kind === 'flop';
    const title = isFlop ? 'Flop report' : kind === 'turn' ? 'Turn report' : 'River report';
    if (doc?.loading) {
      clear(el, h('section', { class: 'sr-main sr-solo', 'aria-label': title }, head(title, null), h('p', { class: 'sr-loading sm-note' }, doc.loading)));
      return;
    }
    if (!doc || !doc.rows.length) {
      clear(el, h('section', { class: 'sr-main sr-solo', 'aria-label': title }, head(title, null), isFlop ? toolbar(null) : null,
        h('p', { class: 'sm-note' }, running ? 'Solving the first flop…' : isFlop ? 'No flop report yet.' : 'No cards.')));
      return;
    }
    const who = side === 'reply' ? 'ip' : 'oop';
    const D = side === 'reply' ? doc.reply : doc.first;
    const rows = doc.rows.filter((x) => keepRow(x, { slots: v.slots, pair: v.pair, conn: v.conn }));
    clear(el, lineTree(doc, rows), h('section', { class: 'sr-main', 'aria-label': title },
      head(title, doc), toolbar(doc),
      v.tab === 'rows' ? columns(doc, rows, D, who, side) : groupTable(doc, rows, D, side)));
  }

  function head(title, doc) {
    const side = cur.side;
    const n = doc?.rows?.length || 0;
    const unit = cur.kind === 'flop' ? 'flops' : `${cur.kind} cards`;
    const badges = [];
    if (doc?.kind === 'flop' && doc.unsettled.length) badges.push(h('span', { class: 'pill warn', title: `Still moving at the cap: ${doc.unsettled.join(', ')}` }, `${doc.unsettled.length} unsettled`));
    if (doc?.unsure?.length) badges.push(h('span', { class: 'pill warn', title: `The default bunching can be clearly wrong on ${doc.unsure.join(', ')}. Solve these flops alone with exact bunching` }, `Bunching unsure on ${doc.unsure.length}`));
    if (doc?.kind === 'flop' && flopRaw?.villain_model) badges.push(h('span', { class: 'pill accent', title: modelLine(flopRaw.villain_model) }, `Against ${flopRaw.villain_model.model}`));
    if (doc?.kind === 'flop' && doc.partial) badges.push(h('span', { class: 'pill', title: 'The flops solved so far' }, 'Running'));
    if (doc && doc.kind !== 'flop') {
      if (doc.settle?.settled === false) badges.push(h('span', { class: 'pill warn', title: `The solve's first decisions still moved ${doc.settle.movement_pp == null ? '–' : doc.settle.movement_pp.toFixed(1)} points at its cap` }, 'Unsettled'));
      else if (doc.settle?.stop) badges.push(h('span', { class: `pill${doc.settle.stop.kind === 'moving' ? ' warn' : ''}`, title: doc.settle.stop.tip }, doc.settle.stop.label));
      else if (doc.settle?.settled !== true) badges.push(h('span', { class: 'pill', title: 'Solved without the settled-root check' }, 'Not checked'));
    }
    const sub = doc ? [side === 'reply' ? `${pos.ip} after ${pos.oop} checks` : `${pos.oop} first to act`, `${pos.ip} vs ${pos.oop}`, doc.behind != null ? bb(doc.behind, doc.unit) : null, model === 'icm' ? 'ICM' : 'cEV', `${n} ${unit}`,
      doc.kind === 'flop' && doc.accuracy != null ? `${doc.accuracy}% of the pot` : doc.accuracy != null ? `${(Math.round(doc.accuracy * 100) / 100)}% of the pot` : null].filter(Boolean).join(', ') : '';
    return h('div', { class: 'sr-head' },
      h('div', { class: 'sr-title' }, h('h2', null, title, ...badges.map((b) => [' ', b])), sub ? h('span', { class: 'sr-sub' }, sub) : null, doc?.skipped ? h('span', { class: 'sr-sub' }, doc.skipped) : null),
      h('div', { class: 'sr-head-r' },
        doc ? seg([['ev', 'EV'], ['eq', 'EQ'], ['eqr', 'EQR']], v.metric, (m) => { v.metric = m; keep.set('metric', m); draw(); }, 'Number shown') : null,
        h('button', { type: 'button', class: 'sr-close', title: 'Close the report (Esc)', 'aria-label': 'Close the report', onclick: () => close() }, '×')));
  }

  function seg(options, value, pick, label) {
    return h('div', { class: 'sm-seg sr-seg', role: 'group', 'aria-label': label }, options.map(([id, t, tip]) => h('button', { type: 'button', class: id === value ? 'on' : '', 'aria-pressed': id === value ? 'true' : 'false', title: tip || null, onclick: () => pick(id) }, t)));
  }

  function toolbar(doc) {
    const isFlop = cur.kind === 'flop';
    const out = [];
    if (doc) {
      out.push(h('div', { class: 'sr-tabs', role: 'tablist', 'aria-label': 'View' }, [['rows', isFlop ? 'Flops' : 'Cards'], ['groups', isFlop ? 'Textures' : 'Groups']].map(([id, t]) => h('button', {
        type: 'button', role: 'tab', class: id === v.tab ? 'on' : '', 'aria-selected': id === v.tab ? 'true' : 'false', onclick: () => { v.tab = id; keep.set(`tab.${cur.kind}`, id); draw(); },
      }, t))));
      const n = isFlop ? 3 : 1;
      while (v.slots.length < n) v.slots.push('');
      out.push(h('div', { class: 'sr-slots', role: 'group', 'aria-label': isFlop ? 'Ranks on the flop' : 'Rank of the card' }, v.slots.slice(0, n).map((r, i) => {
        const s = h('select', { class: `sr-slot${r ? ' on' : ''}`, 'aria-label': `Rank ${i + 1}`, title: 'Only boards with this rank' },
          h('option', { value: '' }, ' '), [...RANKS].map((x) => h('option', { value: x, selected: x === r }, x === 'T' ? '10' : x)));
        s.addEventListener('change', () => { v.slots[i] = s.value; draw(); });
        return s;
      })));
      if (isFlop) {
        const sel = (label, val, opts, pick) => {
          const s = h('select', { 'aria-label': label }, opts.map(([id, t]) => h('option', { value: id, selected: id === val }, t)));
          s.addEventListener('change', () => pick(s.value));
          return h('label', { class: 'sr-sel' }, h('span', null, label), s);
        };
        out.push(sel('Pairing', v.pair, [['all', 'All'], ['unpaired', 'Unpaired'], ['paired', 'Paired'], ['trips', 'Trips']], (x) => { v.pair = x; draw(); }));
        out.push(sel('Connectivity', v.conn, [['all', 'All'], ['connected', 'Connected'], ['disconnected', 'Disconnected']], (x) => { v.conn = x; draw(); }));
      }
    }
    if (isFlop) {
      out.push(h('span', { class: 'sm-grow' }));
      out.push(unitSwitch(reportUnit(), (u) => { setReportUnit(u); redraw(); }));
      const have = doc && !doc.partial ? doc.rows.length : 0;
      const opts = (have ? [['cur', `${have} solved`, 'The flops of this report']] : []).concat(SETS.map(([id, t, n]) => [id, t, `${n} flops standing for all 22,100`]));
      if (set == null) set = have ? 'cur' : reportPrefs(pos).flops;
      if (!opts.some(([id]) => id === set)) set = opts[0][0];
      out.push(seg(opts, set, (x) => { set = x; draw(); }, 'Flop set'));
      const n = SETS.find(([id]) => id === set)?.[2];
      const runBtn = h('button', { type: 'button', class: `sr-run${set === 'cur' ? ' done' : ''}`, disabled: set === 'cur', onclick: () => start() }, set === 'cur' ? 'Solved' : running ? 'Add to queue' : `Solve ${n.toLocaleString('en-US')} flops`);
      out.push(runBtn);
      out.push(h('button', { type: 'button', class: 'sm-linkbtn', title: `Accuracy, sizes, ${isPaused('playerModels') ? '' : 'player model, '}device, Insights, best size, compare, CSV`, onclick: () => o.settings?.() }, 'Settings…'));
      out.push(h('button', { type: 'button', class: 'sm-linkbtn', title: 'Where each player bets most and least, by kind of flop, then by turn and river card', onclick: () => patterns() }, 'Patterns…'));
    }
    const bar = h('div', { class: 'sr-bar' }, out);
    if (isFlop && running) {
      const p = running.progress || {};
      return [bar, h('div', { class: 'sr-prog' },
        h('span', { class: 'sr-prog-bar', 'aria-hidden': 'true' }, h('span', { style: { width: `${Math.round((p.fraction || 0) * 100)}%` } })),
        h('span', null, `${p.status || 'starting'}${Number.isFinite(p.remaining_s) ? `, ${secs(p.remaining_s)} left` : ''}${p.settle && p.settle.settled === false && p.settle.movement_pp != null ? `, moving ${p.settle.movement_pp.toFixed(1)} pts` : ''}`),
        h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => stop() }, 'Stop'))];
    }
    return bar;
  }

  /** The head over EVs: with their unit, or prize money. */
  const evHead = (doc) => (model === 'icm' ? 'EV (prizes)' : `EV (${(doc.unit ?? unitSuffix()).trim()})`);

  /** The Flops / Cards tab: a column per suit pattern or card group, a mix bar per row. */
  function columns(doc, rows, D, who, side) {
    const total = doc.rows.reduce((s, x) => s + x.w, 0) || 1;
    const sorted = (list) => sortRows(list, v.sort, { side, who, metric: v.metric });
    const arrow = (key) => (v.sort.key === key ? (v.sort.dir > 0 ? ' ↓' : ' ↑') : '');
    const sortBy = (key) => { v.sort = { key, dir: v.sort.key === key ? -v.sort.dir : 1 }; draw(); };
    const mName = v.metric === 'ev' ? evHead(doc) : v.metric === 'eq' ? 'EQ' : 'EQR';
    const unit = doc.kind === 'flop' ? 'Flop' : 'Card';
    const cols = columnsOf(doc, rows);
    return h('div', { class: 'sr-cols' }, cols.map((col) => {
      const a = average(col.rows, doc);
      const share = col.rows.reduce((s, x) => s + x.w, 0) / total;
      const allV = col.rows.length ? metricText(a.p[who][v.metric], v.metric, model, doc.unit) : '–';
      return h('div', { class: 'sr-col' },
        h('div', { class: 'sr-col-h' }, h('span', null, h('b', null, col.title), ` (${col.rows.length})`), h('span', { title: doc.kind === 'flop' ? 'Share of all the flops, by weight' : 'Share of the cards, weighted by both ranges' }, `${Math.round(share * 100)}% of ${doc.kind === 'flop' ? 'flops' : 'cards'}`)),
        h('div', { class: 'sr-grid' },
          h('button', { type: 'button', class: 'sr-sort', onclick: () => sortBy('board') }, `${unit}${arrow('board')}`),
          h('div', { class: 'sr-chips' }, D.acts.map((x) => h('button', { type: 'button', class: `sr-chip${v.sort.key === x.index ? ' on' : ''}`, style: { background: x.color, color: x.ink }, title: `Sort by ${x.label}`, onclick: () => sortBy(x.index) }, x.short))),
          h('button', { type: 'button', class: 'sr-sort sr-num', onclick: () => sortBy('val') }, `${mName}${arrow('val')}`),
          h('span', { class: 'sr-all' }, 'All'),
          h('span', { class: 'sr-barbox', title: col.rows.length ? mixTip(`${col.title}, weighted`, D.acts, a[side]) : '' }, mixBar(D.acts, a[side])),
          h('span', { class: `sr-num sr-allv${a.unsettled ? ' sr-warnv' : ''}`, title: a.unsettled ? `Includes ${a.unsettled} unsettled ${a.unsettled === 1 ? 'flop' : 'flops'}` : '' }, allV),
          sorted(col.rows).map((row) => {
            const tip = `${mixTip(row.id, D.acts, row[side])}\n${pos.oop} ${metricText(row.p.oop.ev, 'ev', model, doc.unit)}, EQ ${metricText(row.p.oop.eq, 'eq', model, doc.unit)}, EQR ${metricText(row.p.oop.eqr, 'eqr', model, doc.unit)}\n${pos.ip} ${metricText(row.p.ip.ev, 'ev', model, doc.unit)}, EQ ${metricText(row.p.ip.eq, 'eq', model, doc.unit)}, EQR ${metricText(row.p.ip.eqr, 'eqr', model, doc.unit)}`;
            const t = rowTip(doc, row);
            const go = () => openRow(doc, row, side);
            const un = row.settled === false;
            const w = row.warn;
            return [
              h('button', { type: 'button', class: 'sr-cards', title: t ? `${t}\n${tip}` : tip, onclick: go }, row.cards.map((c) => chip(c)), un ? h('span', { class: 'sr-unset', title: w ? `Unsettled: moved ${w.movement_pp == null ? '–' : w.movement_pp.toFixed(1)} pts, band ${w.band_pp} pts, ${w.iterations} it` : 'Unsettled' }, '!') : null),
              h('button', { type: 'button', class: 'sr-barbox', title: tip, onclick: go, tabindex: -1 }, mixBar(D.acts, row[side])),
              h('span', { class: `sr-num${un ? ' sr-warnv' : ''}`, title: un ? 'Unsettled' : tip }, metricText(valueOf(row, who, v.metric), v.metric, model, doc.unit)),
            ];
          })));
    }));
  }

  /** The Textures / Groups tab: weighted mix and both players' EV, EQ and EQR per group. */
  function groupTable(doc, rows, D, side) {
    const groups = groupRowsOf(doc, rows);
    const actor = side === 'reply' ? `${pos.ip} after the check` : `${pos.oop} first`;
    return h('div', { class: 'sr-tblbox' }, h('table', { class: 'sr-tbl' },
      h('thead', null,
        h('tr', { class: 'sr-th1' }, h('th', { colspan: 3, class: 'sr-edge' }), h('th', { colspan: D.acts.length }, actor), h('th', { colspan: 3, class: 'sr-edgel' }, pos.oop), h('th', { colspan: 3, class: 'sr-edgel' }, pos.ip)),
        h('tr', null, h('th', { class: 'sr-l' }, doc.kind === 'flop' ? 'Texture' : 'Group'), h('th', null, doc.kind === 'flop' ? 'Flops' : 'Cards'), h('th', { class: 'sr-edge sr-mixcol' }),
          D.acts.map((a) => h('th', { title: a.label }, h('i', { class: 'sm-dot', style: { background: a.color } }), a.short)),
          [evHead(doc), 'EQ', 'EQR', evHead(doc), 'EQ', 'EQR'].map((t, i) => h('th', { class: i % 3 === 0 ? 'sr-edgel' : '' }, t)))),
      h('tbody', null, groups.map((g) => {
        const a = average(g.rows, doc);
        const warn = a.unsettled ? `Includes ${a.unsettled} unsettled ${a.unsettled === 1 ? 'flop' : 'flops'}` : '';
        return h('tr', { class: `${g.first ? 'sr-sec' : ''}${g.all ? ' sr-allrow' : ''}` },
          h('td', { class: 'sr-l' }, g.label, a.unsettled ? h('span', { class: 'sr-unset', title: warn }, '!') : null), h('td', null, String(g.rows.length)),
          h('td', { class: 'sr-edge sr-mixcol', title: mixTip(g.label, D.acts, a[side]) }, mixBar(D.acts, a[side], { labels: false })),
          D.acts.map((x) => h('td', { class: a[side][x.index] > 0 ? '' : 'sr-zero' }, pct(a[side][x.index]))),
          ['oop', 'ip'].flatMap((k) => ['ev', 'eq', 'eqr'].map((m, i) => h('td', { class: `${i === 0 ? 'sr-edgel' : ''}${a.unsettled ? ' sr-warnv' : ''}`, title: warn }, metricText(a.p[k][m], m, model, doc.unit)))));
      }))));
  }

  /** The line as a tree: the earlier streets, the report's street, its two decisions. */
  function lineTree(doc, rows) {
    const a = average(rows, doc);
    const out = [h('div', { class: 'sr-lh' }, h('b', null, `${pos.ip} vs ${pos.oop}`), h('span', null, `${rows.length} ${doc.kind === 'flop' ? 'flops' : 'cards'}`))];
    for (const s of doc.steps || []) {
      // The flop step opens the flop report; the turn step the turn report of the line (the flop step ends at its card).
      const turnLine = doc.steps[0]?.end;
      const target = s.street === 'Flop' ? () => openFlop(null, null, 'reply') : () => openTurn(turnLine, 'reply');
      out.push(h('button', { type: 'button', class: 'sr-step', title: `Back to the ${s.street.toLowerCase()} report`, onclick: target },
        h('span', { class: 'sr-step-h' }, s.street, h('span', { class: 'sr-step-c' }, s.cards.map((c) => chip(c, 'sr-c sr-c-s')))), h('span', { class: 'sr-step-t' }, s.text)), h('i', { class: 'sr-link', 'aria-hidden': 'true' }));
    }
    out.push(h('span', { class: 'sr-street' }, doc.kind === 'flop' ? 'Flop' : doc.kind === 'turn' ? 'Turn' : 'River'));
    const node = (side) => {
      const D = side === 'reply' ? doc.reply : doc.first;
      const isCur = cur.side === side;
      const actor = side === 'reply' ? pos.ip : pos.oop;
      const fr = a[side];
      const spr = doc.behind != null && doc.pot > 0 ? Math.round((doc.behind / doc.pot) * 10) / 10 : null;
      return h('div', { class: `sr-node${isCur ? ' on' : ''}` },
        h('button', { type: 'button', class: 'sr-node-h', title: `Show this decision on every ${doc.kind === 'flop' ? 'flop' : 'card'}`, onclick: () => { cur.side = side; draw(); } },
          h('span', null, h('b', null, actor), ` ${doc.behind != null ? bb(doc.behind, doc.unit) : ''}`), spr != null ? h('span', null, 'SPR ', h('b', null, String(spr))) : null, doc.pot != null ? h('span', null, 'Pot ', h('b', null, bb(doc.pot, doc.unit))) : null),
        mixBar(D.acts, fr, { min: 12 }),
        h('div', { class: 'sr-acts' }, D.acts.map((x) => {
          const toReply = side === 'first' && x.kind === 'check' && doc.reply.acts.length;
          const nx = side === 'reply' ? nextOf(doc, x) : null;
          const onPath = side === 'first' && cur.side === 'reply' && x.kind === 'check';
          const live = toReply || nx;
          return h('button', {
            type: 'button', class: `sr-act${live ? '' : ' dim'}${onPath ? ' path' : ''}`, style: { background: x.color, color: x.ink },
            title: toReply ? `${pos.ip} after the check` : nx ? nx.tip : `${x.label} at ${pct(fr[x.index])} frequency`,
            onclick: toReply ? () => { cur.side = 'reply'; draw(); } : nx ? nx.go : null,
          }, `${x.short} ${barPct(fr[x.index])}`);
        })));
    };
    out.push(h('i', { class: 'sr-link', 'aria-hidden': 'true' }), node('first'));
    if (cur.side === 'reply') out.push(h('i', { class: 'sr-link', 'aria-hidden': 'true' }), node('reply'));
    out.push(h('div', { class: 'sr-end' }, 'End of line'));
    return h('aside', { class: 'sr-line', 'aria-label': 'Line' }, out);
  }

  return {
    el,
    flop: (r, req, side) => toggle('flop', () => openFlop(r, req, side)),
    showFlop: (r, req, side) => openFlop(r, req, side),
    turn: (path, side) => toggle('turn', () => openTurn(path, side)),
    river: (path, side) => toggle('river', () => openRiver(path, side)),
    file: openFile,
    /** The reports already on the page (Save Report's), without showing them. */
    seed(st) {
      if (st.flop && !flopRaw) { flopRaw = st.flop; request = st.request || null; }
      for (const [k, x] of Object.entries(st.turn || {})) if (x?.kind === 'turn' && Array.isArray(x.rows)) turns[k] = x;
      for (const [k, x] of Object.entries(st.river || {})) if (x?.kind === 'river' && Array.isArray(x.rows)) rivers[k] = x;
    },
    setFlop: (r, req) => { flopRaw = r; request = req; set = null; changed(); if (cur?.kind === 'flop') { cur.doc = flopDoc(); draw(); } },
    redraw,
    get open() { return cur?.kind || null; },
    close,
    dispose: () => { clearInterval(poll); },
  };
}

function secs(s) { if (!Number.isFinite(s)) return '–'; if (s < 60) return `${Math.round(s)}s`; const m = Math.floor(s / 60); return m >= 60 ? `${Math.floor(m / 60)}h ${m % 60}min` : `${m}:${String(Math.round(s % 60)).padStart(2, '0')}`; }
