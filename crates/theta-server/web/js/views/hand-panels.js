// The detail panels every hand editor starts with: the players outline, the
// table view and the hand settings. Each is a registerHandPanel() entry; see
// hand-editor.js for the interface.

import { DISPLAY_UNITS, displayUnit, setDisplayUnit, unitOf } from '../detail.js';
import { h, clear, num, plain, signed } from '../dom.js';
import { describeEntry, equityUnit, handTree, modelName, seatsOf, STREETS } from '../hand.js';
import { selectNode } from '../state.js';
import { ensureDecisions, isPartial } from '../visible.js';
import { boardEl, parseCards } from '../widgets/cards.js';

// ---- players ----

/** The range each player holds at the selected point: that of his last action on the line. */
function rangesOnLine(ctx) {
  const { decision, entry } = ctx.selected();
  const ranges = new Map();
  if (!decision) return ranges;
  const tree = ctx.tree();
  for (let at = tree.parentOf(decision.path); at; at = tree.parentOf(at.path)) {
    const node = tree.byPath.get(at.path);
    if (!ranges.has(node.player)) ranges.set(node.player, node.actions[at.index].range);
  }
  if (entry) ranges.set(decision.player, entry.action.range);
  return ranges;
}

/** The players who put chips in voluntarily on the way to a decision, and the one to act there. */
function involved(tree, node) {
  const set = new Set([node.player]);
  for (const step of tree.stateOf(node.path).history) if (step.kind === 'call' || step.kind === 'raise') set.add(step.player);
  return set;
}

const LINE_WORDS = { fold: 'folds', check: 'checks', call: 'calls', raise: 'raises to' };

/** HRC's explanations in the tooltips of the equity columns (PlayersOutlinePage). */
const EXPLAIN = {
  pre: 'Equity before the start of the hand.',
  post: 'Average equity after playing out the hand with the current strategies.',
  exploit: 'Maximum equity improvement this player can achieve by changing unlocked ranges, assuming the ranges of all other players stay static.\n\nIn a perfect Nash Equilibrium this value is zero for all players, i.e. no unilateral increases are possible.',
};
/** A tooltip as HRC builds it: the column, the value in every unit, the explanation. */
const tip = (name, values, text) => (values == null ? null : `${name}:\n${values.split('  =  ').join('\n')}\n${text}`);

