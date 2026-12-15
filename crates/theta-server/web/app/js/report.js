// theta app: the flop report (operation postflop_report, as a job). The spot of the postflop form
// (pot, stack, ranges, model, rake) is solved on a set of flops with a small tree and low accuracy;
// the table gives OOP's first action and IP's reply to a check on each flop, and the averages
// overall and by texture (high card, paired, suits, connected), weighted by how many flops each
// stands for. Estimate first, then Run (progress per flop, the table fills as flops finish);
// reports are cached by the server; Export CSV; click a flop to put it on the board.
//
//   openReport({ spot, onPick(flop) })

import { decorate } from './actions.js';
import { h, clear, fmt, field, num, select, icon, ICONS, progressBar, runJob, store, toast } from './ui.js';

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

  const flopsSel = select([['quick', 'Quick: 13 flops, one per texture'], ['flops44', 'Full: 44 flops standing for all 22100']], pref.flops, (v) => { pref.flops = v; saveP(); });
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
  runBtn.addEventListener('click', () => start());
  stopBtn.addEventListener('click', () => job?.cancel());
  estBtn.addEventListener('click', () => estimate());
  function saveP() { store.set('report.settings', pref); }

  function args() {
    const s = { ...spot, accuracy: Number(pref.accuracy) || 1.5, max_iterations: Math.round(pref.iterations) || 300 };
    if (pref.tree === 'small') { s.bets = SMALL_TREE; s.cap = 2; }
    delete s.threads;
    return { spot: s, flops: pref.flops };
  }

  clear(bodyEl,
    h('p', { class: 'small muted' }, `Pot ${fmt.bb(spot.pot)} bb, stack ${fmt.bb(spot.stack)} bb, the ranges and model of the postflop form. Each flop is solved in turn with all threads; one tree in memory at a time.`),
    h('div', { class: 'grid4 rp-form' }, field('Flops', flopsSel), field('Tree', treeSel), field('Accuracy (% pot)', accIn), field('Max iterations', itIn)),
    h('div', { class: 'row', style: { alignItems: 'center' } }, estBtn, runBtn, stopBtn, estEl),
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
      drawResults(r);
      if (r.cancelled) toast('Stopped: the flops done so far');
      else toast(r.cached ? 'From the cache' : `Report done in ${fmtSec(r.seconds)}`);
    } catch (e) { toast(e.message, 'error'); } finally {
      job = null; runBtn.disabled = false; estBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true;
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
    for (const g of agg?.groups || []) groupRows.push([g.by === 'high' ? (g.value === '9 or lower' ? 'Low (9 or lower)' : `${g.value}-high`) : g.by === 'connected' ? `Unpaired, ${g.value}` : cap(g.value), g.summary]);
    const asList = (vals, keys) => keys.map((k, i) => ({ key: k.key, frequency: vals?.[i] ?? 0 }));
    const sumTable = agg ? h('table', { class: 'tbl rp-tbl' },
      h('thead', null, h('tr', null, h('th', null, 'Texture'), h('th', { class: 'num' }, 'Flops'), h('th', { class: 'num' }, 'Weight'), h('th', { class: 'num' }, 'OOP eq'), h('th', null, 'OOP first action'), dOop.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))), h('th', null, 'IP after check'), dIp.map((a) => h('th', { class: 'num', title: a.label }, h('span', { class: 'sw', style: { background: a.color } }))))),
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
      sumTable ? [h('h3', { class: 'sec-t' }, 'By texture (weighted)'), h('div', { class: 'rp-scroll' }, sumTable)] : h('p', { class: 'small muted' }, `${rows.length} flops done…`),
      h('h3', { class: 'sec-t' }, `Every flop (${rows.length})`), h('div', { class: 'rp-scroll' }, flopTable),
      r.partial ? null : h('p', { class: 'small faint' }, `Accuracy ${fmt.num(r.spot?.accuracy, 1)}% of the pot, at most ${r.spot?.max_iterations} iterations per flop; ${r.cached ? 'from the cache' : `${fmtSec(r.seconds)}`}. Small trees and low accuracy: frequencies within a few points of a full solve; solve a flop for its details.`));
  }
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

