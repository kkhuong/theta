// theta app: the Sims screen for a solved postflop spot (simscreen.js): the adapter (postflop_node reads, the line's
// strip, the spot card) and the postflop panels: Runout hotness (postflop_turn_cards on the flop,
// postflop_river_cards on the turn), Equity (postflop_study's curves, both players' EV / EQ / EQR / combos), Hand (the class's mix,
// each action's frequency and EV, EV / EQ / EQR, each combo) and Insights (postflop_why for the class: value, bluff,
// denial, draw and the costs of each bet or raise against the check or call).
//
//   postflopSims({ handle, info, pos, model, edit, save, lock(path), quiz(node, path), flopReport, turnReport, riverReport, stop }) -> the sim screen
//   (stop() -> simsmodel.js stopLabel of the solve: Settled / Target on the spot card; bunching() -> postflopform.js
//   bunchingLabel: what the solve did about the folded players' cards)
//   (the reports, simsreport.js: flopReport(node) from the FLOP card or a flop decision's Report, turnReport(card) /
//   riverReport(card) from the TURN / RIVER card of a line that deals that card)

import { qualityNote, solvingOnNote } from './qualitynote.js';
import { run as runNow } from './api.js';
import { createFromHere } from './fromhere.js';
import { tryOtherSizes } from './othersizes.js';
import { h, clear, toast, kv, problemEl } from './ui.js';
import { partWords, classWhy, classHeading } from './whymodel.js';
import { slowQuestions, isGivenUp } from './slowquestions.js';
import { fitTablesIn } from './gridnumber.js';
import { createSimScreen, seg, handPanel, evText, pc1 } from './simscreen.js';
import { cardChip } from './strip.js';
import { postflopNode, postflopSteps, stripCards, isCard, amountUnit, bare, bb, pct, signed, cardText, CLASS_NAMES } from './simsmodel.js';
import { foldModel, potOdds, eqrNeeded, eqrOfCall } from './foldmodel.js';

const OOP_C = '#006FCF';
const IP_C = '#E07B00';