function playersPanel(ctx) {
  const { hand } = ctx;
  const head = h('tr');
  const body = h('tbody');
  const foot = h('p', { class: 'hint' });
  const ticked = new Set();
  const table = h('table', { class: 'data players' }, h('thead', null, head), body);
  const unitSelect = h('select', { 'aria-label': 'Display unit of equities and EVs', title: 'The unit of equities and EVs, here and in the range view' },
    DISPLAY_UNITS.map((u) => h('option', { value: u.id, title: u.hint }, u.title)));
  unitSelect.addEventListener('change', () => setDisplayUnit(unitSelect.value));

  async function jump(again = true) {
    const tree = ctx.tree();
    for (const node of tree.byPath.values()) {
      const set = involved(tree, node);
      if (set.size === ticked.size && [...ticked].every((p) => set.has(p))) {
        selectNode(hand, node.path, 0);
        foot.textContent = '';
        return;
      }
    }
    if (again && ticked.size && isPartial(hand.result) && tree.first) {
      // A part of a large tree (visible.js): the first levels are read, then looked through.
      foot.textContent = 'Looking through the first levels of the tree...';
      await ensureDecisions(hand, [tree.first.path], 3);
      return jump(false);
    }
    foot.textContent = ticked.size ? 'No decision has exactly these players in the pot.' : '';
  }

  /** A value of the display unit in every unit of HRC's tooltip: "35.97 % Table Equity = 35.97 $". */
  function inUnits(value, unit, decimals = 3) {
    if (value == null || !unit) return null;
    const parts = [];
    for (let u = unit; u; u = u.base) parts.push(`${num((value / (unit.factor || 1)) * (u.factor || 1), decimals)}${u.symbol ? ` ${u.symbol}` : ''}${u.title ? ` ${u.title}` : ''}`.trim());
    return parts.join('  =  ');
  }

  function update(reason) {
    const result = hand.result;
    const seats = seatsOf(hand);
    const stacks = hand.args.stacks || [];
    const bb = hand.args.big_blind || 0;
    const ranges = rangesOnLine(ctx);
    const { decision } = ctx.selected();
    const tree = ctx.tree();
    const unit = unitOf(hand);
    const names = unit?.columns || { pre: 'EQPre', post: 'EQPost', diff: 'EQDiff', exploit: 'Exploit' };
    unitSelect.value = displayUnit();
    if (reason !== 'hand' && decision) {
      ticked.clear();
      for (const p of involved(tree, decision)) ticked.add(p);
    }
    const state = decision ? tree.stateOf(decision.path) : null;
    clear(head).append(
      h('th', { scope: 'col', title: 'Tick players to jump to the decision where exactly they are in the pot' }, 'In pot'),
      h('th', { scope: 'col' }, 'Pos.'), h('th', { scope: 'col', class: 'numeric', title: 'Hover a stack for blinds, adjusted blinds and M-factor' }, 'Stack'), h('th', { scope: 'col', class: 'numeric' }, 'BB'),
      h('th', { scope: 'col', class: 'numeric', title: 'Equity before the hand' }, names.pre), h('th', { scope: 'col', class: 'numeric', title: 'Equity with the strategies of the result' }, names.post),
      h('th', { scope: 'col', class: 'numeric', title: 'Post minus Pre' }, names.diff), h('th', { scope: 'col', class: 'numeric', title: 'What the player could gain by a best response to the others' }, names.exploit),
      h('th', { scope: 'col', title: 'What the player did last on the selected line' }, 'Action'),
      h('th', { scope: 'col' }, 'Range at the selected node'));
    clear(body);
    seats.forEach((seat, p) => {
      const pre = result?.start_equity?.[p];
      const post = result?.ev?.[p];
      const exploit = result?.exploitability?.[p];
      const info = unit ? result?.stack_info?.[p] : null;
      const box = h('input', { type: 'checkbox', checked: ticked.has(p), 'aria-label': `${seat} in the pot`, disabled: !result });
      box.addEventListener('change', () => {
        if (box.checked) ticked.add(p);
        else ticked.delete(p);
        jump();
      });
      const last = state ? [...state.history].reverse().find((s) => s.player === p) : null;
      const did = state?.folded[p] ? 'folds' : last ? `${LINE_WORDS[last.kind] || last.kind}${(last.kind === 'raise' || last.kind === 'call') && bb > 0 ? ` ${plain(last.amount / bb, 2)} BB` : ''}` : decision?.player === p ? 'to act' : '';
      const stackTip = info ? `Chips: ${plain(info.chips, 2)}\nBlinds: ${plain(info.blinds, 2)}\nAdj. Blinds: ${plain(info.adj_blinds, 2)}\nM-Factor: ${plain(info.m_factor, 2)}` : null;
      body.append(h('tr', { class: (state?.folded[p] ? 'dim' : '') + (decision?.player === p ? ' acting' : '') },
        h('td', null, box), h('th', { scope: 'row' }, seat),
        h('td', { class: 'numeric', title: stackTip }, stacks[p] != null ? plain(stacks[p], 2) : ''), h('td', { class: 'numeric', title: stackTip }, bb > 0 && stacks[p] != null ? plain(stacks[p] / bb, 1) : ''),
        h('td', { class: 'numeric', title: tip(names.pre, inUnits(pre, unit), EXPLAIN.pre) }, pre != null ? num(pre, 3) : ''),
        h('td', { class: 'numeric', title: tip(names.post, inUnits(post, unit), EXPLAIN.post) }, post != null ? num(post, 3) : ''),
        h('td', { class: 'numeric ' + (post - pre > 0 ? 'pos' : post - pre < 0 ? 'neg' : ''), title: pre != null && post != null ? tip(names.diff, inUnits(post - pre, unit, 4), `Difference between ${names.post} and ${names.pre}.`) : null }, pre != null && post != null ? signed(post - pre, 3) : ''),
        h('td', { class: 'numeric', title: exploit != null ? tip(names.exploit, inUnits(exploit, unit, 4), EXPLAIN.exploit) : `${names.exploit} is not available for this calculation.` }, exploit != null ? num(exploit, 4) : ''),
        h('td', null, did),
        h('td', { class: 'range-cell', title: ranges.get(p) || '' }, state?.folded[p] ? 'folded' : ranges.get(p) ?? (ranges.size ? 'any two cards' : ''))));
    });
    if (reason !== 'hand') {
      const unitText = unit ? (unit.symbol === '%' ? `percent of ${unit.title || 'equity'}` : unit.kind === 'big_blinds' ? 'big blinds' : unit.title || unit.symbol || 'chips') : equityUnit(hand);
      foot.textContent = result
        ? `Equities in ${unitText}.${result.exploitability ? '' : ' Exploit is not available for a Monte Carlo calculation.'}${(result.ev || []).some((v) => v == null) ? ' The equities after the hand come with the next samples (nothing was sampled since the tree or a lock changed).' : ''}${hand.viewer ? ' This hand is open for viewing.' : ''}`
        : 'Equities appear once the hand has been calculated.';
    }
  }

  return { el: h('div', null, h('div', { class: 'tool-row' }, h('label', { class: 'inline-label' }, 'Display unit ', unitSelect)), h('div', { class: 'table-wrap' }, table), foot), update };
}

