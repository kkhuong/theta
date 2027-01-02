// theta app: the Sims screen for a solved preflop spot (simscreen.js; the redesign's Study and StudyIcm boards): the
// adapter over the preflop solver's views (solve.js view, handdata.js actionsOf, hand.js) and the preflop panels:
// Hand (the class's mix, each action's frequency and EV, in ICM as CSTE), Table (every seat: what it did on this
// line, the blinds posted, the stack behind; the pot), ICM pressure (risk premium and bubble factor between every two
// players, heat-coloured, the player to act outlined; bubble.js compute) and, with the cEV | ICM | Both switch of the
// spot card, cEV vs ICM (each action's frequency under ICM and under chip EV, and the hand's; solve.js startCompare).
// The full browser (locks, the tree, node menu, quiz, exports) is the Lock / Tree tools of the current card.
//
//   preflopSims({ edit, save, classic(path, tab), flop(spotForPostflop) }) -> the sim screen (simscreen.js)

import * as solver from './solve.js';
import { handTree, joinPath, describeEntry } from './hand.js';
import { actionsOf, fakeHand, lineOf, rangesAlong, unsolvedOf } from './handdata.js';
import { rareNote } from './rarenote.js';
import { qualityNote, solvingOnNote } from './qualitynote.js';
import { goodText } from './qualitymodel.js';
import { notSampledOn } from './preflopsettings.js';
import { seatLabels } from './positions.js';
import { rangeText } from './range.js';
import { flopSpotFields, lineFolds } from './postflopform.js';
import { flopSpot, livePlayers } from './multiwaymodel.js';
import { h, clear, toast, store, kv, problemEl } from './ui.js';
import { settings } from './settings.js';
import { createSimScreen, seg, handPanel } from './simscreen.js';
import { bb, pct } from './simsmodel.js';
import { preflopNode, preflopEnd, preflopStrip, evScale, pressureRows, pressureColor, lastEdge, nodelockText } from './simspremodel.js';
import { blindsText } from './tourney.js';
import { compute as bubbleData } from './bubble.js';
import { usedPreflop } from './usedmodel.js';
import { showUsedRows } from './usedsettings.js';

const actionKind = (x) => (x.series === 'allin' ? 'allin' : x.series.startsWith('bet') ? 'raise' : x.series);
const lastStep = (path) => { const t = path.slice(1, -1).split(/,\s*(?![^[]*\])/); return t[t.length - 1] || null; };

