// The selected decision of a hand: its actions as a strategy table and the
// 13x13 range grid of the selected action. Decisions after the flop are shown
// per combo on a board: the grid is then the average over each class's combos
// (weighted by how often the player gets there with them) and a list below
// has every combo.
//
// How the grid is filled is a "range mode" (rangeview.js has the built-in ones:
// selected range, EVs against folding and against the best other action, all
// actions as bars or pies, continuation). Further ones register themselves:
//
//   registerRangeMode({ id: 'mine', title: 'My mode', order: 70,
//                       cell: (view, classIndex) => ({ fraction, color, on, value, describe }) | null });
//
// view = { hand, decision, action, actions: [{ label, word, series, frequency, classes, ev, evBest }],
//          reach, unit, combos }
// where classes is a Float64Array(169) with the frequency of the action per hand class (the
// grid's class order) and combos, for a decision after the flop, [{ hand, cls, reach, strategy, ev }].
//
// rangeViewOf(hand) gives other modules (export, copy) what the panel shows now.

import { run as callOp } from '../api.js';
import { isEnabled, menuGroups, runCommand } from '../commands.js';
import { hasDetail, sourceOf, unitOf, validEv } from '../detail.js';
import { h, clear, pct, plain } from '../dom.js';
import { classCombos, classOfCombo, describeEntry, handTree, parseRange, seatsOf, STREETS } from '../hand.js';
import { buildActions, handDetails, modeProblem, rangeMode, rangeModes, registerCoreRangeModes, registerRangeMode, seriesColor } from '../rangeview.js';
import { bus, prefs, selectNode } from '../state.js';
import { parseCards } from '../widgets/cards.js';
import { CLASS_INDEX, CLASS_NAMES, createGrid } from '../widgets/grid.js';
import { openModal } from '../widgets/modal.js';
import { chooseBoard } from './hand-editor.js';
import { isViewerSave, loadViewerCombos, viewerHasStrategies } from './viewer.js';
import { bindNodeKeys, lockIcon, openNodeMenu } from './node-menu.js';
import { handPath, isMcLive, mcView } from '../mclive.js';

export { registerRangeMode, seriesColor };

registerCoreRangeModes();

const panels = new Map();

/** What the range panel of a hand shows now: { view, mode, cellOf, title }, or null. */
export const rangeViewOf = (hand) => panels.get(hand.id)?.() || null;

const SUITS = [['', 'Any'], ['c', 'Club'], ['d', 'Diamond'], ['h', 'Heart'], ['s', 'Spade']];
const RANKS = '23456789TJQKA';

/** Per-combo strategies of a decision after the flop: [{ hand, cls, reach, strategy: [per action], ev: [per action] }]. */
async function loadCombos(hand, decision) {
  if (decision.range != null) {
    // A postflop calculation: the result names the combos that get here and each action's share.
    const reach = parseRange(decision.range).combos;
    const per = decision.actions.map((a) => new Map(parseRange(a.range).combos.map((c) => [c.hand, c.weight])));
    const at = new Map((Array.isArray(decision.hands) ? decision.hands : []).map((name, i) => [String(name).replace(/\s+/g, ''), i]));
    return reach.map((c) => {
      const i = at.get(c.hand);
      return {
        hand: c.hand, cls: classOfCombo(c.hand), reach: c.weight, strategy: per.map((m) => m.get(c.hand) ?? 0),
        ev: decision.actions.map((a) => (i != null && Array.isArray(a.ev) && validEv(a.ev[i]) ? a.ev[i] : null)),
      };
    });
  }
  // A viewer save is not read by the range export; its first street comes through the JSON export.
  if (isViewerSave(hand)) return loadViewerCombos(hand, decision);
  const source = sourceOf(hand);
  if (!source) throw new Error('The hand has no file to read the strategies from.');
  const exportOf = (action) => {
    const spec = { format: 'csv', node: decision.path, action, board: hand.board };
    return (isMcLive(hand) ? mcView(hand, { export: spec }) : callOp('load', { path: source, export: spec })).then((r) => r.export.content);
  };
  const exports = await Promise.all(decision.actions.map((_, action) => exportOf(action)));
  const combos = new Map();
  exports.forEach((csv, action) => {
    for (const line of csv.split('\n').slice(1)) {
      const [name, cls, reach, strategy, , ev] = line.split(',');
      if (!strategy) continue;
      if (!combos.has(name)) combos.set(name, { hand: name, cls, reach: Number(reach), strategy: new Array(decision.actions.length).fill(0), ev: new Array(decision.actions.length).fill(null) });
      combos.get(name).strategy[action] = Number(strategy);
      const value = Number(ev);
      if (ev != null && ev.trim() !== '' && Number.isFinite(value)) combos.get(name).ev[action] = value;
    }
  });
  return [...combos.values()];
}