// ---- table ----

const WORDS = { fold: 'folds', check: 'checks', call: 'calls', raise: 'raises to' };

function tablePanel(ctx) {
  const { hand } = ctx;
  const felt = h('div', { class: 'felt', role: 'img' });
  const lines = h('div', { class: 'line-text mono' });

  function update() {
    const { decision, entry } = ctx.selected();
    const seats = seatsOf(hand);
    const bb = hand.args.big_blind || 1;
    const inBb = (chips) => `${plain(chips / bb, 2)} BB`;
    clear(felt);
    clear(lines);
    if (!decision || !entry) {
      felt.append(h('p', { class: 'hint felt-empty' }, 'The table shows the selected line once the hand has a tree.'));
      felt.setAttribute('aria-label', 'Poker table');
      return;
    }
    const state = entry.state;
    const n = seats.length;
    const board = parseCards(hand.board).slice(0, [0, 3, 4, 5][Math.min(state.street, 3)] ?? 0);
    const actor = entry.next ? entry.next.player : null;
    const summary = [];
    seats.forEach((seat, p) => {
      // Seats go round the oval clockwise, the first to act at the lower left.
      const angle = Math.PI / 2 + ((p + 0.5) / n) * 2 * Math.PI;
      const last = [...state.history].reverse().find((s) => s.player === p && s.street === state.street);
      const did = state.folded[p] ? 'folded' : last ? `${WORDS[last.kind] || last.kind}${last.kind === 'raise' || last.kind === 'call' ? ` ${inBb(last.amount)}` : ''}` : state.bets[p] > 0 ? `posted ${inBb(state.bets[p])}` : '';
      const el = h('div', { class: 'seat' + (state.folded[p] ? ' folded' : '') + (p === actor ? ' acting' : '') + (state.allIn[p] ? ' all-in' : '') },
        h('strong', null, seat), h('span', { class: 'seat-stack' }, `${plain(state.stacks[p] / bb, 2)} / ${plain(state.start[p] / bb, 2)} BB`),
        h('span', { class: 'seat-did' }, state.allIn[p] && !state.folded[p] ? `all-in${did ? `, ${did}` : ''}` : did));
      el.style.left = `${50 + 41 * Math.cos(angle)}%`;
      el.style.top = `${50 + 36 * Math.sin(angle)}%`;
      felt.append(el);
      if (state.bets[p] > 0) {
        const chip = h('div', { class: 'seat-bet' }, inBb(state.bets[p]));
        chip.style.left = `${50 + 24 * Math.cos(angle)}%`;
        chip.style.top = `${50 + 19 * Math.sin(angle)}%`;
        felt.append(chip);
      }
      summary.push(`${seat} ${plain(state.stacks[p] / bb, 2)} BB${did ? ` (${did})` : ''}`);
    });
    felt.append(h('div', { class: 'felt-centre' },
      h('div', { class: 'pot' }, `Pot ${inBb(state.pot)}`),
      board.length ? boardEl(board) : state.street > 0 ? h('span', { class: 'hint' }, `${STREETS[state.street]} (no board chosen)`) : null,
      h('div', { class: 'hint' }, entry.next ? `${seats[entry.next.player]} to act` : entry.cut ? 'Play continues (not in this viewer file)' : 'End of the hand')));
    felt.setAttribute('aria-label', `Poker table: pot ${inBb(state.pot)}; ${summary.join('; ')}`);

    // The line as text, one sentence per action.
    let street = -1;
    const cards = parseCards(hand.board);
    for (const step of state.history) {
      if (step.street !== street) {
        street = step.street;
        const shown = street === 0 ? '' : ` [${cards.slice(0, street + 2).join(' ') || '?'}]`;
        lines.append(h('div', { class: 'line-street' }, `*** ${STREETS[street].toUpperCase()} ***${shown}`));
      }
      const word = step.kind === 'raise' && !step.facing && step.street > 0 ? 'bets' : WORDS[step.kind] || step.kind;
      lines.append(h('div', null, `${seats[step.player]} ${word}${step.kind === 'call' || step.kind === 'raise' ? ` ${plain(step.amount, 2)} (${inBb(step.amount)})` : ''}`));
    }
    if (!state.history.length) lines.append(h('div', { class: 'hint' }, 'No action yet.'));
  }

  return { el: h('div', { class: 'table-view' }, felt, lines), update };
}

