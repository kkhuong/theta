// theta app: node commands of the preflop page (HRC's node menu), on push/fold (enumerated) and
// full (Monte Carlo) trees alike. Every change is a step of nash on the live session (solve.js
// applySteps): enumerated hands are solved again after it, Monte Carlo hands sample more when the
// page asks for it (run options).
//
//   nodeMenuItems(page, path, ai)  the menu for the decision at `path` and its action `ai`
//   nodeKey(page, e)               the menu's keys on the page (Ctrl/⌘+C / V, Ctrl+Shift+C / V,
//                                  Alt+E, Alt+L, Alt+B, Ctrl+D, Ctrl+Shift+D); true when handled
//
// page: {
//   decision(path)  { spot, node, acts, deco, seats } of a decision the view holds (null if not)
//   path()          the decision on screen;  action() the action chosen (isolated) or null
//   mc()            a Monte Carlo (full) tree
//   apply(steps, label, { path, iterations })  runs the steps, redraws, shows replies before / after
//   board()         the board of a postflop decision ('' = none)
// }

import { h, field, num, dialog, toast, copyText, fmt, isMac, segmented } from './ui.js';
import { rangeText, classMeans } from './range.js';
import { openRangeEditor } from './editor.js';

const name = (path) => path.slice(1, -1);
const mod = () => (isMac() ? '⌘' : 'Ctrl+');

/** An action's range counting how often each hand gets here (HRC's Copy Range). */
function rangeOf(d, ai) {
  const a = d.node.actions[ai];
  if (a?.range_reached) return a.range_reached;
  const strat = d.acts[ai]?.strategy;
  if (!strat) return a?.range || '';
  const reach = d.node.reach || new Array(169).fill(1);
  return rangeText(Array.from({ length: 169 }, (_, k) => (reach[k] ?? 1) * (strat[k] ?? 0)), 'pio');
}
/** The strategy (how often each hand takes it, once here) as range text. */
const strategyText = (d, ai) => d.node.actions[ai]?.range ?? rangeText(d.acts[ai]?.strategy || [], 'pio');
const labelOf = (d, ai) => d.deco.find((x) => x.index === ai)?.label || d.node.actions[ai]?.action;
const locked = (d, ai) => !!d.node.actions[ai]?.locked;
const postflop = (d) => (d.node.street ?? 0) > 0;

/** "HRC strategy [path]" and one "action: range" line per action (HRC's Copy Strategy). */
function strategyBlock(d, path) {
  return [`HRC strategy ${path}`, ...d.node.actions.map((a, i) => `${a.action}: ${strategyText(d, i)}`)].join('\n');
}

/** Parses a pasted strategy: lines "action: range" (by token or label) -> ranges per action (null: unchanged). */
function parseStrategy(d, textValue) {
  const ranges = d.node.actions.map(() => null);
  let found = 0;
  for (const line of String(textValue).split('\n')) {
    const m = /^\s*([^:]+):\s*(.*)$/.exec(line);
    if (!m || /^HRC strategy/i.test(line)) continue;
    const key = m[1].trim().toLowerCase();
    const i = d.node.actions.findIndex((a, j) => a.action.toLowerCase() === key || String(labelOf(d, j)).toLowerCase() === key);
    if (i >= 0) { ranges[i] = m[2].trim(); found++; }
  }
  return found ? ranges : null;
}

async function readClipboard() {
  try { return await navigator.clipboard.readText(); } catch { return ''; }
}

async function textDialog(title, note, initial, okLabel) {
  const ta = h('textarea', { class: 'mono', rows: 8, spellcheck: 'false', 'aria-label': title }, initial || '');
  const ok = await dialog({ title, body: [h('p', { class: 'small muted' }, note), ta], buttons: [['Cancel', null], [okLabel, true, 'primary']] });
  return ok ? ta.value.trim() : null;
}

// ---------- the commands ----------