/** Averages combos into the 169 classes, weighted by reach; classes nobody holds stay empty. */
function classesOfCombos(combos, pick) {
  const sum = new Float64Array(169);
  const weight = new Float64Array(169);
  const seen = new Uint8Array(169);
  for (const combo of combos) {
    const index = CLASS_INDEX.get(combo.cls);
    const value = pick(combo);
    if (index == null || value == null) continue;
    sum[index] += combo.reach * value;
    weight[index] += combo.reach;
    seen[index] = 1;
  }
  return { values: sum.map((s, i) => (weight[i] > 0 ? s / weight[i] : 0)), weight, seen };
}

/** Whether the postflop decisions of a whole hand store averaged strategies (HRC's warning when not). */
function averagesWarning(hand) {
  if (hand.viewer || !hand.work || hand.args.subtree) return Promise.resolve(null);
  if (hand.averages?.version !== hand.version) {
    hand.averages = {
      version: hand.version,
      promise: handPath(hand).then((path) => callOp('add_postflop_data', { path, check: true })).then((r) => (r.without_averages > 0 ? r.warning || 'This node did not store averaged strategy data and may display poor mixed strategies.' : null), () => null),
    };
  }
  return hand.averages.promise;
}

export function createRangePanel(ctx) {
  const { hand } = ctx;
  const crumbs = h('ol', { class: 'crumbs', 'aria-label': 'Line' });
  const title = h('h2', { class: 'node-title' });
  const actionsBox = h('div', { class: 'actions', role: 'radiogroup', 'aria-label': 'Actions of the decision' });
  const legend = h('p', { class: 'legend' });
  const modeLegend = h('p', { class: 'hint mode-legend' });
  const readout = h('p', { class: 'readout', 'aria-live': 'off' });
  const modeSelect = h('select', { 'aria-label': 'What the grid shows', class: 'mode-select', title: 'What the grid shows' });
  const tools = h('div', { class: 'range-tools', role: 'toolbar', 'aria-label': 'Range commands' });
  const notice = h('div', { class: 'range-notice' });
  const comboBox = h('div', { class: 'combo-box' });
  const tip = h('div', { class: 'cell-tip', role: 'tooltip', hidden: true });
  let mode = rangeMode(prefs.get('rangeMode'));
  let view = null;
  let comboFilter = null;
  let suits = ['', ''];
  let token = 0;

  function nodeOf() {
    const { decision, entry, action } = ctx.selected();
    return decision && entry ? { hand, entry, decision, action } : null;
  }

  // ---- the tooltip of a cell: HRC's "Details for <hand>" ----

  function detailsEl(index) {
    const details = handDetails(view, index);
    const combos = classCombos(details.hand);
    const rows = details.rows.map((row) => h('tr', { class: row.selected ? 'current' : '' },
      h('th', { scope: 'row' }, h('span', { class: `swatch act-${row.series}` }), row.name),
      h('td', { class: 'numeric' }, row.frequency == null ? '' : pct(row.frequency)),
      h('td', { class: 'numeric' }, row.evs.join('  /  ')),
      h('td', { class: 'numeric' }, row.evBest)));
    const lines = [];
    if (details.reach != null && details.reach < 0.9999) {
      lines.push(`${details.hand} reaches this decision ${(details.reach * 100).toFixed(1)}% of the time, ${(100 - details.reach * 100).toFixed(1)}% are removed by earlier actions of ${seatsOf(hand)[view.decision.player]}.`);
    }
    return h('div', null,
      h('div', { class: 'tip-head' }, h('strong', null, `Details for ${details.hand}`), h('span', { class: 'hint' }, `${combos} combos`)),
      h('table', { class: 'data tip-table' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Action'), h('th', { scope: 'col', class: 'numeric' }, 'Played'),
          h('th', { scope: 'col', class: 'numeric', title: 'EV against the first action' }, `EV${view.unit?.symbol ? ` [${view.unit.symbol}]` : ''}`),
          h('th', { scope: 'col', class: 'numeric', title: 'EV against the best other action' }, 'vs best'))),
        h('tbody', null, rows)),
      lines.map((line) => h('p', { class: 'hint' }, line)));
  }

  function showTip(index, event) {
    if (!view || index == null || !view.actions.some((a) => a.classes)) {
      tip.hidden = true;
      return;
    }
    clear(tip).append(detailsEl(index));
    tip.hidden = false;
    if (!tip.isConnected) document.body.append(tip);
    const box = tip.getBoundingClientRect();
    let x;
    let y;
    if (event?.clientX != null && event.type !== 'focusin') {
      x = event.clientX + 16;
      y = event.clientY + 18;
    } else {
      const r = grid.cellEl(index).getBoundingClientRect();
      x = r.right + 6;
      y = r.bottom + 6;
    }
    if (x + box.width > window.innerWidth - 6) x = Math.max(6, x - box.width - 32);
    if (y + box.height > window.innerHeight - 6) y = Math.max(6, y - box.height - 36);
    tip.style.left = `${x}px`;
    tip.style.top = `${y}px`;
  }

  const grid = createGrid({
    label: 'Range of the selected action',
    onHover(index, event) {
      showTip(index, event);
      if (!view || index == null) {
        readout.textContent = '';
        return;
      }
      const parts = view.actions.filter((a) => a.classes).map((a) => {
        const ev = a.ev && validEv(a.ev[index]) && a !== view.actions[0] ? ` (${a.ev[index] >= 0 ? '+' : '−'}${plain(Math.abs(a.ev[index]), 3)})` : '';
        return `${a.word}${a.amountText} ${pct(a.classes[index])}${ev}`;
      });
      clear(readout).append(h('strong', null, CLASS_NAMES[index]), parts.join('  ·  '));
    },
    onToggle(index) {
      if (!view) return;
      tip.hidden = true;
      if (view.combos) {
        // After the flop a click on a class lists its combos.
        comboFilter = comboFilter === CLASS_NAMES[index] ? null : CLASS_NAMES[index];
        drawCombos();
        return;
      }
      openModal({ title: `${seatsOf(hand)[view.decision.player]}: ${CLASS_NAMES[index]}`, width: 520, body: detailsEl(index), buttons: [{ label: 'Close', primary: true, value: null }] });
    },
    onContext(index, event) {
      tip.hidden = true;
      openNodeMenu(hand, nodeOf(), { x: event.clientX, y: event.clientY });
    },
  });
  bindNodeKeys(grid.el, hand, nodeOf);
  grid.el.addEventListener('mousemove', (e) => {
    if (tip.hidden) return;
    const box = tip.getBoundingClientRect();
    let x = e.clientX + 16;
    let y = e.clientY + 18;
    if (x + box.width > window.innerWidth - 6) x = Math.max(6, e.clientX - box.width - 16);
    if (y + box.height > window.innerHeight - 6) y = Math.max(6, e.clientY - box.height - 18);
    tip.style.left = `${x}px`;
    tip.style.top = `${y}px`;
  });

  modeSelect.addEventListener('change', () => {
    mode = rangeMode(modeSelect.value);
    prefs.set('rangeMode', mode.id);
    paint();
  });

  const cellOf = (index) => {
    try {
      return mode.cell(view, index);
    } catch (e) {
      console.error(e);
      return null;
    }
  };

  function paint() {
    modeLegend.textContent = '';
    if (!view || !view.actions.some((a) => a.classes)) {
      grid.paint(() => null);
      return;
    }
    const problem = modeProblem(mode, view);
    if (problem) {
      modeLegend.textContent = `${mode.title}: ${problem}`;
      grid.paint(() => null);
      return;
    }
    modeLegend.textContent = mode.legend ? mode.legend(view) : '';
    grid.paint(cellOf);
  }

  function drawTools() {
    clear(tools);
    const node = nodeOf();
    if (!node) return;
    for (const group of menuGroups('node')) {
      for (const command of group) {
        if (!command.bar) continue;
        tools.append(h('button', {
          type: 'button', class: 'small', disabled: !isEnabled(command, { hand, node }),
          title: (command.description || command.title) + (command.keys ? ` (${command.keys})` : ''), onclick: () => runCommand(command, { node: nodeOf() }),
        }, command.barTitle || command.title));
      }
    }
    const more = h('button', { type: 'button', class: 'small', 'aria-haspopup': 'menu', title: 'Every command for this action' }, 'More ▾');
    more.addEventListener('click', () => openNodeMenu(hand, nodeOf(), { anchor: more }));
    tools.append(more);
  }

  function drawCombos() {
    clear(comboBox);
    if (!view?.combos) return;
    const suitOf = (c) => {
      let [r1, s1, r2, s2] = c.hand;
      if (RANKS.indexOf(r1) < RANKS.indexOf(r2)) [s1, s2] = [s2, s1];
      return [s1, s2];
    };
    const rows = view.combos.filter((c) => {
      if (!(c.reach > 0) || (comboFilter && c.cls !== comboFilter)) return false;
      const [hi, lo] = suitOf(c);
      return (!suits[0] || hi === suits[0]) && (!suits[1] || lo === suits[1]);
    });
    rows.sort((a, b) => CLASS_INDEX.get(b.cls) - CLASS_INDEX.get(a.cls) || a.hand.localeCompare(b.hand));
    const limit = 400;
    const pick = (which, label) => {
      const select = h('select', { 'aria-label': label, title: label }, SUITS.map(([value, text]) => h('option', { value }, `${label}: ${text}`)));
      select.value = suits[which];
      select.addEventListener('change', () => { suits[which] = select.value; drawCombos(); });
      return select;
    };
    const filtered = comboFilter || suits[0] || suits[1];
    const withEv = rows.some((c) => c.ev?.some((v) => v != null));
    comboBox.append(
      h('div', { class: 'panel-head' }, h('h3', null, comboFilter ? `Combos of ${comboFilter}` : 'Combos that reach this decision'),
        h('span', { class: 'hint' }, `${rows.length} combos${rows.length > limit ? `, the first ${limit} shown` : ''}. Click a hand in the grid to list its combos.`)),
      h('div', { class: 'tool-row combo-filter', role: 'group', 'aria-label': 'Combo filter' }, h('span', { class: 'hint' }, 'Combo filter'), pick(0, 'High card'), pick(1, 'Low card'),
        h('button', { type: 'button', class: 'small', disabled: !filtered, onclick: () => { comboFilter = null; suits = ['', '']; drawCombos(); } }, 'Clear')),
      h('div', { class: 'table-wrap combo-scroll' }, h('table', { class: 'data' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Hand'), h('th', { scope: 'col' }, 'Class'), h('th', { scope: 'col', class: 'numeric' }, 'Reach'),
          view.actions.map((a) => h('th', { scope: 'col', class: 'numeric' }, h('span', { class: `swatch act-${a.series}` }), `${a.word}${a.amountText}`)),
          withEv ? h('th', { scope: 'col', class: 'numeric', title: 'EV of the selected action against the first action' }, 'EV') : null)),
        h('tbody', null, rows.slice(0, limit).map((c) => h('tr', null, h('th', { scope: 'row', class: 'mono' }, c.hand), h('td', null, c.cls), h('td', { class: 'numeric' }, plain(c.reach, 3)),
          c.strategy.map((s) => h('td', { class: 'numeric' + (s < 0.0005 ? ' dim' : '') }, pct(s))),
          withEv ? h('td', { class: 'numeric' }, c.ev?.[view.action] != null ? plain(c.ev[view.action], 3) : '') : null))))));
  }

  function lockText(decision, index) {
    const lock = decision.frequency_lock;
    if (!lock) return null;
    const target = lock.targets?.[index];
    const actual = lock.actual?.[index];
    const edge = lock.edge?.[index];
    if (target == null && !edge) return actual != null ? `[Freq. Actual: ${(actual * 100).toFixed(1)}%]` : null;
    return `[Freq. Target: ${target == null ? 'auto' : `${(target * 100).toFixed(1)}%`}, Freq. Actual: ${actual == null ? '?' : `${(actual * 100).toFixed(1)}%`}, Edge: ${edge == null ? '0' : `${edge >= 0 ? '+' : '−'}${Math.abs(edge).toFixed(4)}`}]`;
  }

  function drawActions(decision, selected) {
    clear(actionsBox);
    const tree = handTree(hand);
    view.actions.forEach((action, index) => {
      const entry = tree.entryOf(decision.path, index);
      const id = `act-${hand.id}-${index}`;
      const radio = h('input', { type: 'radio', name: `act-${hand.id}`, id, checked: index === selected, onchange: () => selectNode(hand, decision.path, index) });
      const bar = h('span', { class: 'bar' }, h('span', { class: `act-${action.series}` }));
      bar.firstChild.style.width = `${Math.round((action.frequency ?? 0) * 100)}%`;
      const freqLock = lockText(decision, index);
      actionsBox.append(h('div', { class: 'action-row' },
        h('label', { class: 'action-pick', for: id }, radio, h('span', { class: `swatch act-${action.series}` }), h('span', { class: 'action-name' }, `${action.word}${action.amountText}`),
          action.locked ? lockIcon() : null),
        h('span', { class: 'action-freq' }, pct(action.frequency ?? 0), bar),
        h('span', { class: 'action-range', title: action.range || '' }, action.range || (view.combos ? '' : (decision.street ?? 0) > 0 ? 'per bucket of the abstraction' : ''),
          freqLock ? h('span', { class: 'freq-lock' }, freqLock) : null),
        entry?.next
          ? h('button', { type: 'button', class: 'link next', onclick: () => selectNode(hand, entry.childPath, 0) }, `${seatsOf(hand)[entry.next.player]} to act ›`)
          : h('span', { class: 'next end', title: entry?.cut ? 'A viewer save holds the tree one street past the first; load the complete save to see further.' : null }, entry?.cut ? 'Not in this viewer file' : 'End of the hand')));
    });
  }

  function drawCrumbs(decision) {
    const tree = handTree(hand);
    const steps = [];
    for (let at = tree.parentOf(decision.path); at; at = tree.parentOf(at.path)) steps.unshift(at);
    clear(crumbs);
    const start = tree.first;
    crumbs.append(h('li', null, h('button', { type: 'button', class: 'link', onclick: () => selectNode(hand, start.path, 0) }, 'Start')));
    for (const step of steps) {
      const entry = tree.entryOf(step.path, step.index);
      const info = describeEntry(entry, hand.args.big_blind);
      crumbs.append(h('li', null, h('button', { type: 'button', class: 'link', onclick: () => selectNode(hand, step.path, step.index), title: 'Select this action' },
        `${seatsOf(hand)[entry.decision.player]} ${info.word}${info.amountBb != null ? ` ${plain(info.amountBb, 2)}` : ''}`)));
    }
  }

  async function update() {
    const { decision, action } = ctx.selected();
    const mine = ++token;
    tip.hidden = true;
    el.classList.toggle('empty', !decision);
    if (!decision) {
      view = null;
      clear(crumbs);
      clear(actionsBox);
      clear(comboBox);
      clear(notice);
      clear(tools);
      title.textContent = hand.loading ? 'Reading the hand...' : hand.result ? 'No decisions' : 'Not calculated yet';
      legend.textContent = '';
      paint();
      return;
    }
    const street = decision.street ?? 0;
    const detailed = hasDetail(hand);
    view = {
      hand, decision, action, actions: buildActions(hand, decision), combos: null, unit: unitOf(hand),
      reach: detailed && street === 0 && Array.isArray(decision.reach) && decision.reach.length === 169 ? decision.reach : null,
    };
    const { actions } = view;
    title.textContent = `${seatsOf(hand)[decision.player]} to act · ${STREETS[street]}${decision.visits != null ? ` · reached by ${plain(decision.visits, 0)} samples` : ''}`;
    drawCrumbs(decision);
    drawActions(decision, action);
    drawTools();
    clear(notice);
    clear(comboBox);
    comboFilter = null;
    if (decision.reached === false) notice.append(h('p', { class: 'note' }, 'Line not reached: no hand gets to this decision on this board.'));

    const current = actions[action];
    if (street === 0) {
      const combos = current.classes.reduce((sum, f, i) => sum + f * classCombos(CLASS_NAMES[i]), 0);
      legend.textContent = `${current.word}${current.amountText} with a range of ${plain(combos, 1)} hand combinations, making up ${pct(current.frequency ?? 0)} of the combinations that reach this decision.`;
      paint();
      return;
    }

    // After the flop: per combo, on a board.
    const needed = street + 2;
    const board = parseCards(hand.board);
    legend.textContent = `${current.word}${current.amountText}: ${pct(current.frequency ?? 0)} of the hands that reach this decision${decision.buckets ? `, stored for ${decision.buckets} combos` : ''}.`;
    paint();
    if (decision.range == null && isViewerSave(hand) && !viewerHasStrategies(decision)) {
      notice.append(h('p', { class: 'note' }, 'A viewer save holds the tree one street past the first, without the strategies there. Load the complete save (.hrcz) to see this decision.'));
      return;
    }
    if (decision.range == null) {
      // HRC's warning for postflop nodes without averaged strategies.
      averagesWarning(hand).then((warning) => {
        if (mine !== token || !warning) return;
        notice.prepend(h('p', { class: 'note warn' }, warning));
      });
    }
    if (decision.range == null && board.length < needed) {
      notice.append(h('p', { class: 'note' }, `Strategies after the flop depend on the board. Choose ${needed === 3 ? 'a flop' : needed === 4 ? 'a flop and a turn card' : 'all five board cards'} to see this decision hand by hand.`),
        h('button', { type: 'button', onclick: () => chooseBoard(hand).catch((e) => bus.emit('error', e.message)) }, 'Choose board...'));
      return;
    }
    const reading = h('p', { class: 'hint' }, 'Reading the strategies on this board...');
    notice.append(reading);
    try {
      const combos = await loadCombos(hand, decision);
      if (mine !== token) return;
      view.combos = combos;
      const reach = classesOfCombos(combos, () => 1);
      // A class that is on the board but never arrives is greyed like a removed hand.
      view.reach = Array.from(reach.weight, (w, i) => (reach.seen[i] ? (w > 0 ? 1 : 0) : 1));
      actions.forEach((a, index) => {
        a.classes = classesOfCombos(combos, (c) => c.strategy[index]).values;
        const evs = classesOfCombos(combos, (c) => c.ev?.[index] ?? null);
        a.ev = combos.some((c) => c.ev?.[index] != null) ? Array.from(evs.values, (v, i) => (evs.weight[i] > 0 ? v : null)) : null;
      });
      const firstEv = actions[0].ev;
      actions.forEach((a) => {
        // Against the best other action, from the class averages.
        a.evBest = a.ev ? a.ev.map((v, i) => {
          if (v == null) return null;
          let best = null;
          for (const other of actions) if (other !== a && other.ev?.[i] != null) best = best == null ? other.ev[i] : Math.max(best, other.ev[i]);
          if (best == null && firstEv == null) return null;
          return v - (best ?? 0);
        }) : null;
      });
      reading.remove();
      if (!combos.some((c) => c.reach > 0)) notice.append(h('p', { class: 'note' }, 'No hand reaches this decision on this board.'));
      else notice.append(h('p', { class: 'hint' }, `On ${parseCards(hand.board).join(' ')}: each cell is the average over the class's combos, weighted by how often the player gets here with them.`));
      paint();
      drawCombos();
    } catch (e) {
      if (mine !== token) return;
      reading.remove();
      notice.append(h('div', { class: 'error' }, h('strong', null, 'Error'), ` ${e.message}`));
    }
  }

  function drawModes() {
    const list = rangeModes();
    if (!list.includes(mode)) mode = list[0];
    clear(modeSelect).append(...list.map((m) => h('option', { value: m.id }, m.title)));
    modeSelect.value = mode.id;
    modeSelect.hidden = list.length < 2;
  }
  drawModes();

  const el = h('div', { class: 'panel range-panel' },
    crumbs, title, actionsBox,
    h('div', { class: 'grid-block' }, h('div', { class: 'grid-head' }, legend, modeSelect), tools, notice, grid.el, modeLegend, readout),
    comboBox);

  panels.set(hand.id, () => {
    if (!view) return null;
    const action = view.actions[view.action];
    return {
      view, mode, cellOf, usable: view.actions.some((a) => a.classes) && !modeProblem(mode, view),
      title: `${hand.name}: ${seatsOf(hand)[view.decision.player]} ${action.word}${action.amountText} ${view.decision.path} (${mode.title})`,
    };
  });
  const offs = [
    bus.on('commands', () => { if (view) drawTools(); }),
    // Whether a command applies changes with the hand's state (a run starts or ends).
    bus.on('hand', (changed) => { if (changed === hand && view) drawTools(); }),
  ];

  return {
    el,
    update: () => { drawModes(); update(); },
    dispose() {
      offs.forEach((fn) => fn());
      tip.remove();
      panels.delete(hand.id);
    },
  };
}