// ---- settings ----

const yes = (b) => (b ? 'Yes' : 'No');

function settingsRows(hand) {
  const a = hand.args;
  const stacks = a.stacks || [];
  const bb = a.big_blind || 0;
  const seats = seatsOf(hand);
  const rows = [];
  const group = (title, items) => rows.push({ title, items: items.filter((i) => i && i[1] != null && i[1] !== '') });
  const avg = stacks.length ? stacks.reduce((x, y) => x + y, 0) / stacks.length : 0;
  group('Stacks', [
    ...stacks.map((s, i) => [seats[i], `${plain(s, 2)}${bb ? ` (${plain(s / bb, 2)} BB)` : ''}`]),
    stacks.length ? ['Min / Avg / Max', `${plain(Math.min(...stacks), 2)} / ${plain(avg, 2)} / ${plain(Math.max(...stacks), 2)}`] : null,
  ]);
  group('Blinds and antes', [
    ['Small blind', plain(a.small_blind ?? 0, 2)], ['Big blind', plain(bb, 2)], ['Ante', plain(a.ante ?? 0, 2)],
    ['Ante type', { regular: 'Regular antes', bb_ante_first: 'BB Ante AF (ante first)', bb_blind_first: 'BB Ante BF (blinds first)' }[a.ante_type || 'regular']],
    ['Straddle', { off: 'Off', single: 'Single', double: 'Double', button: 'Button' }[a.straddle || 'off']],
    ['Skip SB', yes(a.skip_sb)], ['Moving BU', yes(a.moving_button)],
  ]);
  const e = a.equity || { model: 'chip_ev' };
  group('Equity model', [
    ['Model', modelName(a)],
    e.rake ? ['Rake', `${plain((e.rake.fraction || 0) * 100, 2)}%${e.rake.cap != null ? `, cap ${plain(e.rake.cap, 2)}` : ''}, ${e.rake.type || 'full'}`] : null,
    e.payouts ? ['Prizes', e.payouts.map((p) => plain(p, 2)).join(' / ')] : null,
    e.bounty ? ['Bounties', e.bounty.type === 'knockout' ? `Knockout, ${plain(e.bounty.amount, 2)} per player` : `Progressive, ${(e.bounty.bounties || []).map((b) => plain(b, 2)).join(' / ')}, ${plain((e.bounty.factor ?? 0.5) * 100, 0)}% paid out`] : null,
    e.model === 'fgs' ? ['Depth', e.depth_rules ? `Auto (${e.depth_rules})` : String(e.depth ?? 1)] : null,
    e.model === 'fgs' && e.next_level ? ['Blinds go up', `at depth ${e.next_level.at_depth}: ${e.next_level.small_blind}/${e.next_level.big_blind}${e.next_level.ante ? ` ante ${e.next_level.ante}` : ''}`] : null,
    e.other_stacks ? ['Other tables', `${e.other_stacks.length} stacks, ${plain(e.other_stacks.reduce((x, y) => x + y, 0), 0)} chips`] : null,
  ]);
  const tree = a.tree || { type: 'push_fold' };
  const post = a.postflop || { type: 'off' };
  group('Engine and tree', [
    ['Engine', hand.engine === 'monte_carlo' ? 'Monte Carlo' : 'Enumerated'],
    ['Max players per pot', a.max_active ?? (hand.engine === 'monte_carlo' ? 'all' : 3)],
    ['Preflop', { push_fold: 'Push or fold', simple: 'Simple', general: 'Advanced', script: 'Scripted' }[tree.type] || tree.type],
    ...Object.entries(tree).filter(([k]) => !['type', 'source'].includes(k)).map(([k, v]) => [`  ${k}`, Array.isArray(v) ? v.map((x) => x ?? 'all-in').join(' | ') : typeof v === 'object' && v ? JSON.stringify(v) : String(v ?? 'none')]),
    ['Postflop', { off: 'Off (checked down)', basic: 'Simple', general: 'Advanced' }[post.type] || post.type],
    ...Object.entries(post).filter(([k]) => k !== 'type').map(([k, v]) => [`  ${k}`, JSON.stringify(v)]),
    a.abstraction ? ['Abstraction (flop, turn, river)', a.abstraction] : null,
    a.check_nodes && a.check_nodes !== 'auto' ? ['Check nodes', a.check_nodes] : null,
  ]);
  if (a.subtree) group('Postflop calculation', [['Board', a.subtree.board], ['Actions before', a.subtree.start || 'none'], ...(a.subtree.ranges || []).map((r, i) => [`Range ${seats[i]}`, r || 'any two cards'])]);
  const memory = hand.result?.memory;
  if (memory) {
    group('Tree', [
      ...Object.entries(memory.streets || {}).map(([street, s]) => [`Decisions ${street}`, plain(s.decisions, 0)]),
      ['Decisions in total', plain(memory.decisions, 0)], ['Ends', plain(memory.ends?.nodes ?? 0, 0)], ...(memory.own ? [[memory.own.measured ? 'Tree in memory (measured)' : 'Tree in memory', memory.own.size], ['Lookup tables (shared by all runs)', memory.tables?.size ?? ''], ['Memory needed', memory.total?.size ?? '']] : []),
      ['HRC\'s estimate of the tree', memory.size],
    ]);
  }
  return rows;
}