export function postflopSims({ handle, info, pos, model = 'chip', edit, save, lock, noLock = () => '', quiz, flopReport, turnReport, riverReport, stop = () => null, bunching = () => null, used = null, noSolveOn = () => '', onSolvedOn = () => {}, solveOn = null, solving = () => null }) {
  const ctx = { pos };
  const unit = model === 'icm' ? 'ICM' : 'cEV';
  // Under a payout model EVs are in the prizes' unit, not in big blinds.
  const ev2 = evText(model === 'icm' ? '' : 'bb');
  const diff = (x, d) => (model === 'icm' ? bare(signed(x, d)) : signed(x, d)); // an EV difference
  const runoutCache = new Map();
  const studyCache = new Map();
  const bestCache = new Map();
  const slow = slowQuestions();
  /** @type {typeof runNow} */
  const run = (...question) => slow.before(() => runNow(...question));
  const fromHere = createFromHere({
    handle, off: noSolveOn, before: slow.before,
    onSolved: async (answer) => {
      if (answer.ending === 'put_in') { slow.forget(); for (const cache of [runoutCache, studyCache, bestCache]) cache.clear(); }
      onSolvedOn(answer);
      await screen.reread();
    },
  });

  const adapter = {
    root: () => 'r:0',
    child: (path, token) => `${path}:${token}`,
    stepOf: (path) => postflopSteps(path).slice(-1)[0] || null,
    prefixes(path) {
      const steps = postflopSteps(path);
      const out = ['r:0'];
      for (let i = 0; i < steps.length; i++) out.push(`r:0:${steps.slice(0, i + 1).join(':')}`);
      return out;
    },
    node: async (path) => postflopNode(await run('postflop_node', { handle, line: path, hands: true }), ctx),
    strip(line, cur) {
      // A chance node's pot: the pot of the decision before it with the call put in.
      const withPots = line.map((s, i) => {
        if (s.node.type !== 'chance' || i === 0) return s;
        const p = line[i - 1].node;
        return { ...s, pot: p.pot + (p.toCall || 0) };
      });
      const cards = stripCards(withPots, { cur });
      // The street card of the first street holds the spot's flop (or turn) cards.
      return cards;
    },
    spot: () => ({
      title: `${pos.ip} vs ${pos.oop} ${bb(info.stack)}`,
      sub: [['Pot', bb(info.pot)], ['SPR', String(Math.round((info.stack / info.pot) * 10) / 10)]],
      sub2: info.name || '',
      tag: unit, tagTip: model === 'icm' ? 'ICM solve' : 'Chip EV solve',
      stop: stop(),
      bunching: bunching(), used,
    }),
    edit,
    note: (node) => {
      const stopIt = solving();
      if (stopIt) return solvingOnNote(stopIt);
      // (A decision says it itself, with what can be done there; the first one is the whole hand's.)
      const first = node?.type === 'decision' && node.path === 'r:0' ? qualityNote(node.raw.quality, { help: noSolveOn() ? null : solveOn }) : null;
      const here = fromHere.note(node);
      return first ? h('div', null, first, here) : here;
    },
    save,
    cardTools: (n) => (n?.type === 'decision' ? [
      { label: 'Lock', title: 'Give this decision a strategy of your own, and solve the rest again', run: () => lock(n.path), off: noLock() },
      { label: 'Edit', title: 'Change the sizes or the spot, solve again', run: () => edit() },
      { label: 'Quiz', title: 'A hand from this range: you choose, the solver grades (Q)', key: 'q', run: () => quiz(n.raw, n.path) },
      { label: 'Try a size', title: 'Other bet sizes at this decision, without solving the hand again', run: () => tryOtherSizes({ handle, node: n, amount: ev2, before: slow.before }), off: noSolveOn() },
      ...(n.street === 'flop' && flopReport ? [{ label: 'Report', title: 'This decision on every flop', run: () => flopReport(n) }] : []),
    ] : []),
    streetTools: (c) => (c.street === 'FLOP' && c.first && flopReport ? [{ label: 'Report', title: 'Every flop after this preflop line', run: () => flopReport() }]
      : c.street === 'TURN' && !c.first && turnReport ? [{ label: 'Report', title: 'Every turn card after this line', run: () => turnReport(c) }]
        : c.street === 'RIVER' && !c.first && riverReport ? [{ label: 'Report', title: 'Every river card after this line', run: () => riverReport(c) }] : []),
    panels: [
      { id: 'hand', title: 'Hand', column: 'side', draw: (c) => handPanel(c, { ev: ev2 }) },
      { id: 'runouts', title: 'Runout hotness', tab: 'Runouts', column: 'mid', when: (n) => n.type === 'decision' && n.street !== 'river', draw: (c) => runoutPanel(c) },
      { id: 'equity', title: 'Equity', column: 'mid', when: (n) => n.type === 'decision', draw: (c) => equityPanel(c) },
      { id: 'insights', title: 'Insights', column: 'side', when: (n) => n.type === 'decision', draw: (c) => insightsPanel(c) },
    ],
  };

  // ---------- Runout hotness ----------

  /** The line where the street closes from this decision: the call, the check behind, or both checks. */
  function closing(n) {
    const call = n.actions.find((a) => a.kind === 'call');
    const check = n.actions.find((a) => a.kind === 'check');
    if (n.toCall > 0 && call) return { path: `${n.path}:${call.token}`, text: `If ${n.actor} calls` };
    if (check && n.actorKey === 'ip') return { path: `${n.path}:${check.token}`, text: `If ${n.actor} checks behind` };
    if (check) return { path: `${n.path}:${check.token}:c`, text: 'If both check' };
    return null;
  }
  async function runouts(close, n, wanted) {
    const key = close.path;
    if (runoutCache.has(key)) return runoutCache.get(key);
    const p = (async () => {
      const r = await slow.ask(n.street === 'flop' ? 'postflop_turn_cards' : 'postflop_river_cards', close.path, { handle, line: close.path }, wanted);
      const first = r.player === 'OOP' ? 'oop' : 'ip';
      const cards = r.cards.filter((c) => c.actions);
      return { first, cards: cards.map((c) => ({ card: c.card, pot: c.pot, ev: { [first]: c.ev, [first === 'oop' ? 'ip' : 'oop']: c.other_ev ?? null }, equity: c.equity, actions: c.actions })) };
    })();
    runoutCache.set(key, p);
    p.catch(() => runoutCache.delete(key));
    return p;
  }
  let runoutBy = 'first';
  let runoutCard = null;
  function runoutPanel(c) {
    const n = c.node;
    const close = closing(n);
    const next = n.street === 'flop' ? 'turn' : 'river';
    const body = h('div', { class: 'sm-pbody' });
    const head = h('div', { class: 'sm-ph' }, h('div', null, h('h2', null, 'Runout hotness'), h('div', { class: 'sm-psub' }, close ? close.text : 'The street does not close here')),
      n.street === 'flop' && turnReport ? h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => turnReport({ path: close?.path }) }, 'Full report') : null);
    if (!close) return h('div', null, head);
    body.append(h('p', { class: 'sm-note' }, `Reading every ${next} card…`));
    const onScreen = () => c.screen.node?.type === 'decision' && closing(c.screen.node)?.path === close.path;
    runouts(close, n, onScreen).then((r) => {
      const firstPos = pos[r.first];
      const otherKey = r.first === 'oop' ? 'ip' : 'oop';
      const betFreq = (x) => (x.actions || []).filter((a) => /bet|raise|allin/i.test(a.key || '') || /^Bet|^Raise|^All/i.test(a.label || '')).reduce((s, a) => s + (a.frequency || 0), 0);
      const metric = (x) => (runoutBy === 'first' ? x.ev[r.first] : runoutBy === 'other' ? x.ev[otherKey] : betFreq(x));
      const vals = r.cards.map(metric).filter(Number.isFinite);
      const avg = vals.reduce((s, v) => s + v, 0) / Math.max(1, vals.length);
      const spread = Math.max(1e-9, ...vals.map((v) => Math.abs(v - avg)));
      const byCard = new Map(r.cards.map((x) => [x.card, x]));
      if (!runoutCard || !byCard.has(runoutCard)) runoutCard = r.cards[0]?.card || null;
      const RK = 'AKQJT98765432';
      const boardSet = new Set(n.board);
      const grid = h('div', { class: 'sm-runs' }, ['s', 'h', 'd', 'c'].flatMap((s) => [...RK].map((rk) => {
        const id = rk + s;
        const x = byCard.get(id);
        const ct = cardText(id);
        if (!x) return h('span', { class: 'sm-run sm-run-dead', title: boardSet.has(id) ? `${ct.t} is on the board` : `${ct.t} cannot come` }, ct.t);
        const t = (metric(x) - avg) / spread; // -1 worse .. +1 better for the coloured player
        const bg = diverge(runoutBy === 'other' ? t : t);
        const b = h('button', { type: 'button', class: `sm-run${id === runoutCard ? ' on' : ''}`, style: { background: bg, color: runInk(bg, ct.color) }, 'aria-label': `${next} ${ct.t}`, title: `${ct.t}: EV ${ev2(x.ev.oop)} / ${ev2(x.ev.ip)} (${pos.oop} / ${pos.ip})` }, ct.t);
        b.addEventListener('click', () => { runoutCard = id; c.screen.refresh(); });
        b.addEventListener('dblclick', () => c.open(`${close.path}:${id}`));
        return b;
      })));
      const x = byCard.get(runoutCard);
      const acts = (x?.actions || []).slice().sort((a, b2) => (b2.frequency || 0) - (a.frequency || 0));
      const detail = x ? h('div', { class: 'sm-run-d' },
        h('div', { class: 'sm-run-dh' }, h('b', null, `${next === 'turn' ? 'Turn' : 'River'} `, cardChip(runoutCard, 'sm-card sm-card-s')), h('span', null, `EV ${ev2(x.ev.oop)} / ${ev2(x.ev.ip)}`)),
        h('div', null, `${firstPos} ${acts.map((a) => `${verb(a)} at ${pct(a.frequency)} frequency`).join(', ')}${x.equity != null ? `, EQ ${pc1(x.equity)}` : ''}`),
        h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => c.open(`${close.path}:${runoutCard}`) }, `Go to the ${next} ${cardText(runoutCard).t}`)) : null;
      clear(body,
        seg([['first', `${firstPos} EV`], ['other', `${pos[otherKey]} EV`], ['bets', `${firstPos} bets`]], runoutBy, (v) => { runoutBy = v; c.screen.refresh(); }, { label: 'Colour cards by' }),
        grid,
        h('div', { class: 'sm-runkey' }, h('span', null, `worse for ${runoutBy === 'other' ? pos[otherKey] : firstPos}`), h('span', { class: 'sm-runkey-bar', 'aria-hidden': 'true' }), h('span', null, 'better')),
        detail);
    }).catch((e) => { if (!isGivenUp(e)) clear(body, problemEl(e, { small: true })); });
    return h('div', null, head, body);
  }

  // ---------- Equity ----------

  let hover = null;
  function equityPanel(c) {
    const n = c.node;
    const body = h('div', { class: 'sm-pbody' }, h('p', { class: 'sm-note' }, 'Reading the equity…'));
    const key = n.path;
    if (!studyCache.has(key)) studyCache.set(key, run('postflop_study', { handle, line: n.path }).catch((e) => { studyCache.delete(key); throw e; }));
    studyCache.get(key).then((r) => {
      clear(body, curves(r, c), valuesTable(n));
      fitTablesIn(body);
    }).catch((e) => clear(body, problemEl(e, { small: true })));
    return h('div', null, h('div', { class: 'sm-ph' }, h('h2', null, 'Equity'), h('div', { class: 'sm-keys' }, h('span', null, h('i', { style: { background: OOP_C } }), pos.oop), h('span', null, h('i', { style: { background: IP_C } }), pos.ip))), body);
  }
  function curves(r, c) {
    const W = 340, H = 120, X0 = 26, X1 = 336, Y0 = 112, Y1 = 6;
    const px = (s) => X0 + (X1 - X0) * s;
    const py = (e) => Y0 - (Y0 - Y1) * e;
    const ns = 'http://www.w3.org/2000/svg';
    const svg = (tag, attrs) => { const e = document.createElementNS(ns, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); return e; };
    // Each player's combos sorted by equity, best first (postflop_study's curve: x = the share of the range so far).
    const rows = (key) => {
      const pts = r.players?.[key]?.curve || [];
      const tot = pts.reduce((s, p) => s + p.weight, 0) || 1;
      let cum = 0;
      return pts.map((p) => { const a = cum / tot; cum += p.weight; return { ...p, a, b: cum / tot }; });
    };
    const R = { oop: rows('oop'), ip: rows('ip') };
    const step = (list) => list.map((p) => `${px(p.a).toFixed(1)},${py(p.equity).toFixed(1)} ${px(p.b).toFixed(1)},${py(p.equity).toFixed(1)}`).join(' ');
    const s = svg('svg', { viewBox: `0 0 ${W} ${H + 14}`, class: 'sm-eq', role: 'img', 'aria-label': `Equity of every combo, ${pos.oop} and ${pos.ip}` });
    for (const y of [0, 0.5, 1]) {
      s.append(svg('line', { x1: X0, x2: X1, y1: py(y), y2: py(y), stroke: '#E4E4E4', 'stroke-width': 1 }));
      const t = svg('text', { x: X0 - 4, y: py(y) + 3, 'text-anchor': 'end', 'font-size': 9, fill: '#8A8A8A' }); t.textContent = String(y * 100); s.append(t);
    }
    s.append(svg('polyline', { points: step(R.oop), fill: 'none', stroke: OOP_C, 'stroke-width': 1.6 }));
    s.append(svg('polyline', { points: step(R.ip), fill: 'none', stroke: IP_C, 'stroke-width': 1.6 }));
    const hov = svg('g', {});
    s.append(hov);
    const at = (list, share) => list.find((p) => p.b >= share) || list[list.length - 1];
    s.addEventListener('mousemove', (e) => {
      const box = s.getBoundingClientRect();
      const share = ((e.clientX - box.left) / box.width * W - X0) / (X1 - X0);
      while (hov.firstChild) hov.firstChild.remove();
      if (share < 0 || share > 1) return;
      const x = px(share);
      hov.append(svg('line', { x1: x, x2: x, y1: Y1, y2: Y0, stroke: '#00175A', 'stroke-width': 0.6, 'stroke-dasharray': '2 2' }));
      const lines = [];
      for (const [key, col] of [['oop', OOP_C], ['ip', IP_C]]) {
        const p = at(R[key], share);
        if (!p) continue;
        hov.append(svg('circle', { cx: x, cy: py(p.equity), r: 3, fill: col }));
        lines.push(`${pos[key]}  ${pretty(p.hand)}  ${(p.equity * 100).toFixed(1)}%`);
      }
      const left = share > 0.55;
      lines.forEach((tx, i) => { const t = svg('text', { x: left ? x - 6 : x + 6, y: 16 + i * 12, 'text-anchor': left ? 'end' : 'start', 'font-size': 10, fill: '#00175A' }); t.textContent = tx; hov.append(t); });
      const t = svg('text', { x, y: H + 10, 'text-anchor': 'middle', 'font-size': 9, fill: '#595959' }); t.textContent = `${Math.round(share * 100)}%`; hov.append(t);
    });
    s.addEventListener('mouseleave', () => { while (hov.firstChild) hov.firstChild.remove(); });
    void c; void hover;
    return s;
  }
  function valuesTable(n) {
    const rows = [['oop', OOP_C], ['ip', IP_C]].map(([k, col]) => {
      const v = n.values?.[k] || {};
      const eqrOk = v.eqr != null && v.eq > 0;
      return h('tr', null, h('td', null, h('i', { class: 'sm-dot', style: { background: col } }), pos[k]), h('td', { 'data-num': v.ev, 'data-unit': ev2(0).replace('0.00', '') }, ev2(v.ev)), h('td', null, pc1(v.eq)), h('td', null, eqrOk ? pc1(v.eqr) : '–'), h('td', null, v.combos != null ? (Math.round(v.combos * 10) / 10).toString() : '–'));
    });
    return h('table', { class: 'sm-tbl sm-eqtbl' }, h('thead', null, h('tr', null, h('th', null, h('span', { class: 'sm-tag sm-tag-s', title: unit === 'ICM' ? 'ICM solve' : 'Chip EV' }, unit)), h('th', { title: model === 'icm' ? 'Prize money from here on' : 'From the solve\'s first decision on: what a player has put in since then is spent. The two add up to the pot there, less rake' }, 'EV'), h('th', null, 'EQ'), h('th', { title: 'EV ÷ (EQ × pot), GTO Wizard\'s way' }, 'EQR'), h('th', null, 'Combos'))), h('tbody', null, rows),
      h('tfoot', null, h('tr', null, h('td', { colspan: 5 }, `Pot ${bb(n.pot)}`))));
  }

  // ---------- Insights ----------

  let whyBase = null;
  let insTab = 'bets';
  /** The split of an action over `base` (postflop_why), drawn into `body` when it comes, with the answer to what is asked `beside` it, if its decision, class and view (`tab`) are still on screen. */
  function drawWhy(c, body, tab, args, draw, beside = null) {
    const cls = c.sel;
    const onScreen = () => c.screen.node?.path === args.line && insTab === tab;
    Promise.all([slow.ask('postflop_why', `${args.line}|${args.base}|${tab}`, args, onScreen), beside])
      .then(([why, other]) => { if (c.screen.sel === cls && onScreen()) draw(why, cls, other); })
      .catch((e) => { if (!isGivenUp(e)) clear(body, problemEl(e, { small: true })); });
  }
  function insightsPanel(c) {
    const n = c.node;
    const canFold = n.toCall > 0 && n.actions.some((a) => a.kind === 'fold') && n.actions.some((a) => a.kind === 'call');
    if (insTab === 'fold' && canFold) return foldPanel(c, canFold);
    const targets = n.actions.filter((a) => a.kind === 'bet' || a.kind === 'raise' || a.kind === 'allin');
    const bases = n.actions.filter((a) => a.kind === 'check' || a.kind === 'call' || a.kind === 'fold');
    const head = h('div', { class: 'sm-ph' }, h('h3', null, 'Insights'), canFold ? insSeg(c) : null);
    if (!targets.length || !bases.length) return h('div', null, head, h('p', { class: 'sm-note' }, 'No bet or raise to explain here.'));
    const base = bases.find((b) => b.token === whyBase) || bases.find((b) => b.kind !== 'fold') || bases[0];
    head.append(h('label', { class: 'sm-vs' }, 'vs', (() => {
      const s = h('select', null, bases.map((b) => h('option', { value: b.token, selected: b.token === base.token }, b.label.replace(/ \d.*$/, ''))));
      s.addEventListener('change', () => { whyBase = s.value; c.screen.refresh(); });
      return s;
    })()));
    const body = h('div', { class: 'sm-pbody' }, h('p', { class: 'sm-note' }, 'Splitting each bet…'));
    drawWhy(c, body, insTab, { handle, line: n.path, base: base.token, target: targets[0].token, also: targets.slice(1).map((t) => t.token), aside: false }, (answer, cls) => {
      const of = (r) => {
        const v = classWhy(r.classes?.[cls]);
        return v && { ...v, ...v.parts, rare: r.target?.solved === false || r.base?.solved === false };
      };
      const splits = [answer, ...(answer.also || [])];
      const cols = targets.map((t, i) => ({ t, v: of(splits[i]) }));
      const say = (k) => partWords(k, { river: n.street === 'river', base: base.kind });
      const ROWS = [...[['value', '#1F3A93'], ['bluff', '#E07B00'], ['denial', '#0E7C86'], ['draw', '#5B6573']].map(([k, col]) => [k, say(k).label, col, say(k).tip]),
        ...(cols.some((x) => Math.abs(x.v?.split || 0) >= 0.005) ? [['split', say('split').label, '#5F8FB8', say('split').tip]] : []), ['costs', 'Costs', '#B8B8B8'], ['gain', 'Gain', null]];
      clear(body,
        h('div', { class: 'sm-why-t' }, classHeading(cls, cols.map((x) => ({ name: x.t.short, v: x.v })))),
        h('table', { class: 'sm-tbl sm-why' },
          h('thead', null, h('tr', null, h('th', null, `vs ${base.label.replace(/ \d.*$/, '')}${model === 'icm' ? '' : `, ${amountUnit()}`}`), cols.map((x) => h('th', { title: x.v?.rare ? 'Taken under 5% of the time: the split is rough' : '' }, `${x.t.short}${x.v?.rare ? '*' : ''}`)))),
          h('tbody', null, ROWS.map(([k, label, col, tip]) => h('tr', { title: tip || '', class: k === 'gain' ? 'sm-why-gain' : '' },
            h('td', null, col ? h('i', { class: 'sm-dot', style: { background: col } }) : null, label),
            cols.map((x) => {
              const v = x.v?.[k];
              const cls2 = k === 'gain' && v != null ? (v > 0.05 ? 'sm-good' : v < -0.05 ? 'sm-bad' : '') : '';
              return h('td', { class: cls2, 'data-num': v, 'data-sign': '1' }, v == null ? '–' : bare(signed(v)));
            }))))));
      fitTablesIn(body);
    });
    return h('div', null, head, body);
  }

  function insSeg(c) {
    return seg([['bets', 'Bets'], ['fold', 'Fold', 'What the call gains and loses against the fold']], insTab, (v) => { insTab = v; c.screen.refresh(); }, { label: 'Insights view' });
  }

  // ---------- Fold ----------

  /** The fold side of a call: Call - Fold split into the call's five parts (foldmodel.js), and the best of all the actions (postflop_exploit). */
  function foldPanel(c) {
    const n = c.node;
    const call = n.actions.find((a) => a.kind === 'call');
    const fold = n.actions.find((a) => a.kind === 'fold');
    const head = h('div', { class: 'sm-ph' }, h('h3', null, 'Insights'), insSeg(c));
    const body = h('div', { class: 'sm-pbody' }, h('p', { class: 'sm-note' }, 'Splitting the call…'));
    if (!bestCache.has(n.path)) bestCache.set(n.path, run('postflop_exploit', { handle, line: n.path, hands: false }).catch((e) => { bestCache.delete(n.path); throw e; }));
    drawWhy(c, body, 'fold', { handle, line: n.path, base: fold.token, target: call.token }, (why, cls, best) => clear(body, foldBody(c, n, call, fold, why, best.grid[cls]?.best_actions, cls)), bestCache.get(n.path));
    return h('div', null, head, body);
  }
  function foldBody(c, n, call, fold, r, bestTokens, cls) {
    const m = foldModel(r);
    const v = m.classes.get(cls);
    const rawIdx = (a) => (n.raw?.actions || []).findIndex((x) => x.token === a.token);
    const cell = n.cells?.[cls];
    // Pot odds and EQR are chip EV: under ICM the break-even call also pays the risk premium, so they are left blank.
    const chips = model !== 'icm';
    const odds = chips ? potOdds(n.pot, n.toCall) : null;
    const need = eqrNeeded(odds, cell?.equity);
    const got = chips && v ? eqrOfCall(v.gain, n.pot, n.toCall, cell?.equity) : null;
    const best = n.actions.filter((a) => bestTokens?.includes(a.token)); // (The most aggressive first, as everywhere.)
    const evOf = (a) => cell?.actionEv?.[rawIdx(a)];
    const num = (x) => (x == null ? '–' : bare(diff(x)));
    const tone = (x) => (x == null ? '' : x > 0.005 ? 'sm-good' : x < -0.005 ? 'sm-bad' : '');
    const tile = (k, val, tip, cl = '') => h('div', { class: 'sm-fold-tile', title: tip || null }, h('b', { class: cl }, val), h('span', null, k));
    const tiles = h('div', { class: 'sm-fold-tiles' },
      tile('Call − Fold', v ? diff(v.gain) : '–', `${cls}, EV(call) − EV(fold)`, tone(v?.gain)),
      tile('Pot odds', pc1(odds), 'What the call costs over the pot after the bet'),
      tile('EQR needed', need != null ? pc1(need) : '–', 'The call\'s EQR where Call − Fold is 0: pot odds over EQ'),
      tile('Parts check', m.gap.toFixed(3), 'Largest difference between a combo\'s parts and its Call − Fold'));
    const facts = v ? h('div', { class: 'sm-fold-facts' },
      kvRow('Best action', best.map((a) => a.short).join(', ') || '–', `The highest EV of all actions with ${cls}: ${best.map((a) => a.label).join(', ')}${best.length > 1 ? ' (as good as each other)' : ''}`),
      kvRow('Fold, call', `${pct(v.fold)}, ${pct(v.call)}`, `${cls} folds ${pct(v.fold)} of the time and calls ${pct(v.call)} of the time`),
      kvRow('EQ', pc1(cell?.equity)), kvRow('EQR (call)', pc1(got), 'What the call brings back over EQ times the pot with the call in it'),
      kvRow('EV Fold', evOf(fold) != null ? diff(evOf(fold)) : '–'), kvRow('EV Call', evOf(call) != null ? diff(evOf(call)) : '–')) : h('p', { class: 'sm-note' }, `${cls} is not in the range here`);
    // The selected class's parts, a bar each (bars share one scale).
    const maxPart = Math.max(1e-9, ...(v ? m.parts.map((p) => Math.abs(v.parts[p.key])) : [0]), ...(v ? [Math.abs(v.gain)] : [0]));
    const partsTbl = v ? h('table', { class: 'sm-tbl sm-fold-parts' }, h('tbody', null,
      m.parts.map((p) => h('tr', null, h('td', { title: p.tip }, p.label), h('td', { class: 'sm-fold-bar' }, barOf(v.parts[p.key], maxPart)), h('td', { class: tone(v.parts[p.key]) }, num(v.parts[p.key])))),
      h('tr', { class: 'sm-why-gain' }, h('td', null, 'Call − Fold'), h('td', { class: 'sm-fold-bar' }, barOf(v.gain, maxPart)), h('td', { class: tone(v.gain) }, num(v.gain))))) : null;
    // By kind of hand: the name on a line of its own over its numbers, one decimal, so they fit the panel at every width (two
    // decimals and the full words are in the tooltips).
    const one = (x) => bare(diff(x, 1));
    const part = (label, x) => h('td', { class: tone(x), title: `${label}: ${diff(x)}` }, one(x));
    const kindTbl = h('table', { class: 'sm-tbl sm-fold-kinds' },
      h('thead', null, h('tr', null, h('th', { title: 'How often the class calls' }, 'Call'), m.parts.map((p) => h('th', { title: `${p.label}: ${p.tip}` }, p.head)), h('th', null, 'Call − Fold'))),
      h('tbody', null, m.kinds.flatMap((k) => { const combos = (Math.round(k.combos * 10) / 10).toString(); return [
        h('tr', { class: 'sm-fold-kind' }, h('td', { colspan: String(m.parts.length + 2) }, k.kind, ' ', h('small', { title: `${combos} combos` }, combos))),
        h('tr', null, h('td', { title: `Folds ${pct(k.fold)} of the time, calls ${pct(k.call)} of the time` }, pct(k.call, 0)),
          m.parts.map((p) => part(p.label, k.parts[p.key])), part('Call − Fold', k.gain))]; })));
    // The grid, coloured by Call - Fold.
    const grid = h('div', { class: 'sm-fold-grid', role: 'group', 'aria-label': 'Call minus fold by hand class' }, CLASS_NAMES.map((name) => {
      const x = m.classes.get(name);
      const b = h('button', { type: 'button', class: `sm-fold-cell${name === cls ? ' sm-sel' : ''}`, disabled: x ? null : true,
        style: x ? { background: diverge(x.gain / Math.max(m.maxAbs, 1e-9)) } : null, title: x ? `${name}: Call − Fold ${diff(x.gain)}` : `${name} is not in the range`, 'aria-label': name }, name);
      if (x) b.addEventListener('click', () => c.setSel(name));
      return b;
    }));
    const key = h('div', { class: 'sm-runkey' }, h('span', null, `${diff(-m.maxAbs)}`), h('span', { class: 'sm-runkey-bar', 'aria-hidden': 'true' }), h('span', null, diff(m.maxAbs)));
    return h('div', null, h('div', { class: 'sm-why-t' }, `${cls}, ${n.actor} facing ${bb(n.toCall)}`),
      tiles, facts, partsTbl, h('div', { class: 'sm-why-t' }, 'By hand class'), kindTbl, grid, key,
      m.aside ? h('p', { class: 'sm-note' }, 'Call played half the time in a private copy (it is under 5% of the time here)') : null);
  }
  function kvRow(k, v, tip) { return h('div', { class: 'sm-fold-kv', title: tip || null }, h('span', null, k), h('b', null, v)); }
  function barOf(x, max) {
    const w = Math.min(100, Math.abs(x) / max * 100);
    return h('span', { class: 'sm-fold-track' }, h('span', { class: x >= 0 ? 'pos' : 'neg', style: { width: `${w / 2}%`, [x >= 0 ? 'left' : 'right']: '50%' } }));
  }

  const screen = createSimScreen(adapter);
  const { dispose } = screen;
  screen.dispose = () => { fromHere.dispose(); slow.forget(); dispose(); };
  return screen;
}