export const COMMANDS = {
  async copyRange(page, path, ai) {
    const d = page.decision(path);
    await copyText(rangeOf(d, ai), `Copied the range of ${labelOf(d, ai)}`);
  },
  async pasteRange(page, path, ai) {
    const d = page.decision(path);
    const t = await textDialog(`Paste the range of ${labelOf(d, ai)}`, 'The range counts how often each hand gets here (as Copy range gives it): the strategy is this divided by the hands that arrive. The action is locked.', await readClipboard(), 'Lock this range');
    if (!t) return;
    await page.apply([{ lock: { node: name(path), action: ai, range: t, of: 'range', ...boardOf(page, d) } }], `Pasted and locked ${labelOf(d, ai)}`, { path });
  },
  async copyStrategy(page, path) {
    const d = page.decision(path);
    await copyText(strategyBlock(d, path), 'Copied the strategy of this decision');
  },
  async pasteStrategy(page, path) {
    const d = page.decision(path);
    const t = await textDialog('Paste a strategy', 'Lines "action: range" (as Copy strategy gives them), for every action or some; the actions named are locked.', await readClipboard(), 'Lock');
    if (!t) return;
    const ranges = parseStrategy(d, t);
    if (!ranges) { toast('No line names an action of this decision ("F: ..." or "R250: ...").', 'error'); return; }
    const named = ranges.filter((x) => x != null).length;
    const steps = named === 1
      ? [{ lock: { node: name(path), action: ranges.findIndex((x) => x != null), range: ranges.find((x) => x != null), ...boardOf(page, d) } }]
      : [{ set_strategy: { node: name(path), ranges, lock: true, ...boardOf(page, d) } }];
    await page.apply(steps, 'Pasted and locked the strategy', { path });
  },
  async editRange(page, path, ai, { lock = true } = {}) {
    const d = page.decision(path);
    const strat = Array.from({ length: 169 }, (_, k) => (d.node.reach?.[k] > 0 || !d.node.reach ? (d.acts[ai].strategy?.[k] ?? 0) : 0));
    const w = await openRangeEditor({ title: `${lock ? 'Lock' : 'Set'}: how often each hand takes ${labelOf(d, ai)}`, initial: strat });
    if (!w) return;
    const range = rangeText(classMeans(w), 'pio') || 'AA:0';
    const steps = lock
      ? [{ lock: { node: name(path), action: ai, range, ...boardOf(page, d) } }]
      : [{ set_strategy: { node: name(path), ranges: d.node.actions.map((_, i) => (i === ai ? range : null)), lock: false, ...boardOf(page, d) } }];
    await page.apply(steps, lock ? `Locked ${labelOf(d, ai)} as edited` : `Set ${labelOf(d, ai)} (not locked)`, { path });
  },
  async toggleLock(page, path, ai) {
    const d = page.decision(path);
    if (locked(d, ai)) {
      await page.apply([{ unlock: { node: name(path), action: ai } }], `Unlocked ${labelOf(d, ai)}`, { path });
      return;
    }
    const range = page.mc() ? 'current' : strategyText(d, ai) || 'AA:0';
    await page.apply([{ lock: { node: name(path), action: ai, range } }], `Locked ${labelOf(d, ai)} as played`, { path });
  },
  async unlockAll(page, path) {
    const d = page.decision(path);
    const steps = d.node.actions.map((a, i) => (a.locked ? { unlock: { node: name(path), action: i } } : null)).filter(Boolean);
    if (!steps.length) { toast('Nothing is locked here.'); return; }
    await page.apply(steps, 'Unlocked this decision', { path });
  },
  async setStrategy(page, path) {
    const d = page.decision(path);
    const boxes = d.node.actions.map((a, i) => {
      const ta = h('textarea', { class: 'mono', rows: 2, spellcheck: 'false', 'aria-label': `${labelOf(d, i)} range` }, strategyText(d, i));
      const edit = h('button', { type: 'button', class: 'btn ghost sm' }, 'Edit…');
      edit.addEventListener('click', async () => {
        const w = await openRangeEditor({ title: `How often each hand takes ${labelOf(d, i)}`, initial: d.acts[i].strategy });
        if (w) ta.value = rangeText(classMeans(w), 'pio');
      });
      return { ta, row: h('div', { class: 'ns-row' }, h('div', { class: 'row', style: { justifyContent: 'space-between', alignItems: 'center' } }, h('span', null, h('span', { class: 'sw', style: { background: d.deco.find((x) => x.index === i)?.color } }), ' ', labelOf(d, i)), edit), ta) };
    });
    const lockBox = h('input', { type: 'checkbox', checked: true });
    const ok = await dialog({
      title: 'Set the strategy of this decision',
      dirty: true,
      body: [h('p', { class: 'small muted' }, 'One range per action: how often each hand takes it once here. An empty box leaves the action as it is.'), ...boxes.map((b) => b.row), h('label', { class: 'check' }, lockBox, 'Lock the actions')],
      buttons: [['Cancel', null], ['Set', true, 'primary']], width: 640,
    });
    if (!ok) return;
    const ranges = boxes.map((b) => b.ta.value.trim() || null);
    await page.apply([{ set_strategy: { node: name(path), ranges, lock: lockBox.checked, ...boardOf(page, d) } }], 'Set the strategy', { path });
  },
  async frequencyLock(page, path) {
    const decision = page.decision(path);
    const mc = page.mc();
    let mode = 'freq';
    const inputs = decision.node.actions.map((_, action) => num('', { min: 0, max: 100, step: 0.1, label: `${labelOf(decision, action)} target`, width: '90px' }));
    const hint = h('p', { class: 'small muted' });
    const setHint = () => { hint.textContent = mode === 'freq' ? `Target % of the hands that get here, per action; empty: Auto (the others share the rest). ${mc ? 'The server keeps sampling to these frequencies; ranges nodelocked at this decision are let go.' : 'The hands that lose least by it change their play, as with a nodelock after the flop; another action\'s nodelock stays while that leaves one free. The spot is then solved on.'}` : 'An edge per action in the display unit: the action is taken by the hands whose EV for it is at least this much better than the alternatives; empty: none.'; };
    setHint();
    // (An edge steers the sampling: a push/fold solve has none.)
    const seg = mc && segmented([['freq', 'Frequency'], ['edge', 'Edge']], mode, (chosen) => { mode = chosen; setHint(); }, { label: 'Lock by', small: true });
    const ok = await dialog({
      title: 'Frequency lock',
      body: [seg || null, hint, h('div', { class: 'grid2' }, decision.deco.map(({ index, label }) => field(`${label} (now ${fmt.pct1(decision.acts[index].frequency)})`, inputs[index])))],
      buttons: [['Cancel', null], ['Reset', 'reset'], ['Lock', true, 'primary']],
    });
    if (!ok) return;
    const typed = ok === 'reset' ? [] : inputs.map((field) => (field.value === '' ? null : Number(field.value)));
    const lock = ok === 'reset'
      ? { node: name(path), targets: decision.node.actions.map(() => -1), edge: [] }
      : mode === 'freq'
        ? { node: name(path), targets: typed.map((percent) => (percent == null ? -1 : Math.max(0, Math.min(100, percent)) / 100)), edge: [] }
        : { node: name(path), targets: decision.node.actions.map(() => -1), edge: typed.map((edge) => edge ?? 0) };
    const nothingAsked = typed.every((number) => !number && !(mode === 'freq' && number === 0));
    await page.apply([{ frequency_lock: lock }], nothingAsked ? 'Frequency lock removed' : 'Frequency lock set', { path });
  },
  async bestResponse(page, path, ai) {
    const d = page.decision(path);
    await page.apply([{ best_response: { node: name(path), action: ai } }], `${labelOf(d, ai)}: best response, locked`, { path });
  },
  async prune(page, path, ai) {
    const d = page.decision(path);
    const ok = await dialog({ title: 'Prune action', body: h('p', null, `Take ${labelOf(d, ai)} out of this decision? Its hands go to the other actions.`), buttons: [['Cancel', null], ['Prune', true, 'danger']] });
    if (ok) await page.apply([{ prune: { node: name(path), action: ai } }], `Pruned ${labelOf(d, ai)}`, { path });
  },
  async pruneChildren(page, path, ai) {
    const d = page.decision(path);
    const ok = await dialog({ title: 'Prune children', body: h('p', null, `Prune the unused actions below ${labelOf(d, ai)}?`), buttons: [['Cancel', null], ['Prune', true, 'danger']] });
    if (ok) await page.apply([{ prune_children: { node: name(path), action: ai } }], `Pruned below ${labelOf(d, ai)}`, { path });
  },
  async reset(page, path, kind) {
    const ok = await dialog({
      title: kind === 'all' ? 'Reset regret' : 'Reset strategies',
      body: h('p', null, kind === 'all' ? 'Forget everything sampled (regrets and strategies) on the whole hand? Sample again afterwards.' : 'Forget the average strategies (the EVs stay) on the whole hand, so the next samples count alone?'),
      buttons: [['Cancel', null], ['Reset', true, 'danger']],
    });
    if (ok) await page.apply([{ reset: kind }], kind === 'all' ? 'Regrets reset' : 'Strategies reset', { path, iterations: 0 });
  },
};