function settingsPanel(ctx) {
  const { hand } = ctx;
  const box = h('div', { class: 'settings-groups' });
  const raw = h('pre', { class: 'output' });
  function update() {
    clear(box);
    for (const group of settingsRows(hand)) {
      if (!group.items.length) continue;
      box.append(h('table', { class: 'data settings' }, h('caption', null, group.title),
        h('tbody', null, group.items.map(([k, v]) => h('tr', null, h('th', { scope: 'row' }, k), h('td', null, String(v)))))));
    }
    raw.textContent = JSON.stringify(hand.args, null, 2);
  }
  return { el: h('div', null, box, h('details', { class: 'more' }, h('summary', null, 'As arguments of the nash operation'), raw)), update };
}

/** The line that leads to the selected action, for the status bar: "BU Raise 2.5, SB Fold". */
export function lineText(ctx) {
  const { decision, entry } = ctx.selected();
  if (!decision) return '';
  const tree = handTree(ctx.hand);
  const seats = seatsOf(ctx.hand);
  const parts = [];
  for (let at = { path: decision.path, index: entry.index }; at; at = tree.parentOf(at.path)) {
    const e = tree.entryOf(at.path, at.index);
    const info = describeEntry(e, ctx.hand.args.big_blind);
    parts.unshift(`${seats[e.decision.player]} ${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}`);
  }
  return parts.join(', ');
}

export function registerCorePanels(registerHandPanel) {
  registerHandPanel({ id: 'players', title: 'Players', order: 10, create: playersPanel });
  registerHandPanel({ id: 'table', title: 'Table', order: 20, create: tablePanel });
  registerHandPanel({ id: 'settings', title: 'Hand Settings', order: 30, create: settingsPanel });
}
