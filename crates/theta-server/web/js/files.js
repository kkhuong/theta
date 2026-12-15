// The File menu and the hand management of the Hand menu: new, open, view,
// save, save as, rename, duplicate, close, recent files, and restoring the
// session after a reload.
//
// A solved Monte Carlo hand lives in a .theta file (theta's format, the default) or a .hrcz (HRC's). Until the user saves it
// somewhere, that file is in the server's work directory (hand.work); "Load
// Hand" works on a copy there too, so the user's file only changes on Save.
// While the hand is open the server keeps it in memory (mclive.js) and writes
// the working file now and then; Save writes the user's file from memory.

import { fs, joinPath, run, splitPath } from './api.js';
import { registerCommand } from './commands.js';
import { h } from './dom.js';
import { tagged, viewArgs } from './detail.js';
import { createHand } from './hand.js';
import { buildTree, dealsOf, replaySession, workPath } from './jobs.js';
import { isMcLive, mcSave, mcView } from './mclive.js';
import { confirmMemory } from './memory.js';
import { defaultHandArgs } from './views/preferences.js';
import { addHand, bus, hands, recent, removeHand, savedSession, setStatus, updateHand } from './state.js';
import { downloadFile, pickFile } from './widgets/filepicker.js';
import { confirmDialog, messageDialog, openModal, promptDialog } from './widgets/modal.js';
import { toast } from './widgets/toast.js';
import { closeTab, openTab, retitle, tabs } from './workspace.js';

export const HAND_FILTERS = [
  { label: 'Hands', ext: ['theta', 'hrcz', 'hrcv'] },
  { label: 'Hands and hand configs', ext: ['theta', 'hrcz', 'hrcv', 'json'] },
];

export function showHand(hand) {
  return openTab({ kind: 'hand', id: `hand:${hand.id}`, params: { handId: hand.id } });
}

/** Opens the hand setup wizard: for a new hand, or pre-filled from arguments. */
export function openWizard({ engine, args, name, notes, history } = {}) {
  const id = `wizard:${Date.now()}`;
  return openTab({ kind: 'wizard', id, persist: false, params: { engine, args, name, notes, history } });
}