export function preflopSims({ edit, save, classic, flop }) {
  const run0 = solver.current;
  const spot = run0.spot;
  const args = spot.args;
  const chip = args.big_blind || 1;
  const n = args.stacks.length;
  const model = args.equity?.model || 'chip_ev';
  const tournament = model !== 'chip_ev';
  const f = spot.form || {};
  let mode = tournament ? 'icm' : 'cev';
  const startBb = args.stacks.map((s) => s / chip);
  const seatsOf = (view) => (view.result?.seats ? seatLabels(view.result.seats.length) : spot.seats || seatLabels(n));
  const seats0 = spot.seats || seatLabels(n);
  const names = {};
  (f.names || []).forEach((x, i) => { if (x && seats0[i]) names[seats0[i]] = x; });
  const stacks = {};
  seats0.forEach((p, i) => { stacks[p] = startBb[i]; });
  const compareReady = () => solver.current?.compare?.state === 'idle';
  const which = () => (tournament && mode === 'cev' && compareReady() ? 'compare' : 'main');
  const evLabel = () => (tournament && which() === 'main' ? 'CSTE' : 'EV');

  /** The tree and the decision at `path` of a view (main or the chip EV comparison). */
  async function at(path, w = which()) {
    const view = await solver.view(path, w);
    const run = w === 'compare' ? solver.current.compare : solver.current;
    const tree = handTree(fakeHand(spot, view, `${path}|${run.revision}|sims|${w}`));
    return { view, tree, node: view.nodes.get(path) || null, seats: seatsOf(view) };
  }
  function decision({ view, tree, node, seats }, path) {
    const acts = actionsOf(spot, tree, node, view.nodes);
    const state = tree.tableAt(path);
    if (!state) throw new Error('The file has a line here that cannot be played.');
    const freeCheck = acts.some((a) => a.series === 'check');
    const list = acts.map((a, i) => {
      const e = tree.entryOf(path, i);
      const d = e ? describeEntry(e, chip) : null;
      const kind = d?.allIn ? 'allin' : actionKind(a);
      const amount = kind === 'call' ? (state.bets[node.player] + state.to_call) / chip : d?.amountBb;
      return { token: a.token, kind, amount, frequency: a.frequency, strategy: a.strategy, ev: a.ev, evAvg: a.evAvg, locked: !!node.actions[i].locked };
    }).filter((a) => !(freeCheck && a.kind === 'fold' && !(a.frequency > 0.0005)));
    const showEqr = settings.get('preflopEqr') === true;
    const bbPerEv = evScale(args.stacks.map((s) => s / chip), view.result?.start_equity);
    const made = preflopNode({
      unsolved: unsolvedOf(node), path, seats, actor: node.player, names: seats.map((p) => names[p] || ''), bb: chip, state, acts: list,
      reach: node.reach, eq: node.eq?.eq || null, eqr: showEqr ? node.eq?.eqr || null : null,
      scale: bbPerEv, locked: !!nodelockText(node), reachedText: node.reached_text,
    });
    made.shown = node;
    made.named = view.result?.seats || seats;
    made.evUnit = { each: bbPerEv, name: 'bb' };
    made.labelAt = (at, token) => decision({ view, tree, seats, node: view.nodes.get(at) }, at).actions.find((a) => a.token === token)?.label || token;
    return made;
  }
  async function nodeAt(path) {
    const w = which();
    const got = await at(path, w);
    // A decision with everyone else folded (the BB's free check) ends the hand: the BB wins.
    const alone = got.node?.table?.then === 'win';
    if (got.node && !alone && !((got.node.street ?? 0) > 0)) return decision(got, path);
    // The hand ends here, or a flop follows: the table after the action.
    if (got.node) return preflopEnd({ path, seats: got.seats, bb: chip, state: got.tree.tableAt(path) });
    const edge = lastEdge(got.view.nodes, solver.prefixes(path), path);
    const up = edge ? await at(edge.parent, w) : {};
    const i = up.node ? up.node.actions.findIndex((a) => a.action === edge.action) : -1;
    const e = i >= 0 ? up.tree.entryOf(edge.parent, i) : null;
    if (!e) throw new Error('This line is not in the solve.');
    return preflopEnd({ path, seats: up.seats, bb: chip, state: e.table });
  }

  const num = (x) => Number(x).toLocaleString('en-US');
  // ---------- the spot card: title, the stage, the blinds; cEV | ICM | Both ----------
  const anteKind = !(args.ante > 0) ? 'none' : args.ante_type === 'regular' ? 'all' : 'bb';
  // A third blind or a straddle is posted like a blind: each is twice the one before.
  const extra = { single: [2], double: [2, 4], button: [2] }[args.straddle] || [];
  const blinds = [blindsText({ sb: args.small_blind, bb: args.big_blind, ante: args.ante || 0, anteKind }), ...extra.map((x) => num(x * args.big_blind))].join('/');
  const paid = (args.equity?.payouts || []).filter((p) => p > 0).length;
  const title = spot.quick ? (f.name || 'Tournament spot').replace(/^[a-z0-9_]+: /i, '') : spot.name || `${n}-max`;
  const sub = spot.quick ? [['Left', `${num(Number(f.left) || n)} of ${Number(f.entries) ? num(f.entries) : '?'}`], ['Paid', num((f.payouts || []).filter((p) => p > 0).length || paid)]]
    : tournament ? [`${n}-max`, ['Paid', String(paid)]] : [`${n}-max`, ['Stacks', `${bb(Math.min(...startBb))}–${bb(Math.max(...startBb))}`]];
  // The preflop engine plays no flop: hands that see one are worth less or more than in the game, and the answer says so.
  const noFlops = spot.engine !== 'monte_carlo' && args.tree && args.tree.type !== 'push_fold' ? { kind: 'note', label: 'No play after the flop', tip: 'Hands that see a flop are checked down here, so speculative hands look worse than they are. "Full hand" in the setup plays the flops too.' } : null;
  const modelSeg = tournament ? seg([['cev', 'cEV', 'The same spot solved in chip EV'], ['icm', 'ICM', 'This solve (ICM)'], ['both', 'Both', 'ICM and chip EV side by side']], mode, (v) => setMode(v), { label: 'Model', cls: 'sp-model' }) : null;
  function setMode(v) {
    mode = v;
    if (v !== 'icm' && !solver.current?.compare) solver.startCompare();
    if (v !== 'icm' && !compareReady()) toast('Solving the spot in chip EV…');
    reopen();
  }
  function reopen() {
    screen.clearCache();
    const p = screen.node?.path || '[]';
    screen.open(p).catch((e) => toast(e, 'error'));
  }

  // ---------- the flop after a call: Postflop with the ranges of this line ----------
  async function studyFlop(card) {
    const end = card && screen.line[card.index]?.node;
    if (!end || end.end !== 'flop' || !(end.live.length >= 2 && end.live.length <= 4)) { toast('A flop study needs two to four players with chips behind.'); return; }
    const edge = lastEdge((await at(end.path, 'main')).view.nodes, solver.prefixes(end.path), end.path);
    const up = edge ? await at(edge.parent, 'main') : {};
    const i = up.node ? up.node.actions.findIndex((a) => a.action === edge.action) : -1;
    if (i < 0) { toast('This line is not in the solve.'); return; }
    const { parent } = edge;
    const view = up.view;
    const steps = [...lineOf(view.nodes, view.root, parent).slice(0, -1), { node: up.node, taken: i }];
    const { weights, folded } = rangesAlong(steps, up.tree, spot, n);
    const where = `${steps.filter((s) => s.taken != null).map((s) => `${up.seats[s.node.player]} ${s.node.actions[s.taken].action}`).join(', ')} (${spot.name || 'preflop'})`;
    const st = end.state;
    const live = view.result.order_after_flop.filter((k) => !st.folded[k]);
    const [oop, ip] = live;
    const lineFolded = lineFolds(up.seats.map((seat, i) => ({ seat, range: folded[i] ? rangeText(weights[i], 'pio') : null })), where);
    if (live.length > 2 && live.some((i) => !(st.stacks[i] > 0))) { toast('A player is all-in: a 3-way flop study needs chips behind every one.'); return; }
    if (live.length > 2) {
      flop({ multiway: true, ...flopSpot({ args, pot: st.pot, table: st.stacks, folded: lineFolded, players: livePlayers({ args, st, live, seats: up.seats, range: (i) => rangeText(weights[i], 'pio') }) }), where });
      return;
    }
    flop({
      ...flopSpotFields({
        args, pot: st.pot, behind: [st.stacks[oop], st.stacks[ip]], others: st.stacks.filter((_, i) => i !== oop && i !== ip), table: st.stacks, seats: [oop, ip],
        oop: rangeText(weights[oop], 'pio'), ip: rangeText(weights[ip], 'pio'), oopSeat: up.seats[oop], ipSeat: up.seats[ip],
        folded: lineFolded,
      }),
      oopSeat: up.seats[oop], ipSeat: up.seats[ip], where,
    });
  }

  const adapter = {
    root: () => '[]',
    prefixes: (path) => solver.prefixes(path),
    child: (path, token) => joinPath(path, token),
    stepOf: (path) => lastStep(path),
    node: (path) => nodeAt(path),
    strip: (line, cur) => preflopStrip(line, { cur, names, stacks }),
    spot: () => ({ title, sub, sub2: blinds, tag: tournament ? 'ICM' : 'cEV', tagTip: tournament ? 'ICM solve' : 'Chip EV solve', stop: noFlops, tagEl: modelSeg?.el || modelSeg, used: async () => { try { showUsedRows(usedPreflop(solver.solvedWith((await solver.view('[]')).result))); } catch (e) { toast(e, 'error'); } } }),
    edit,
    save,
    note: (nd) => {
      if (!nd.shown) return null;
      const failed = which() === 'main' && solver.current?.state === 'failed' && solver.current.error;
      const help = notSampledOn(args) || which() !== 'main' ? null : solver.goOn;
      // (A rare spot that is being solved says so itself: rarenote.js.)
      const quality = solver.busy() && which() === 'main' ? (solver.current?.aiming ? null : solvingOnNote(solver.cancel)) : qualityNote(nd.shown.quality, { help, sampled: spot.engine === 'monte_carlo', marked: !!nd.shown.mark });
      const good = solver.busy() ? '' : goodText(nd.shown.quality);
      const notes = [failed ? problemEl(failed, { small: true }) : null, quality, good ? h('p', { class: 'small muted' }, good) : null, rareNote(nd.shown, { seats: nd.seats, named: nd.named, labelAt: nd.labelAt, unit: nd.evUnit })].filter(Boolean);
      return notes.length ? h('div', null, notes) : null;
    },
    onNode: (nd) => {
      store.set('preflop.simPath', nd.path);
      if (which() === 'main') solver.opened(nd.shown);
    },
    cardTools: (nd) => (nd?.type === 'decision' ? [
      { label: 'Lock', title: 'Lock this decision (the full browser: locks, node menu, best response, quiz)', run: () => classic(nd.path, 'grid') },
      { label: 'Tree', title: 'The whole decision tree', run: () => classic(nd.path, 'tree') },
      { label: 'Edit', title: 'Change the spot and solve again', run: () => edit() },
    ] : []),
    streetTools: (c) => (c.street === 'FLOP' && c.live?.length >= 2 && c.live.length <= 4 ? [{ label: 'Study the flop', title: c.live.length === 2 ? 'Postflop with these two ranges, the pot and the stacks' : `${c.live.length}-way with these ranges, the pot and the stacks`, run: () => studyFlop(c) }] : []),
    panels: [
      { id: 'hand', title: 'Hand', column: 'side', draw: (c) => handPanel(c, { evLabel: evLabel(), evTip: evLabel() === 'CSTE' ? 'Chip-scaled tournament equity: what the prizes won are worth, written in big blinds' : null }) },
      { id: 'table', title: 'Table', column: 'mid', draw: (c) => tablePanel(c) },
      { id: 'icm', title: 'ICM pressure', tab: 'ICM', column: 'side', when: () => tournament, draw: (c) => pressurePanel(c) },
      { id: 'both', title: 'cEV vs ICM', tab: 'Both', column: 'mid', when: (nd) => tournament && mode === 'both' && nd.type === 'decision', draw: (c) => bothPanel(c) },
    ],
  };

  // ---------- Table ----------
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
    const sb = args.skip_sb ? null : n - 2;
    const blinds = c.line[0].node.state;
    const rows = nd.seats.map((p, i) => {
      const isActor = nd.type === 'decision' && i === nd.actorIndex;
      // What a blind really put in: a stack shorter than its blind (after an ante) posts what it has.
      const posted = i === n - 1 || i === sb || (!(args.ante > 0) && blinds.bets[i] > 0) ? `Posted ${bb((blinds.bets[i] || 0) / chip)}` : '';
      const what = isActor ? 'To act' : did[p] || (st.folded[i] ? 'Fold' : posted);
      return h('tr', { class: `${isActor ? 'sp-actor' : ''}${st.folded[i] ? ' sp-folded' : ''}` },
        h('td', null, h('b', null, p), names[p] ? h('span', { class: 'sp-name' }, names[p]) : null),
        h('td', { class: 'sp-did' }, what),
        h('td', null, st.all_in[i] ? 'all-in' : bb(st.stacks[i] / chip)));
    });
    return h('div', null,
      h('div', { class: 'sm-ph' }, h('h2', null, 'Table'), h('span', { class: 'sm-psub' }, `Pot ${bb(st.pot / chip)}`)),
      h('table', { class: 'sm-tbl sp-table' }, h('tbody', null, rows)));
  }

  // ---------- ICM pressure ----------
  let pressure = null;
  function pressurePanel(c) {
    const head = h('div', { class: 'sm-ph' }, h('h2', null, 'ICM pressure'), h('span', { class: 'sm-psub', title: 'Row player calling an all-in of the column player: risk premium (the extra equity the call needs over chip EV) and bubble factor' }, 'row vs column, RP, BF'));
    const body = h('div', { class: 'sm-pbody' }, h('p', { class: 'sm-note' }, 'Reading the bubble factors…'));
    if (!pressure) {
      const a = { stacks: args.stacks, equity: args.equity, skip_sb: !!args.skip_sb, moving_button: !!args.moving_button, big_blind: chip, small_blind: args.small_blind, ante: args.ante, ante_type: args.ante_type };
      pressure = bubbleData(a).catch((e) => { pressure = null; throw e; });
    }
    const actor = c.node.type === 'decision' ? c.node.actorIndex : null;
    pressure.then(({ bf, rp }) => {
      const rows = pressureRows({ seats: c.node.seats || seats0, stacksBb: startBb, bf: bf.bubble_factors, rp: rp.risk_premiums, actor });
      const cols = rows.map((r) => r.pos);
      clear(body, h('div', { class: 'sp-icm-wrap' }, h('table', { class: 'sp-icm', style: { '--n': String(cols.length) } },
        h('thead', null, h('tr', null, h('th'), cols.map((p) => h('th', null, p)))),
        h('tbody', null, rows.map((r) => h('tr', { class: r.actor ? 'sp-actor' : '' },
          h('th', null, h('b', null, r.pos), h('span', null, bb(r.stack))),
          r.cells.map((x) => (x ? h('td', { title: x.tip, style: { background: pressureColor(x.heat) } }, h('b', null, x.text), h('span', null, x.sub)) : h('td', { class: 'sp-self' })))))))));
    }).catch((e) => clear(body, problemEl(e, { small: true })));
    return h('div', null, head, body);
  }

  // ---------- cEV vs ICM ----------
  function bothPanel(c) {
    const nd = c.node;
    const head = h('div', { class: 'sm-ph' }, h('h2', null, 'cEV vs ICM'), h('span', { class: 'sm-psub' }, nd.actor));
    const cmp = solver.current?.compare;
    if (!cmp || cmp.state !== 'idle') {
      const p = cmp?.progress;
      const txt = !cmp ? 'Solving the spot in chip EV…' : cmp.state === 'failed' ? `Chip EV solve failed: ${cmp.error}` : `Solving in chip EV${p?.fraction != null ? ` ${pct(p.fraction, 0)}` : '…'}`;
      return h('div', null, head, h('p', { class: 'sm-note' }, txt));
    }
    const body = h('div', { class: 'sm-pbody' }, h('p', { class: 'sm-note' }, 'Reading the chip EV solve…'));
    const cls = c.sel;
    at(nd.path, 'compare').then((got) => {
      if (!got.node) { clear(body, h('p', { class: 'sm-note' }, 'This decision is not in the chip EV tree.')); return; }
      const other = decision(got, nd.path);
      const of = (x, a) => x.actions.find((y) => y.token === a.token);
      const cellA = nd.cells[cls];
      const cellB = other.cells[cls];
      clear(body,
        h('table', { class: 'sm-tbl sp-both' },
          h('thead', null, h('tr', null, h('th', null, 'Action'), h('th', null, h('span', { class: 'sm-tag sm-tag-s' }, 'ICM')), h('th', null, h('span', { class: 'sm-tag sm-tag-s' }, 'cEV')), h('th', null, 'Δ'))),
          h('tbody', null, nd.actions.map((a) => {
            const b = of(other, a);
            const d = b && a.freq != null && b.freq != null ? a.freq - b.freq : null;
            return h('tr', null, h('td', null, h('i', { class: 'sm-dot', style: { background: a.color } }), a.label), h('td', null, pct(a.freq)), h('td', null, b ? pct(b.freq) : '–'),
              h('td', null, d == null ? '–' : `${d >= 0 ? '+' : '−'}${pct(Math.abs(d))}`));
          }))),
        cls ? h('table', { class: 'sm-tbl sp-both' },
          h('thead', null, h('tr', null, h('th', null, cls), h('th', null, 'ICM'), h('th', null, 'cEV'))),
          h('tbody', null, nd.actions.map((a) => {
            const b = of(other, a);
            return h('tr', null, h('td', null, h('i', { class: 'sm-dot', style: { background: a.color } }), a.label),
              h('td', null, cellA ? pct(cellA.unsolved ? null : cellA.strategy[a.index] || 0) : '–'), h('td', null, cellB && b ? pct(cellB.unsolved ? null : cellB.strategy[b.index] || 0) : '–'));
          }))) : null);
    }).catch((e) => clear(body, problemEl(e, { small: true })));
    return h('div', null, head, body);
  }

  const screen = createSimScreen(adapter);
  screen.el.classList.add('sp-pre');
  // The chip EV solve finishing (or moving on): show it where it was asked for. The hand solved on: its new numbers.
  const off = solver.on((what) => {
    if (which() === 'main' && what === 'state' && (solver.busy() || solver.current?.aiming)) screen.refresh();
    if (which() === 'main' && what === 'result') reopen();
    if (what !== 'compare' || mode === 'icm') return;
    if (compareReady() && mode === 'cev' && evLabel() === 'EV') reopen();
    else screen.refresh();
  });
  const dispose = screen.dispose;
  screen.dispose = () => { off(); dispose(); };
  return screen;
}
