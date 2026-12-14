// What the dialogs of the Hand menu share (node-details.js, hand-exports.js,
// hand-postflop.js, hand-branch.js, viewer.js): the file an operation reads a
// hand from, the selected node as the operations name it, results as a
// download or a file on the server, and a job that shows in the hand's banner.
//
// A Monte Carlo hand is kept by the server as a live session (mclive.js): the
// operations that read it take `path: await handPath(hand)` ("live:<id>"), and
// what changes it is a run on the session (runHandLive). `hand.work` is its
// working file, which the server writes now and then.

import { fs, joinPath, run as callOp, splitPath } from '../api.js';
import { registerCommand } from '../commands.js';
import { h, copyText, uid } from '../dom.js';
import { describeEntry, handTree, seatsOf, STREETS } from '../hand.js';
import { runJob, runs } from '../jobs.js';
import { isMcLive, mcReopen, mcRun, mcView } from '../mclive.js';
import { bus, selectNode, updateHand } from '../state.js';
import { boardEl, parseCards, pickBoard } from '../widgets/cards.js';
import { downloadFile, pickFile } from '../widgets/filepicker.js';
import { confirmDialog } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';

/** The stylesheet of these dialogs; added once, from this module, so index.html stays as it is. */
export function ensureStyles() {
  if (document.querySelector('link[data-hm]')) return;
  document.head.append(h('link', { rel: 'stylesheet', href: 'handmenu.css', 'data-hm': '1' }));
}

/** The file that holds the solved hand: the working copy, or a viewed hand's own file. */
export const sourceOf = (hand) => hand?.work || (hand?.viewer ? hand.file?.path : null) || null;

/** A Monte Carlo hand with a file behind it. */
export const isSolved = (hand) => !!hand && hand.engine === 'monte_carlo' && !!sourceOf(hand) && !!hand.result;

/** .. that is a complete save (not opened for viewing). */
export const isComplete = (hand) => isSolved(hand) && !hand.viewer && !!hand.work;

/** '[F, R250]' -> 'F, R250', as the operations take a node. */
export const nodeArg = (path) => String(path || '[]').slice(1, -1);

/** The selected decision and action of a hand: { tree, decision, action, entry } or null. */
export function selectionOf(hand) {
  if (!hand?.result) return null;
  const tree = handTree(hand);
  const decision = tree.byPath.get(hand.selection.path) || tree.first;
  if (!decision) return null;
  const action = Math.min(hand.selection.action, decision.actions.length - 1);
  return { tree, decision, action, entry: tree.entryOf(decision.path, action) };
}

/** "SB Raise 2.5" for an action row. */
export function entryText(hand, entry) {
  const info = describeEntry(entry, hand.args.big_blind);
  return `${seatsOf(hand)[entry.decision.player]} ${info.word}${info.amountBb != null ? ` ${Number(info.amountBb.toFixed(2))}` : ''}`;
}

/** The line that leads to a decision, as text: "BU Fold › SB Raise 2.5 › BB Call". */
export function lineText(hand, path, upToAction) {
  const tree = handTree(hand);
  const steps = [];
  for (let at = tree.parentOf(path); at; at = tree.parentOf(at.path)) steps.unshift(entryText(hand, tree.entryOf(at.path, at.index)));
  if (upToAction != null) {
    const entry = tree.entryOf(path, upToAction);
    if (entry) steps.push(entryText(hand, entry));
  }
  const start = tree.first && tree.first.path !== '[]' && !tree.parentOf(tree.first.path) ? `after ${nodeArg(tree.first.path)}` : 'Start';
  return steps.length ? steps.join(' › ') : start;
}

export const streetOf = (decision) => STREETS[decision?.street ?? 0];

/** Cards a decision's street needs on the board. */
export const cardsNeeded = (decision) => ((decision?.street ?? 0) > 0 ? decision.street + 2 : 0);

