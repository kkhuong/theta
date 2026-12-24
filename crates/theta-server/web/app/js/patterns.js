// theta app: "Patterns" of the flop report (operation postflop_patterns, as a job): where each player bets most and least, in
// sentences, and a table of every kind of flop; a kind opens its turn cards, a kind of turn card its river cards. The spot,
// the flops and the sizes are the report's (the same solves, from the same cache).
//
//   openPatterns({ args, pos })   args: postflop_report's arguments; pos { oop, ip } the positions, if known
import { h, clear, fmt, icon, ICONS, progressBar, runJob, store, toast } from './ui.js';
import { advancedSection } from './advanced.js';
import { isChanged } from './advancedmodel.js';
import { PATTERN_GROUPS, PATTERN_SETTINGS, actionName, crumbs, patternArgs, patternRows } from './patternsmodel.js';

export function openPatterns({ args, pos = {} }) {
  const more = store.get('report.patterns', {});
  const answers = {};
  let at = {};
  let job = null;
  const levelOf = (x) => (x.turnClass ? 'river' : x.flopClass ? 'turn' : 'flop');
  const close = () => { job?.cancel(); d.close(); d.remove(); };
  const body = h('div', { class: 'dlg-body rp' });
  const d = h('dialog', { class: 'dlg', style: { width: 'min(1080px, calc(100vw - 32px))' } },
    h('header', null, h('h2', null, 'Patterns'), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: close }, icon(ICONS.close))), body);
  d.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  document.body.append(d);
  d.showModal();
  const nav = h('nav', { class: 'row pt-crumbs', 'aria-label': 'Where' });
  const pb = progressBar();
  pb.el.hidden = true;
  const runBtn = h('button', { type: 'button', class: 'btn primary', onclick: () => solve(at) }, 'Find patterns');
  const stopBtn = h('button', { type: 'button', class: 'btn', hidden: true, onclick: () => job?.cancel() }, 'STOP');
  const out = h('div', { class: 'rp-results' });
  const adv = advancedSection({ id: 'patterns', settings: PATTERN_SETTINGS, groups: PATTERN_GROUPS, form: () => ({ ...more, level: levelOf(at) }),
    onChange: (k, v) => { more[k] = v; if (!isChanged(PATTERN_SETTINGS.find((s) => s.key === k), more)) delete more[k]; store.set('report.patterns', more); } });
  clear(body,
    h('p', { class: 'small muted' }, `The report's flops, sizes and accuracy; flops it solved before are read again${args.villain_model ? '. Without the player model' : ''}.`),
    nav, adv.el, h('div', { class: 'row' }, runBtn, stopBtn), pb.el, out);
  draw();

  function draw() {
    const level = levelOf(at);
    clear(nav, crumbs(at, answers).map(([name, to], i, all) => [i ? h('span', { class: 'faint', 'aria-hidden': 'true' }, '›') : null,
      i === all.length - 1 ? h('b', null, name) : h('button', { type: 'button', class: 'btn ghost sm', onclick: () => { if (job) return; at = to; draw(); } }, name)]));
    adv.refresh();
    const r = answers[level];
    runBtn.textContent = r ? 'Solve again with these settings' : { flop: 'Find patterns', turn: 'Solve the turn cards', river: 'Solve the river cards' }[level];
    clear(out, r ? result(r, level) : null);
  }
  async function solve(to) {
    if (job) return;
    const level = levelOf(to);
    let ask;
    try { ask = patternArgs(args, to, more); } catch (e) { toast(e.message, 'error'); if (e.arg) adv.show(e.arg); return; }
    at = to;
    delete answers[level];
    if (level !== 'river') delete answers.river;
    if (level === 'flop') delete answers.turn;
    draw();
    runBtn.disabled = true; stopBtn.hidden = false; pb.el.hidden = false;
    pb.set(null, 'Starting…');
    job = runJob('postflop_patterns', ask, (p) => pb.set(p.fraction ?? null, p.status || ''));
    try {
      const r = await job.promise;
      if (r.cancelled) toast('Stopped: from the flops done so far');
      answers[level] = r;
    } catch (e) { toast(e.message, 'error'); } finally { job = null; runBtn.disabled = false; stopBtn.hidden = true; pb.el.hidden = true; }
    if (d.isConnected) draw();
  }

  function result(r, level) {
    const next = level === 'flop' ? (c) => ({ flopClass: c }) : level === 'turn' ? (c) => ({ flopClass: at.flopClass, turnClass: c }) : null;
    const rows = patternRows(r);
    const who = { oop: `OOP${pos.oop ? ` (${pos.oop})` : ''}`, ip: `IP after a check${pos.ip ? ` (${pos.ip})` : ''}` };
    const pct = (x) => (x == null ? '–' : fmt.pct(x));
    const open = (c) => solve(next(c));
    return [
      h('h3', { class: 'sec-t' }, 'Where they differ most from the average'),
      (r.patterns || []).length ? h('ul', { class: 'pt-list' }, r.patterns.slice(0, 12).map((p) => h('li', null, p.text))) : h('p', { class: 'small muted' }, 'No kind stands out: too few flops, or they play alike.'),
      h('h3', { class: 'sec-t' }, { flop: 'By kind of flop', turn: 'By turn card', river: 'By river card' }[level]),
      next ? h('p', { class: 'small muted' }, level === 'flop' ? 'A kind opens its turn cards (its flops are solved in full, which takes longer than the report).' : 'A kind opens its river cards.') : null,
      h('div', { class: 'rp-scroll' }, h('table', { class: 'tbl rp-tbl' },
        h('thead', null,
          h('tr', null, h('td', { colspan: 3 }), h('th', { colspan: r.actions.oop.length, scope: 'colgroup' }, who.oop), h('th', { colspan: r.actions.ip.length, scope: 'colgroup' }, who.ip), h('th', { colspan: 2, scope: 'colgroup' }, 'EQR')),
          h('tr', null, h('th', null, level === 'flop' ? 'Flops' : 'Card'), h('th', { class: 'num' }, 'Flops'), h('th', { class: 'num' }, 'Share'), r.actions.oop.map((k) => h('th', { class: 'num' }, actionName(k))), r.actions.ip.map((k) => h('th', { class: 'num' }, actionName(k))), h('th', { class: 'num' }, 'OOP'), h('th', { class: 'num' }, 'IP'))),
        h('tbody', null, rows.map((x, i) => h('tr', { class: i ? null : 'pt-all' },
          h('td', null, i && next ? h('button', { type: 'button', class: 'btn ghost sm', title: level === 'flop' ? 'Its turn cards' : 'Its river cards', onclick: () => open(x.class) }, x.name) : x.name),
          h('td', { class: 'num' }, x.flops), h('td', { class: 'num' }, pct(x.share)), x.oop.map((f) => h('td', { class: 'num' }, pct(f))), x.ip.map((f) => h('td', { class: 'num' }, pct(f))), h('td', { class: 'num' }, pct(x.eqr?.oop)), h('td', { class: 'num' }, pct(x.eqr?.ip))))))),
    ];
  }
}