/** HRC's name rule: 1 to 100 characters, none of \ / ' " < >. */
export function nameProblem(name) {
  const text = name.trim();
  if (text.length < 1 || text.length > 100) return 'The name must have 1 to 100 characters.';
  if (/[\\/'"<>]/.test(text)) return 'Name contains invalid characters.';
  return null;
}

/** Creates the hand of a finished wizard, builds its tree and shows it. */
export async function createFromWizard({ name, args, engine, history = null }) {
  const hand = createHand({ name, engine, args, dirty: true, history });
  await buildTree(hand);
  addHand(hand);
  showHand(hand);
  return hand;
}

// ---- opening ----

async function configOf(path) {
  const config = await run('hand_config', { path });
  return { args: config.nash, notes: config.notes || [], restored: config.tree_restored !== false };
}

/** "Load Hand": a complete save, opened for further calculation. */
export async function loadHand(path) {
  const { ext, stem } = splitPath(path);
  if (ext === 'json') return startFromFile(path);
  if (ext === 'hrcv') return viewHand(path);
  for (const open of hands.values()) if (open.file?.path === path && !open.viewer) return showHand(open);
  setStatus(`Loading ${path}...`);
  const { args, notes } = await configOf(path);
  const hand = createHand({ name: stem, engine: 'monte_carlo', args, notes, file: { path } });
  if (!(await confirmMemory(hand, 'load'))) {
    setStatus('');
    return null;
  }
  const work = await workPath(hand);
  await run('duplicate_hand', { path, to: work, overwrite: true });
  hand.work = work;
  // The server reads the copy and keeps the hand in memory.
  const result = tagged(await mcView(hand, viewArgs()));
  Object.assign(hand, { result, version: 1 });
  addHand(hand);
  recent.add(path);
  showHand(hand);
  setStatus(`Loaded ${path}`);
  return hand;
}

/** "View Hand": a viewer save or a complete one, read-only. */
export async function viewHand(path) {
  const { stem } = splitPath(path);
  setStatus(`Opening ${path}...`);
  const [{ args, notes }, result] = await Promise.all([configOf(path), run('load', { path })]);
  const hand = createHand({ name: stem, engine: 'monte_carlo', args, notes, file: { path }, viewer: true, result, version: 1 });
  addHand(hand);
  recent.add(path);
  showHand(hand);
  setStatus(`Opened ${path} for viewing`);
  return hand;
}

/** "Start Hand from Save File": the wizard, filled with the settings of a file. */
export async function startFromFile(path) {
  const { args, notes } = await configOf(path);
  recent.add(path);
  return openWizard({ args, engine: args.engine, name: `From ${splitPath(path).stem}`, notes });
}

/**
 * "Start New Calculation": the wizard, filled with the settings of the open hand. A hand read
 * from a file carries the remarks of `hand_config` (HRC's warnings that the bet sizing came from
 * a tree script or a file of an older version and is not in the settings); they are shown again.
 * A hand set up here has every setting in its arguments, a script's source included.
 */
export function startFromHand(hand) {
  return openWizard({ args: structuredClone(hand.args), engine: hand.engine, name: hand.name, notes: [...(hand.notes || [])], history: hand.history || null });
}

export async function openPath(path) {
  const { ext } = splitPath(path);
  if (ext === 'json') return startFromFile(path);
  if (ext === 'hrcv') return viewHand(path);
  return loadHand(path);
}

// ---- saving ----

const canSaveComplete = (hand) => hand.engine === 'monte_carlo' && !!hand.work && !hand.viewer;

async function writeComplete(hand, path) {
  // Written from the hand the server keeps; the working file is the server's to write.
  if (isMcLive(hand)) await mcSave(hand, path === hand.work ? {} : { path });
  else if (path !== hand.work) await run('duplicate_hand', { path: hand.work, to: path, overwrite: true });
}

export async function saveHand(hand) {
  const ext = hand.file ? splitPath(hand.file.path).ext : '';
  if (hand.viewer) return saveHandAs(hand);
  if ((ext === 'hrcz' || ext === 'theta') && canSaveComplete(hand)) {
    await writeComplete(hand, hand.file.path);
  } else if (ext === 'json') {
    await run('hand_config', { nash: hand.args, save: hand.file.path });
  } else {
    return saveHandAs(hand);
  }
  updateHand(hand, { dirty: false });
  setStatus(`Saved ${hand.file.path}`);
  toast(`Saved ${splitPath(hand.file.path).name}`);
  return true;
}

const FORMATS = [
  { id: 'theta', label: 'theta Save (.theta)', hint: 'theta\'s own format: the whole hand, exact, about a quarter of the size of a .hrcz; it can be loaded and calculated further.', ok: canSaveComplete, no: 'Needs a Monte Carlo hand that has been built.' },
  { id: 'theta16', ext: 'theta', label: 'theta Strategies (.theta, 16-bit)', hint: 'The average strategies in 16 bits: several times smaller again, for viewing (sampling on starts from them).', ok: canSaveComplete, no: 'Needs a Monte Carlo hand that has been built.' },
  { id: 'hrcz', label: 'Complete Save (.hrcz)', hint: 'The whole hand with everything sampled; it can be loaded and calculated further.', ok: canSaveComplete, no: 'Needs a Monte Carlo hand that has been built.' },
  { id: 'hrcv', label: 'Viewer Save (.hrcv)', hint: 'The strategies of the first street and the tree one street further: small, for viewing only.', ok: (hand) => hand.engine === 'monte_carlo' && (!!hand.work || !!hand.file), no: 'Needs a Monte Carlo hand.' },
  { id: 'json', label: 'Hand Config (.json)', hint: 'The settings of the hand without results, to start new calculations from.', ok: () => true },
];

/** "Save As": choose one of HRC's three formats, then the file. `only` skips the choice. */
export async function saveHandAs(hand, only) {
  let format = only;
  if (!format) {
    const usable = FORMATS.filter((f) => f.ok(hand));
    let chosen = usable[0].id;
    const body = h('fieldset', { class: 'choices' }, h('legend', null, 'Format'), FORMATS.map((f) => {
      const ok = f.ok(hand);
      const input = h('input', { type: 'radio', name: 'save-format', id: `save-format-${f.id}`, value: f.id, checked: f.id === chosen, disabled: !ok, onchange: () => { chosen = f.id; } });
      return h('div', { class: 'field check' }, input, h('label', { for: input.id }, f.label), h('p', { class: 'hint' }, ok ? f.hint : `${f.hint} ${f.no}`));
    }));
    format = await openModal({ title: `Save "${hand.name}" as`, body, width: 520, buttons: [{ label: 'Cancel', value: null }, { label: 'Choose file...', primary: true, onClick: () => chosen }] }).result;
    if (!format) return false;
  }
  const spec = FORMATS.find((f) => f.id === format);
  const ext = spec.ext || format;
  const path = await pickFile({ mode: 'save', title: `Save as ${spec.label}`, filters: [{ label: spec.label.replace(/ \(.*/, ''), ext: [ext] }], name: `${hand.name}.${ext}`, start: hand.file ? splitPath(hand.file.path).dir : undefined });
  if (!path) return false;
  if (format === 'theta16') {
    // A copy for viewing: the hand keeps its own file.
    if (isMcLive(hand)) await mcSave(hand, { path, precision: 'strategy16' });
    else await run('convert', { input: hand.work, output: path, precision: 'strategy16' });
  } else if (format === 'hrcz' || format === 'theta') {
    await writeComplete(hand, path);
    updateHand(hand, { file: { path }, name: splitPath(path).stem, dirty: false });
  } else if (format === 'hrcv') {
    const source = hand.work || hand.file.path;
    if (splitPath(source).ext === 'hrcv') await run('duplicate_hand', { path: source, to: path, overwrite: true });
    else if (isMcLive(hand)) await mcSave(hand, { path, viewer: true });
    else await run('load', { path: source, save_viewer: path });
  } else {
    await run('hand_config', { nash: hand.args, save: path });
    if (!canSaveComplete(hand)) updateHand(hand, { file: { path }, name: splitPath(path).stem, dirty: false });
  }
  recent.add(path);
  retitle();
  setStatus(`Saved ${path}`);
  toast(`Saved ${splitPath(path).name}`);
  return true;
}

export async function renameHand(hand) {
  const name = await promptDialog({
    title: 'Rename Hand', label: 'New name', value: hand.name, okLabel: 'Rename',
    hint: hand.file ? 'The file is renamed with the hand; it keeps its folder and extension.' : null,
    async validate(text) {
      const problem = nameProblem(text);
      if (problem || !hand.file || text.trim() === hand.name) return problem;
      const { dir, ext } = splitPath(hand.file.path);
      const info = await fs.info();
      const target = await fs.stat(joinPath(dir, `${text.trim()}.${ext}`, info.separator));
      return target.exists ? 'A file with this name exists already.' : null;
    },
  });
  if (!name || name.trim() === hand.name) return;
  const patch = { name: name.trim() };
  if (hand.file) {
    const renamed = await run('rename_hand', { path: hand.file.path, name: name.trim() });
    recent.remove(hand.file.path);
    recent.add(renamed.path);
    patch.file = { path: renamed.path };
  } else {
    patch.dirty = true;
  }
  updateHand(hand, patch);
  retitle();
}

export async function duplicateHand(hand) {
  if (!hand.viewer && !(await confirmMemory(hand, 'duplicate'))) return null;
  const copy = createHand({ name: `Copy of ${hand.name}`, engine: hand.engine, args: structuredClone(hand.args), notes: [...hand.notes], dirty: true, board: hand.board, selection: { ...hand.selection }, session: hand.session ? structuredClone(hand.session) : null, history: hand.history || null });
  if (hand.engine === 'monte_carlo' && (hand.work || hand.file)) {
    const source = hand.work || hand.file.path;
    if (splitPath(source).ext === 'hrcv') {
      copy.viewer = true;
      copy.file = null;
      copy.result = hand.result;
    } else {
      copy.work = await workPath(copy);
      if (isMcLive(hand)) await mcSave(hand, { path: copy.work });
      else await run('duplicate_hand', { path: source, to: copy.work, overwrite: true });
      copy.result = await mcView(copy, {});
    }
  } else {
    copy.result = hand.result ? structuredClone(hand.result) : null;
  }
  copy.version = 1;
  addHand(copy);
  showHand(copy);
  return copy;
}

/** Whether the tab of a hand may close; asks when it has unsaved changes or is calculating. */
export async function confirmClose(hand) {
  if (hand.run) {
    const stop = await confirmDialog(`"${hand.name}" is being calculated. Stop the calculation and close the hand?`, { title: 'Close hand', okLabel: 'Stop and close' });
    if (!stop) return false;
    hand.run.control.cancelled = true;
    hand.run.control.cancel?.();
  }
  if (hand.dirty && hand.result && (dealsOf(hand.result) > 0 || hand.result.iterations > 0)) {
    const answer = await openModal({
      title: 'Close hand', width: 460,
      body: h('p', null, `"${hand.name}" has results that are not saved. Save them before closing?`),
      buttons: [{ label: 'Cancel', value: 'cancel' }, { label: "Don't save", value: 'discard' }, { label: 'Save...', primary: true, value: 'save' }],
    }).result;
    if (!answer || answer === 'cancel') return false;
    if (answer === 'save' && !(await saveHand(hand))) return false;
  }
  return true;
}

export function disposeHand(hand) {
  if (hand.work) fs.remove(hand.work);
  removeHand(hand);
}

/** Reopens the hands of the last session; their results are read from their files again. */
export async function restoreSession() {
  for (const saved of savedSession()) {
    const hand = createHand({ ...saved, result: null, run: null });
    hands.set(hand.id, hand);
    const source = hand.work || (hand.viewer ? hand.file?.path : null);
    if (source && isMcLive(hand)) {
      // The server may still keep the hand (a reload of the page); otherwise it reads it again
      // from its working file, or from the hand's file if that is gone (mclive.js).
      hand.loading = true;
      mcView(hand, {}).then(
        (result) => updateHand(hand, { result, loading: false }),
        (e) => {
          updateHand(hand, { loading: false, loadError: e.message });
          bus.emit('error', `${hand.name}: ${e.message}`);
        });
    } else if (source) {
      hand.loading = true;
      run('load', { path: source }).catch(async (e) => {
        // The working copy is gone (the work directory was cleared): start again from the hand's file.
        if (hand.viewer || !hand.file || splitPath(hand.file.path).ext !== 'hrcz') throw e;
        const work = await workPath(hand);
        await run('duplicate_hand', { path: hand.file.path, to: work, overwrite: true });
        hand.work = work;
        hand.dirty = false;
        return run('load', { path: work });
      }).then(
        (result) => updateHand(hand, { result, loading: false }),
        (e) => {
          updateHand(hand, { work: null, loading: false, loadError: e.message });
          bus.emit('error', `${hand.name}: ${e.message}`);
        });
    } else if (!hand.viewer) {
      // An enumerated hand has no file with its results. Its session (the first run and every step
      // since) is kept with the page and calculated again, which repeats exactly; a hand that was
      // never run only has its tree built, as after the wizard.
      const session = saved.session;
      const ran = !!session && (session.iterations > 0 || (session.steps || []).length > 0);
      hand.loading = true;
      if (ran) {
        replaySession(hand).then(
          (done) => updateHand(hand, { loading: false, loadError: done ? null : 'the calculation of the last session was stopped while it was repeated. Run the calculation again.' }),
          (e) => buildTree(hand).catch(() => {}).then(() => updateHand(hand, { loading: false, loadError: `${e.message} Run the calculation again.` })));
      } else {
        hand.session = null;
        buildTree(hand).then(
          () => updateHand(hand, { loading: false, loadError: saved.ran ? 'its calculation was not kept with the session. Run the calculation again.' : null }),
          (e) => updateHand(hand, { loading: false, loadError: e.message }));
      }
    }
  }
}

// ---- commands ----

const hasHand = (ctx) => !!ctx.hand;

export function registerFileCommands() {
  const guarded = (fn) => async (ctx) => {
    try {
      await fn(ctx);
    } catch (e) {
      setStatus('');
      throw e;
    }
  };
  registerCommand({ id: 'file.newMonteCarlo', title: 'New Monte Carlo Hand...', toolbarTitle: 'New', menu: 'File', group: 1, order: 10, keys: 'Alt+M', description: 'Set up a new hand for the Monte Carlo engine', run: async () => openWizard({ engine: 'monte_carlo', ...(await defaultHandArgs()) }) });
  registerCommand({ id: 'file.newEnumerated', title: 'New Enumerated Hand...', menu: 'File', group: 1, order: 20, keys: 'Alt+N', description: 'Set up a new hand for the enumerated engine', run: async () => openWizard({ engine: 'enumerated', ...(await defaultHandArgs()) }) });
  registerCommand({
    id: 'file.startFromFile', title: 'Start Hand from Save File...', menu: 'File', group: 1, order: 30, keys: 'Alt+Shift+S',
    description: 'Open the hand setup filled with the settings of a saved hand or hand config',
    run: guarded(async () => {
      const path = await pickFile({ title: 'Start Hand from Save File', filters: [HAND_FILTERS[1], HAND_FILTERS[0]] });
      if (path) await startFromFile(path);
    }),
  });
  registerCommand({
    id: 'file.load', title: 'Load Hand...', toolbarTitle: 'Load', menu: 'File', group: 2, order: 10, keys: 'Ctrl+O',
    description: 'Open a saved hand to look at it and calculate further',
    run: guarded(async () => {
      const path = await pickFile({ title: 'Load Hand', filters: [HAND_FILTERS[1], HAND_FILTERS[0]] });
      if (path) await openPath(path);
    }),
  });
  registerCommand({
    id: 'file.view', title: 'View Hand...', toolbarTitle: 'View', menu: 'File', group: 2, order: 20, keys: 'Alt+V',
    description: 'Open a saved hand read-only',
    run: guarded(async () => {
      const path = await pickFile({ title: 'View Hand', filters: [HAND_FILTERS[0]] });
      if (path) await viewHand(path);
    }),
  });
  registerCommand({
    id: 'file.recent', title: 'Recent files', menu: 'File', group: 3, order: 10,
    items: () => recent.list().slice(0, 8).map((r) => ({
      label: splitPath(r.path).name, title: r.path,
      onSelect: () => openPath(r.path).catch((e) => {
        recent.remove(r.path);
        bus.emit('error', e.message);
      }),
    })),
  });
  registerCommand({ id: 'file.save', title: 'Save', menu: 'File', group: 4, order: 10, keys: 'Ctrl+S', enabled: (ctx) => hasHand(ctx) && !ctx.hand.run, run: (ctx) => saveHand(ctx.hand) });
  registerCommand({ id: 'file.saveAs', title: 'Save As...', menu: 'File', group: 4, order: 20, keys: 'Ctrl+Alt+S', enabled: (ctx) => hasHand(ctx) && !ctx.hand.run, run: (ctx) => saveHandAs(ctx.hand) });
  registerCommand({ id: 'file.saveViewer', title: 'Save Viewer File...', menu: 'File', group: 4, order: 30, enabled: (ctx) => hasHand(ctx) && !ctx.hand.run && FORMATS[1].ok(ctx.hand), run: (ctx) => saveHandAs(ctx.hand, 'hrcv') });
  registerCommand({
    id: 'file.download', title: 'Download to This Computer', menu: 'File', group: 4, order: 40,
    description: 'Fetch the hand\'s file through the browser, for a server on another machine',
    enabled: (ctx) => hasHand(ctx) && !!(ctx.hand.file || ctx.hand.work),
    async run({ hand }) {
      // The server writes the hand it keeps to the working file first.
      if (isMcLive(hand) && hand.work) await mcSave(hand);
      if (hand.dirty && hand.file && hand.work) {
        await messageDialog('The hand has changes that are not in its file yet. The download is the state on screen.', { title: 'Download' });
        return downloadFile(hand.work);
      }
      return downloadFile(hand.file?.path || hand.work);
    },
  });
  registerCommand({ id: 'file.close', title: 'Close', menu: 'File', group: 5, order: 10, keys: 'Alt+W', enabled: (ctx) => !!ctx.tab?.closable, run: (ctx) => closeTab(ctx.tab.id) });
  registerCommand({
    id: 'file.closeAll', title: 'Close All Hands', menu: 'File', group: 5, order: 20, enabled: () => hands.size > 0,
    async run() {
      for (const hand of [...hands.values()]) {
        if (tabs.some((t) => t.id === `hand:${hand.id}`)) {
          if (!(await closeTab(`hand:${hand.id}`))) break;
        } else {
          // A hand of the session that has no tab.
          if (!(await confirmClose(hand))) break;
          disposeHand(hand);
          bus.emit('hand', hand);
        }
      }
    },
  });

  registerCommand({ id: 'hand.startNew', title: 'Start New Calculation...', menu: 'Hand', group: 1, order: 10, keys: 'Alt+Shift+H', enabled: hasHand, description: 'Open the hand setup filled with this hand\'s settings', run: ({ hand }) => startFromHand(hand) });
  registerCommand({ id: 'hand.rename', title: 'Rename Hand...', menu: 'Hand', group: 2, order: 10, keys: 'Ctrl+H R', enabled: (ctx) => hasHand(ctx) && !ctx.hand.run, run: ({ hand }) => renameHand(hand) });
  registerCommand({ id: 'hand.duplicate', title: 'Duplicate Hand', menu: 'Hand', group: 2, order: 20, enabled: (ctx) => hasHand(ctx) && !ctx.hand.run, run: ({ hand }) => duplicateHand(hand) });
}