/** Monte Carlo postflop decisions map a range onto their buckets through the board. */
function boardOf(page, d) {
  const b = page.board?.();
  return page.mc() && postflop(d) && b ? { board: b } : {};
}

/** The node menu of the decision at `path` with action `ai` (the action the commands act on). */
export function nodeMenuItems(page, path, ai) {
  const d = page.decision(path);
  if (!d) return [];
  const mc = page.mc();
  const run = (fn) => () => fn().catch?.((e) => toast(e, 'error'));
  const a = labelOf(d, ai);
  const isLocked = locked(d, ai);
  const needsBoard = mc && postflop(d) && !page.board?.();
  const m = mod();
  return [
    { group: `${d.seats[d.node.player] || ''}, ${a}` },
    { label: 'Copy range', keys: `${m}C`, run: run(() => COMMANDS.copyRange(page, path, ai)) },
    { label: 'Paste range…', keys: `${m}V`, disabled: needsBoard, run: run(() => COMMANDS.pasteRange(page, path, ai)) },
    { label: 'Copy strategy', keys: `${m}⇧C`, run: run(() => COMMANDS.copyStrategy(page, path)) },
    { label: 'Paste strategy…', keys: `${m}⇧V`, disabled: needsBoard, run: run(() => COMMANDS.pasteStrategy(page, path)) },
    { sep: true },
    { label: 'Edit range and lock…', keys: 'Alt+E', disabled: needsBoard, run: run(() => COMMANDS.editRange(page, path, ai)) },
    { label: 'Edit range without locking…', disabled: needsBoard, run: run(() => COMMANDS.editRange(page, path, ai, { lock: false })) },
    { label: isLocked ? `Unlock ${a}` : `Lock ${a} as played`, keys: 'Alt+L', run: run(() => COMMANDS.toggleLock(page, path, ai)) },
    { label: 'Unlock this decision', disabled: !d.node.actions.some((x) => x.locked), run: run(() => COMMANDS.unlockAll(page, path)) },
    { label: 'Set strategy of the decision…', disabled: needsBoard, run: run(() => COMMANDS.setStrategy(page, path)) },
    { label: 'Frequency lock…', run: run(() => COMMANDS.frequencyLock(page, path)) },
    { label: 'Best response', keys: 'Alt+B', disabled: postflop(d), title: 'The hands whose EV for this action is at least the first action\'s take it; locked', run: run(() => COMMANDS.bestResponse(page, path, ai)) },
    mc ? { sep: true } : null,
    mc ? { label: `Prune ${a}`, keys: `${m}D`, run: run(() => COMMANDS.prune(page, path, ai)) } : null,
    mc && !postflop(d) ? { label: 'Prune children', keys: `${m}⇧D`, run: run(() => COMMANDS.pruneChildren(page, path, ai)) } : null,
    mc ? { label: 'Reset strategies (whole hand)…', run: run(() => COMMANDS.reset(page, path, 'sums')) } : null,
    mc ? { label: 'Reset regret (whole hand)…', run: run(() => COMMANDS.reset(page, path, 'all')) } : null,
  ].filter(Boolean);
}

