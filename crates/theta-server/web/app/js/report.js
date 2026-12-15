// theta app: the flop report (operation postflop_report, as a job). The spot of the postflop form
// (pot, stack, ranges, model, rake) is solved on a set of flops with a small tree and low accuracy;
// the table gives OOP's first action and IP's reply to a check on each flop, and the averages
// overall and by texture (high card, paired, suits, connected), weighted by how many flops each
// stands for. Estimate first, then Run (progress per flop, the table fills as flops finish);
// reports are cached by the server; Export CSV; click a flop to put it on the board.
//
//   openReport({ spot, onPick(flop) })

import { decorate } from './actions.js';
import { h, clear, fmt, field, num, select, segmented, icon, ICONS, progressBar, runJob, store, toast } from './ui.js';
import { REASONS, COSTS } from './exploit.js';

/** Finished reports of this page visit, for Compare (newest first). */
const DONE = [];

const SMALL_TREE = { flop: { bet: '33,75', raise: '' }, turn: { bet: '75', raise: '' }, river: { bet: '75', raise: '' } };

export function openReport({ spot, onPick }) {
  const pref = store.get('report.settings', { flops: 'quick', tree: 'small', accuracy: 1.5, iterations: 300 });
  const d = h('dialog', { class: 'dlg', style: { width: 'min(1080px, calc(100vw - 32px))' } });
  const bodyEl = h('div', { class: 'dlg-body rp' });
  let job = null;
  const close = () => { job?.cancel(); d.close(); d.remove(); };
  d.append(h('header', null, h('h2', null, 'Flop report'), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))), bodyEl);
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();

  const flopsSel = select([['quick', 'Quick: 13 flops, one per texture'], ['flops44', '44 flops standing for all 22100'], ['subset47', '47 flops (a subset of the 1755)'], ['subset95', '95 flops'], ['subset184', '184 flops'], ['flops1755', 'All 1755 distinct flops (long)']], pref.flops, (v) => { pref.flops = v; saveP(); });
  const treeSel = select([['small', 'Small tree: flop 33/75%, turn and river 75%, no raises'], ['form', 'The bet sizes of the form']], pref.tree, (v) => { pref.tree = v; saveP(); });
  const accIn = num(pref.accuracy, { min: 0.1, step: 0.5, onInput: (v) => { pref.accuracy = v; saveP(); } });
  const itIn = num(pref.iterations, { min: 10, step: 50, onInput: (v) => { pref.iterations = v; saveP(); } });
  const estEl = h('p', { class: 'small muted' });
  const pb = progressBar();
  pb.el.hidden = true;
  const results = h('div', { class: 'rp-results' });
  const runBtn = h('button', { type: 'button', class: 'btn primary' }, 'Run report');
  const stopBtn = h('button', { type: 'button', class: 'btn', hidden: true }, 'Stop');
  const estBtn = h('button', { type: 'button', class: 'btn' }, 'Estimate time');
  const whyBox = h('input', { type: 'checkbox', checked: !!pref.why });
  whyBox.addEventListener('change', () => { pref.why = whyBox.checked; saveP(); });
  const sizeBtn = h('button', { type: 'button', class: 'btn', title: 'Solve every flop once per candidate size of OOP\'s first bet (25, 33, 50, 75, 125%): the best size per flop and the sizes the solves cannot separate' }, 'Best size…');
  sizeBtn.addEventListener('click', () => bestSize());
  let groupBy = store.get('report.groupBy', 'texture');
  let compareWith = null;
  runBtn.addEventListener('click', () => start());
  stopBtn.addEventListener('click', () => job?.cancel());
  estBtn.addEventListener('click', () => estimate());
  function saveP() { store.set('report.settings', pref); }

  function args() {
    const s = { ...spot, accuracy: Number(pref.accuracy) || 1.5, max_iterations: Math.round(pref.iterations) || 300 };
    if (pref.tree === 'small') { s.bets = SMALL_TREE; s.cap = 2; }
    delete s.threads;
    return { spot: s, flops: pref.flops, ...(pref.why ? { why: true } : {}) };
  }

  clear(bodyEl,
    h('p', { class: 'small muted' }, `Pot ${fmt.bb(spot.pot)} bb, stack ${fmt.bb(spot.stack)} bb, the ranges and model of the postflop form. Each flop is solved in turn with all threads; one tree in memory at a time.`),
    h('div', { class: 'grid4 rp-form' }, field('Flops', flopsSel), field('Tree', treeSel), field('Accuracy (% pot)', accIn), field('Max iterations', itIn)),
    h('label', { class: 'chk small', title: 'On every flop, also split why each kind of hand bets (value, bluff, denial, draw) at OOP\'s first decision and IP\'s after a check; adds a split per flop' }, whyBox, ' Explain the bets (WHY)'),
    h('div', { class: 'row', style: { alignItems: 'center' } }, estBtn, runBtn, sizeBtn, stopBtn, estEl),
    pb.el, results);

  async function estimate() {
    estEl.textContent = 'Building the first flop\'s tree and timing a few iterations…';
    try {
      const r = await runJob('postflop_report', { ...args(), estimate_only: true }).promise;
      estEl.textContent = r.cached ? 'This report is in the cache: Run shows it at once.' : `${r.flops} flops · about ${fmtSec(r.per_flop_seconds)} each · ${fmtSec(r.total_seconds)} in all · ${fmt.num((r.memory_bytes || 0) / 1e6, 0)} MB per tree${r.fits_in_memory === false ? ' · does NOT fit in memory' : ''}`;
    } catch (e) { estEl.textContent = e.message; }
  }

  async function start() {
    if (job) return;
    runBtn.disabled = true; estBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(0, 'Starting…');
    job = runJob('postflop_report', args(), (p) => {
      pb.set(p.fraction ?? null, `${p.status || ''}${p.elapsed_s != null ? ` · ${fmtSec(p.elapsed_s)}` : ''}${Number.isFinite(p.remaining_s) ? ` · ~${fmtSec(p.remaining_s)} left` : ''}`);
      if (p.partial?.length) drawResults({ flops: p.partial, partial: true });
    });
    try {
      const r = await job.promise;
      if (!r.cancelled) { DONE.unshift({ label: `${new Date().toLocaleTimeString()} · ${r.flops?.length} flops · pot ${fmt.bb(r.spot?.pot)} stack ${fmt.bb(r.spot?.stack)}`, report: r }); DONE.length = Math.min(DONE.length, 8); }
      drawResults(r);
      if (r.cancelled) toast('Stopped: the flops done so far');
      else toast(r.cached ? 'From the cache' : `Report done in ${fmtSec(r.seconds)}`);
    } catch (e) { toast(e.message, 'error'); } finally {
      job = null; runBtn.disabled = false; estBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
    }
  }

  async function bestSize() {
    if (job) return;
    const a = args();
    runBtn.disabled = true; estBtn.disabled = true; sizeBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(0, 'Best size: starting…');
    job = runJob('postflop_best_size', { spot: a.spot, flops: a.flops }, (p) => pb.set(p.fraction ?? null, p.status || ''));
    try {
      const r = await job.promise;
      const sizes = r.sizes || [];
      clear(results,
        h('h3', { class: 'sec-t' }, `Best size of ${String(r.player).toUpperCase()}'s first flop bet`),
        h('div', { class: 'row', style: { gap: '16px', flexWrap: 'wrap' } },
          h('dl', { class: 'kv' }, (r.best_mix || []).flatMap((m) => [h('dt', null, `${m.size}% best on`), h('dd', null, fmt.pct1(m.share))])),
          h('dl', { class: 'kv' }, (r.one_size || []).flatMap((m) => [h('dt', null, `Always ${m.size}% loses`), h('dd', null, `${fmt.num(m.ev_loss, 3)} bb a hand`)]))),
        h('p', { class: 'small muted' }, `${r.unseparable} of ${r.flops?.length} flops: two or more sizes within the solves' combined exploitability (marked ≈): the solves cannot separate them.`),
        h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
          h('thead', null, h('tr', null, h('th', null, 'Flop'), h('th', { class: 'num' }, 'Best'), sizes.map((sz) => h('th', { class: 'num' }, `${sz}%`)))),
          h('tbody', null, (r.flops || []).map((x) => h('tr', null, h('td', { class: 'mono' }, x.flop), h('td', { class: 'num' }, `${x.best}%`),
            sizes.map((sz) => { const e = x.sizes.find((y) => y.size === sz); const tie = x.tie.includes(sz); return h('td', { class: `num${sz === x.best ? ' rp-best' : ''}`, title: e ? `EV ${fmt.num(e.ev, 3)} (±${fmt.num(e.exploitability, 3)})` : '' }, e ? `${tie && sz !== x.best ? '≈ ' : ''}${fmt.signed(e.ev - x.best_ev, 2)}` : '–'); })))))));
    } catch (e) { toast(e.message, 'error'); } finally {
      job = null; runBtn.disabled = false; estBtn.disabled = false; sizeBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
    }
  }

  let sortKey = null;
  let sortDir = -1;
  let last = null;
  function drawResults(r) {
    last = r;
    const rows = r.flops || [];
    // Action columns from the rows (the same sizes on every flop).
    const keysOf = (get) => { const out = []; for (const x of rows) for (const a of get(x) || []) if (!out.some((o) => o.key === a.key)) out.push({ key: a.key, label: a.label }); return out; };
    const oopKeys = keysOf((x) => x.oop.actions);
    const ipKeys = keysOf((x) => x.ip.actions_after_check);
    const deco = (keys) => decorate(keys.map((k) => ({ ...k, kind: k.key === 'allin' ? 'allin' : k.key.startsWith('bet') ? 'bet' : k.key.startsWith('raise') ? 'raise' : k.key, size: Number(k.key.split(' ')[1]) || 1e9 })));
    const dOop = deco(oopKeys);
    const dIp = deco(ipKeys);
    const freq = (list, key) => list?.find((a) => a.key === key)?.frequency ?? 0;
    const bar = (list, dd) => h('span', { class: 'st-strat', title: dd.map((a) => `${a.label} ${fmt.pct(freq(list, a.key))}`).join(' · ') }, dd.map((a) => h('span', { style: { width: `${freq(list, a.key) * 100}%`, background: a.color } })));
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
      if (sortKey.startsWith('o:')) return freq(x.oop.actions, sortKey.slice(2));
      return freq(x.ip.actions_after_check, sortKey.slice(2));
    };
    const sorted = sortKey ? [...rows].sort((a, b) => (sortKey === 'flop' ? sortDir * String(a.flop).localeCompare(String(b.flop)) : sortDir * (val(a) - val(b)))) : rows;
    const th = (key, label, cls = 'num') => { const t = h('th', { class: `${cls} sortable`, 'aria-sort': sortKey === key ? (sortDir < 0 ? 'descending' : 'ascending') : null, tabindex: 0 }, label); t.addEventListener('click', () => { if (sortKey === key) sortDir = -sortDir; else { sortKey = key; sortDir = -1; } drawResults(last); }); return t; };
    const flopTable = h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, th('flop', 'Flop', ''), h('th', null, 'Texture'), th('w', 'Weight'), th('eq', 'OOP eq'), h('th', null, 'OOP'), dOop.map((a) => th(`o:${a.key}`, h('span', { class: 'sw', style: { background: a.color }, title: a.label }))), h('th', null, 'IP after check'), dIp.map((a) => th(`i:${a.key}`, h('span', { class: 'sw', style: { background: a.color }, title: a.label }))))),
      h('tbody', null, sorted.map((x) => {
        const tr = h('tr', { class: 'st-row', tabindex: 0, title: 'Put this flop on the board' },
          h('td', { class: 'mono' }, x.flop), h('td', { class: 'small muted' }, textureText(x.texture)), h('td', { class: 'num' }, fmt.num(x.weight, 0)), h('td', { class: 'num' }, fmt.pct1(x.oop.equity)),
          h('td', { class: 'rp-barcell' }, bar(x.oop.actions, dOop)), dOop.map((a) => h('td', { class: 'num' }, fmt.pct(freq(x.oop.actions, a.key)))),
          h('td', { class: 'rp-barcell' }, bar(x.ip.actions_after_check, dIp)), dIp.map((a) => h('td', { class: 'num' }, fmt.pct(freq(x.ip.actions_after_check, a.key)))));
        tr.addEventListener('click', () => { onPick?.(x.flop); close(); });
        return tr;
      })));
    const csvBtn = h('button', { type: 'button', class: 'btn sm ghost' }, icon(ICONS.download), h('span', null, 'CSV'));
    csvBtn.addEventListener('click', () => exportCsv(rows, oopKeys, ipKeys, freq));
    clear(results,
      h('div', { class: 'row', style: { alignItems: 'center', justifyContent: 'space-between' } }, h('div', null, legend(dOop, 'OOP'), legend(dIp, 'IP after a check')), csvBtn),
      agg ? h('div', { class: 'row', style: { alignItems: 'center', gap: '8px' } },
        segmented([['texture', 'By texture'], ['class', 'By hand class'], ...(agg.why?.oop || agg.why?.ip_after_check ? [['why', 'Why']] : [])], groupBy, (v) => { groupBy = v; store.set('report.groupBy', v); drawResults(last); }, { label: 'Group by', small: true }),
        DONE.filter((d) => d.report !== r).length ? h('label', { class: 'small muted row', style: { alignItems: 'center', gap: '4px' } }, 'Compare with', select([['', 'none'], ...DONE.filter((d) => d.report !== r).map((d, i) => [String(i), d.label])], compareWith == null ? '' : String(compareWith), (v) => { compareWith = v === '' ? null : Number(v); drawResults(last); })) : null) : null,
      groupBy === 'why' && agg?.why ? whyTables(agg.why) : sumTable ? [h('h3', { class: 'sec-t' }, groupBy === 'class' ? 'By hand class (weighted over the flops)' : 'By texture (weighted)'), h('div', { class: 'rp-scroll' }, sumTable)] : h('p', { class: 'small muted' }, `${rows.length} flops done…`),
      agg && compareWith != null ? compareTable(r, DONE.filter((d) => d.report !== r)[compareWith]?.report) : null,
      h('h3', { class: 'sec-t' }, `Every flop (${rows.length})`), h('div', { class: 'rp-scroll' }, flopTable),
      r.partial ? null : h('p', { class: 'small faint' }, `Accuracy ${fmt.num(r.spot?.accuracy, 1)}% of the pot, at most ${r.spot?.max_iterations} iterations per flop; ${r.cached ? 'from the cache' : `${fmtSec(r.seconds)}`}. Small trees and low accuracy: frequencies within a few points of a full solve; solve a flop for its details.`));
  }
}