/** Registers a command in the Hand menu and, with `node`, a twin in the context menu of the tree. */
export function registerHandCommand(command, node) {
  registerCommand({ menu: 'Hand', ...command });
  if (!node) return;
  registerCommand({
    ...command, keys: undefined, id: `node.${command.id}`, menu: 'node', group: node.group ?? 5, order: node.order ?? command.order,
    title: node.title || command.title,
    enabled: (ctx) => (command.enabled ? command.enabled({ ...ctx, hand: ctx.node?.hand || ctx.hand }) : true),
    run(ctx) {
      const { hand, decision, action } = ctx.node;
      selectNode(hand, decision.path, action);
      return command.run({ ...ctx, hand });
    },
  });
}

// ---- results as files ----

/** Hands a text to the browser as a download. */
export function downloadText(name, text, type = 'text/plain') {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const link = h('a', { href: url, download: name, hidden: true });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

/** A path in a folder of its own in the server's work directory, for a result that is fetched as a download. */
export async function scratchPath(name) {
  const info = await fs.info();
  const dir = await fs.mkdir(joinPath(info.work, `out-${Date.now().toString(36)}`, info.separator));
  return joinPath(dir.path, name.replace(/[\\/:*?"<>|]+/g, ' '), info.separator);
}

/**
 * Where a written file goes: radio buttons "Download to this computer" / "Save on the server".
 * target.resolve(name, filter) -> { path, download } or null when the file dialog was cancelled;
 * target.deliver(resolved) fetches the download.
 */
export function outputTarget(label = 'Where to') {
  const name = uid('out');
  const download = h('input', { type: 'radio', name, id: uid('o'), checked: true });
  const server = h('input', { type: 'radio', name, id: uid('o') });
  const el = h('fieldset', { class: 'hm-output' }, h('legend', null, label),
    h('div', { class: 'field check' }, download, h('label', { for: download.id }, 'Download to this computer')),
    h('div', { class: 'field check' }, server, h('label', { for: server.id }, 'Save to a file on the server\'s machine...')));
  return {
    el,
    async resolve(fileName, filter) {
      if (download.checked) return { path: await scratchPath(fileName), download: true, name: fileName };
      const path = await pickFile({ mode: 'save', title: 'Save', filters: [filter], name: fileName });
      return path ? { path, download: false, name: splitPath(path).name } : null;
    },
    deliver(resolved) {
      if (resolved.download) {
        downloadFile(resolved.path);
        // The copy in the work directory has served its purpose once the browser has fetched it.
        setTimeout(() => fs.remove(resolved.path), 120000);
        toast(`Downloading ${splitPath(resolved.path).name}`);
      } else {
        toast(`Saved ${resolved.path}`);
      }
    },
  };
}

/** A read-only text with Copy, Download and Save on the server. */
export function textResult(text, { name = 'export.txt', filter = { label: 'Text', ext: ['txt'] }, rows = 14, type } = {}) {
  const area = h('textarea', { class: 'hm-text', readOnly: true, rows, spellcheck: false, 'aria-label': 'Result', value: text });
  const el = h('div', { class: 'hm-result' }, area,
    h('div', { class: 'tool-row' },
      h('button', { type: 'button', onclick: async () => toast((await copyText(area.value)) ? 'Copied' : 'The browser refused access to the clipboard') }, 'Copy'),
      h('button', { type: 'button', onclick: () => downloadText(name, area.value, type) }, 'Download'),
      h('button', {
        type: 'button',
        async onclick() {
          const path = await pickFile({ mode: 'save', title: 'Save', filters: [filter], name });
          if (!path) return;
          try {
            await fs.write(path, area.value, true);
            toast(`Saved ${path}`);
          } catch (e) {
            bus.emit('error', e.message);
          }
        },
      }, 'Save on the server...')));
  return { el, set(value) { area.value = value; }, get: () => area.value };
}

// ---- boards ----

/** A board field: text input, the cards as faces, and a button to the card picker. */
export function boardField({ value = '', fixed = '', min = 0, max = 5, onChange } = {}) {
  const input = h('input', { type: 'text', value, spellcheck: false, autocomplete: 'off', placeholder: 'e.g. As9c7h', class: 'hm-board-input', id: uid('board') });
  const faces = h('span', { class: 'hm-board-faces' });
  const draw = () => {
    const cards = parseCards(input.value);
    faces.replaceChildren(cards.length ? boardEl(cards) : '');
  };
  const set = (text) => {
    input.value = parseCards(text).join('');
    draw();
    onChange?.(input.value);
  };
  input.addEventListener('input', draw);
  input.addEventListener('change', () => set(input.value));
  const pick = h('button', {
    type: 'button',
    async onclick() {
      const board = await pickBoard({ title: 'Board', min, max, value: input.value || fixed, fixed });
      if (board != null) set(board);
    },
  }, 'Pick cards...');
  draw();
  const el = h('div', { class: 'hm-board' }, input, pick, faces);
  return { el, input, get: () => parseCards(input.value).join(''), set };
}

// ---- jobs ----

/**
 * Runs an operation on a hand as a job that shows in the hand's banner and in the status line,
 * with Cancel. Resolves to the job's result.
 */
export async function runHandJob(hand, operation, args, status) {
  if (hand.run) throw new Error('This hand is being calculated already.');
  const control = {};
  const set = (patch) => {
    hand.run = patch ? { ...(hand.run || {}), ...patch } : null;
    bus.emit('run', hand);
  };
  runs.add(hand);
  set({ state: 'running', control, startedAt: Date.now(), status, fraction: null, options: {} });
  bus.emit('hand', hand);
  try {
    return await runJob(operation, args, {
      control,
      onProgress: (p) => set({ state: control.cancelled ? 'cancelling' : 'running', fraction: p.fraction, status: p.status || status, ci: p.ci, timeLeftMs: p.time_left_ms, elapsedMs: p.elapsed_ms }),
    });
  } finally {
    runs.delete(hand);
    set(null);
    bus.emit('hand', hand);
  }
}

/**
 * A run on a hand the server keeps (load's arguments: solve_branch, add_branch, ..), shown in the
 * hand's banner with Cancel, as runHandJob shows a job. Resolves to load's result.
 */
export async function runHandLive(hand, args, status) {
  if (hand.run) throw new Error('This hand is being calculated already.');
  const control = {};
  const set = (patch) => {
    hand.run = patch ? { ...(hand.run || {}), ...patch } : null;
    bus.emit('run', hand);
  };
  runs.add(hand);
  set({ state: 'running', control, startedAt: Date.now(), status, fraction: null, options: {} });
  bus.emit('hand', hand);
  try {
    const answer = await mcRun(hand, args, {
      control,
      onProgress: (p) => set({ state: control.cancelled ? 'cancelling' : 'running', fraction: p.fraction, status: p.status || status, ci: p.ci, timeLeftMs: p.time_left_ms, elapsedMs: p.elapsed_ms }),
    });
    return answer.result;
  } finally {
    runs.delete(hand);
    set(null);
    bus.emit('hand', hand);
  }
}

/** Reads the hand's working file again after an operation changed it. */
export async function reloadHand(hand, patch = {}) {
  let result;
  if (isMcLive(hand)) {
    await mcReopen(hand);
    result = await mcView(hand, {});
  } else {
    result = await callOp('load', { path: hand.work });
  }
  updateHand(hand, { result, dirty: true, ...patch });
  return result;
}

/**
 * HRC's check before a run on a selected subtree: a line that is rarely reached is asked about
 * first, one that is never reached is refused (the server's error). `node` as nodeArg() gives it.
 * Resolves to whether to sample.
 */
export async function confirmBranch(hand, node) {
  const check = isMcLive(hand)
    ? await mcView(hand, { check_branch: node })
    : await callOp('load', { path: hand.work, iterations: 0, solve_branch: { node, iterations: 0, reset: 'none' } });
  for (const warning of check.warnings || []) {
    if (!(await confirmDialog([warningText(warning), 'Sample the selected subtree anyway?'], { title: 'Selected subtree', okLabel: 'Sample anyway' }))) return false;
  }
  return true;
}

export const warningText = (w) => (typeof w === 'string' ? w : w?.text || w?.message || JSON.stringify(w));