/** The node commands' keys on the page. */
export function nodeKey(page, e) {
  const path = page.path();
  if (!path) return false;
  const d = page.decision(path);
  if (!d) return false;
  const ai = page.action() ?? d.deco.find((x) => x.kind !== 'fold')?.index ?? 0;
  const k = e.key.toLowerCase();
  const c = e.metaKey || e.ctrlKey;
  const go = (p) => { p.catch?.((err) => toast(err, 'error')); return true; };
  if (c && !e.altKey && k === 'c' && !e.shiftKey) return go(COMMANDS.copyRange(page, path, ai));
  if (c && !e.altKey && k === 'c' && e.shiftKey) return go(COMMANDS.copyStrategy(page, path));
  if (c && !e.altKey && k === 'v' && !e.shiftKey) return go(COMMANDS.pasteRange(page, path, ai));
  if (c && !e.altKey && k === 'v' && e.shiftKey) return go(COMMANDS.pasteStrategy(page, path));
  if (c && !e.altKey && k === 'd' && page.mc()) return go(e.shiftKey ? COMMANDS.pruneChildren(page, path, ai) : COMMANDS.prune(page, path, ai));
  if (e.altKey && !c && !e.shiftKey) {
    // Alt changes the character on a Mac keyboard: read the key's code.
    const code = e.code || '';
    if (code === 'KeyE' || k === 'e') return go(COMMANDS.editRange(page, path, ai));
    if (code === 'KeyL' || k === 'l') return go(COMMANDS.toggleLock(page, path, ai));
    if (code === 'KeyB' || k === 'b') return go(COMMANDS.bestResponse(page, path, ai));
  }
  return false;
}