/** WHY over the flops: per kind of hand, its share, how often it bets and what a bet gains per betting combo. */
function whyTables(why) {
  const table = (w, who) => {
    if (!w) return null;
    const lines = w.lines || [];
    let max = 1e-9;
    for (const l of lines) { const p = l.bet_parts || {}; max = Math.max(max, REASONS.reduce((s, q) => s + Math.max(0, p[q.key] ?? 0), 0), COSTS.reduce((s, q) => s - Math.min(0, p[q.key] ?? 0), 0)); }
    return [h('h3', { class: 'sec-t' }, `Why ${who} bets (${w.flops} flops; per betting combo, % of the pot)`),
      h('div', { class: 'why-key small' }, REASONS.map((q) => h('span', { title: q.tip }, h('span', { class: 'sw', style: { background: q.color } }), q.label)), h('span', null, h('span', { class: 'sw', style: { background: 'var(--text-3)' } }), 'Costs')),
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
  const betShare = (list) => (list || []).filter((x) => /^(bet|raise|allin)/.test(x.key)).reduce((s, x) => s + (x.frequency ?? 0), 0);
  const both = (a.flops || []).map((x) => [x, (b.flops || []).find((y) => y.flop === x.flop)]).filter(([, y]) => y);
  if (!both.length) return h('p', { class: 'small muted' }, 'The two reports have no flop in common.');
  const potA = a.spot?.pot || 1;
  const potB = b.spot?.pot || 1;
  let wsum = 0; let d1 = 0; let d2 = 0;
  const rows = both.map(([x, y]) => {
    const o = betShare(y.oop.actions) - betShare(x.oop.actions);
    const i = betShare(y.ip.actions_after_check) - betShare(x.ip.actions_after_check);
    const ev = (y.oop.ev ?? 0) / potB - (x.oop.ev ?? 0) / potA;
    wsum += x.weight; d1 += x.weight * o; d2 += x.weight * i;
    return h('tr', null, h('td', { class: 'mono' }, x.flop), h('td', { class: 'num' }, fmt.pct(betShare(x.oop.actions))), h('td', { class: 'num' }, fmt.pct(betShare(y.oop.actions))), h('td', { class: 'num' }, fmt.signed(o * 100, 1)),
      h('td', { class: 'num' }, fmt.pct(betShare(x.ip.actions_after_check))), h('td', { class: 'num' }, fmt.pct(betShare(y.ip.actions_after_check))), h('td', { class: 'num' }, fmt.signed(i * 100, 1)), h('td', { class: 'num' }, fmt.signed(ev * 100, 2)));
  });
  return [h('h3', { class: 'sec-t' }, `Compared with the other report (${both.length} flops in common; on average OOP bets ${fmt.signed((d1 / wsum) * 100, 1)} points, IP after a check ${fmt.signed((d2 / wsum) * 100, 1)})`),
    h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Flop'), h('th', { class: 'num' }, 'OOP bets'), h('th', { class: 'num' }, 'other'), h('th', { class: 'num' }, 'pts'), h('th', { class: 'num' }, 'IP bets'), h('th', { class: 'num' }, 'other'), h('th', { class: 'num' }, 'pts'), h('th', { class: 'num', title: 'OOP\'s EV as a share of the pot, other minus this' }, 'OOP EV % pot'))),
      h('tbody', null, rows)))];
}