function pretty(combo) { return combo && combo.length === 4 ? `${cardText(combo.slice(0, 2)).t}${cardText(combo.slice(2, 4)).t}` : combo || ''; }
function verb(a) {
  const l = String(a.label || a.key || '');
  if (/^check/i.test(l)) return 'checks';
  if (/^call/i.test(l)) return 'calls';
  if (/^fold/i.test(l)) return 'folds';
  if (/all/i.test(l)) return 'goes all-in';
  const m = l.match(/\((\d+)%\)/);
  return m ? `bets b${m[1]}` : 'bets';
}
/** -1 (worse) .. +1 (better): red through cream to green. */
function diverge(t) {
  const x = Math.max(-1, Math.min(1, t));
  const mid = [243, 239, 230];
  const end = x < 0 ? [200, 85, 61] : [47, 143, 107];
  const k = Math.abs(x);
  return `rgb(${mid.map((v, i) => Math.round(v + (end[i] - v) * k)).join(',')})`;
}
void isCard; void toast;

/** The text colour on a runout card's heat colour: the suit's colour where it reads (WCAG AA, 4.5:1), else the darker
 * or the white ink, whichever reads better (2026-12-19: white on the pale reds measured 3:1). */
function runInk(bg, suit) {
  const rgb = (c) => {
    const m = String(c).match(/rgba?\(([^)]+)\)/);
    if (m) return m[1].split(/[ ,]+/).slice(0, 3).map(Number);
    const x = String(c).replace('#', '');
    return [0, 2, 4].map((i) => parseInt(x.slice(i, i + 2), 16));
  };
  const lum = (c) => { const v = rgb(c).map((x) => { x /= 255; return x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }); return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]; };
  const ratio = (a, b) => { const x = lum(a); const y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  if (suit && ratio(suit, bg) >= 4.5) return suit;
  return ratio('#FFFFFF', bg) >= ratio('#000000', bg) ? '#FFFFFF' : '#000000'; // one of the two always reaches 4.58:1
}