function textureText(t) {
  if (!t) return '';
  return [t.high === '9 or lower' ? 'low' : `${t.high}-high`, t.pairing === 'unpaired' ? null : t.pairing, t.suits, t.connected ? 'connected' : null].filter(Boolean).join(', ');
}

function exportCsv(rows, oopKeys, ipKeys, freq) {
  const head = ['flop', 'weight', 'high', 'pairing', 'suits', 'connected', 'oop_equity', 'ip_equity', ...oopKeys.map((k) => `oop ${k.label}`), ...ipKeys.map((k) => `ip after check ${k.label}`)];
  const lines = [head.join(',')].concat(rows.map((x) => [x.flop, x.weight, x.texture?.high, x.texture?.pairing, x.texture?.suits, x.texture?.connected, x.oop.equity, x.ip.equity,
    ...oopKeys.map((k) => freq(x.oop.actions, k.key)), ...ipKeys.map((k) => freq(x.ip.actions_after_check, k.key))].join(',')));
  const a = h('a', { href: URL.createObjectURL(new Blob([`${lines.join('\n')}\n`], { type: 'text/csv' })), download: 'theta-flop-report.csv' });
  document.body.append(a); a.click(); a.remove();
}

function fmtSec(s) { if (!Number.isFinite(s)) return '–'; if (s < 60) return `${Math.round(s)} s`; const m = Math.floor(s / 60); return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m}:${String(Math.round(s % 60)).padStart(2, '0')}`; }

