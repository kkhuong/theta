// theta app, the Postflop page: open, save and autosave a tree. (postflop.js puts the parts on the page.)
import { run, holders } from '../api.js';
import { letSolveGo, WAIT, wasAsked } from '../formandsolve.js';
import { h, toast, dialog, store, clearProblem } from '../ui.js';
import { startOver } from '../refusals.js';
import { setStatus } from '../main.js';
import { saveDialog, openDialog, routeOpen, recent, autosave } from '../files.js';
import * as desktop from '../desktop.js';
import { targetFields, spotForm, solveSpotFields } from '../postflopform.js';
import { arrived, reUnit, viewNow } from '../answerunit.js';
import { showIn } from '../amounts.js';
import { fileNotes } from '../usedmodel.js';

export function createFiles(onScreen, pageParts) {
  async function saveTree() {
    if (!onScreen.handle) { toast('Solve or open a spot first.'); return; }
    const write = async (target) => {
      const r = await run('postflop_save', { handle: onScreen.handle, save: target.path, overwrite: target.overwrite, ...(target.precision ? { precision: target.precision } : {}) });
      recent.add({ path: target.path, kind: 'postflop', format: target.precision ? `theta ${target.precision}` : target.format });
      if (target.format === 'theta' && target.precision !== 'strategy16') treeFile = target.path;
      markTree(false);
      toast(`Saved ${r.file || target.path}${r.bytes ? ` (${(r.bytes / 1e6).toFixed(1)} MB)` : ''}${(r.warnings || []).map((w) => `. Not in the file: ${w}`).join('')}`);
    };
    await saveDialog({ kind: 'postflop', name: `postflop/${(onScreen.solveInfo?.board || 'spot').replace(/\s+/g, '')}`, title: 'Save the solved tree', write }).catch((e) => toast(e, 'error'));
  }
  async function openSaved() {
    const path = await openDialog({ kind: 'postflop' });
    if (!path) return;
    try { await routeOpen(path, 'postflop', openTree); } catch (e) { toast(e, 'error'); }
  }
  /** What the opened file, or the storage the spot is held in, has to say beside its accuracy (`r`: the answer shown). */
  function fileSays(r) {
    // (The last solve's note is with the results shown: gone where a nodelock or Re-solve got to the accuracy.)
    return fileNotes({ ...onScreen.solveInfo, storage_note: r?.storage_note ?? onScreen.solveInfo?.storage_note, last_iterate_note: r?.last_iterate_note });
  }
  /** Resolves to whether the page keeps what it has now: the file, or the solve it could not replace. */
  async function openTree(path, kind) {
    if (pageParts.solving.solve.isBusy) { toast(WAIT); return true; }
    setStatus(`Opening ${path}…`);
    try {
      let study = false;
      const opened = await run('postflop_load', { file: path }).catch(async (error) => {
        // Too large here, but its strategies fit (the server names the argument).
        if (error.code !== 'memory' || error.field !== 'contents') throw error;
        setStatus();
        study = await dialog({ title: 'This file does not fit in memory', body: [h('p', null, error.plain), h('p', null, 'Its strategies fit. Opened to study, it cannot be solved further; the file stays as it is.')], buttons: [['Cancel', null], ['Open to study', true, 'primary']] });
        return study ? run('postflop_load', { file: path, contents: 'strategy' }) : null;
      });
      if (!opened) return false;
      letSolveGo('postflop.job');
      // A file is shown in its own chips, one at 0.5 / 1 in big blinds. (It came in the unit on screen until now.)
      const came = arrived(opened.spot);
      showIn({ amounts: (opened.spot?.big_blind ?? 1) === 1 ? 'bb' : 'chips' }, opened.spot);
      reUnit(opened, came);
      pageParts.ladder.ladderReset();
      pageParts.solving.letGo();
      onScreen.handle = opened.handle;
      onScreen.solveInfo = opened;
      pageParts.solving.accEl.hidden = true; // the spot before's
      store.set('postflop.handle', onScreen.handle);
      holders.hold(`spot:${onScreen.handle}`);
      // Nothing of the spot shown before stays: its accuracy line, its before and after of a nodelock, its trust levels.
      pageParts.nodelocks.lockCompare = null;
      pageParts.nodelocks.trustState = { level: 1, points: [], on: false, hero: null };
      clearProblem(pageParts.setup.formErr, pageParts.setup.formBody);
      pageParts.solving.showAccuracy(null);
      const spot = { oop: 'OOP', ip: 'IP', big_blind: opened.spot?.big_blind ?? 1, model: opened.spot?.equity && opened.spot.equity.model !== 'chip_ev' ? 'icm' : 'chip', pot: opened.spot?.pot ?? opened.pot, stack: opened.spot?.stack ?? opened.stack, board: opened.board, file: path };
      store.set('postflop.solvedArgs', null);
      store.set('postflop.solvedSpot', spot);
      pageParts.setup.stale.clear();
      onScreen.solveTick++;
      pageParts.nodelocks.locks.reset();
      pageParts.nodelocks.readLocks();
      recent.add({ path, kind: 'postflop', format: path.split('.').pop() });
      treeFile = /\.theta$/i.test(path) && !study ? path : null;
      treeAuto = null;
      markTree(false);
      if (opened.spot) {
        // How the tree was built (also off where no two suits are alike), not a setting: it would stay for the next spots.
        delete opened.spot.isomorphic;
        const { fields, note } = solveSpotFields(opened.spot, 1, undefined, opened.inputs?.tree);
        pageParts.setup.ruleTyped = null;
        startOver(pageParts.setup.formBody);
        pageParts.setup.f = spotForm(pageParts.setup.f, { ...fields, ...targetFields(opened.target) });
        store.set('postflop.form', pageParts.setup.f);
        wasAsked('postflop.form');
        pageParts.setup.drawForm();
        // The players' seats where the file says them; and the form as the file fills it is the solved spot, to say when it is edited.
        if (!pageParts.setup.f.posGuess) store.set('postflop.solvedSpot', { ...spot, oop: pageParts.setup.f.oopPos, ip: pageParts.setup.f.ipPos });
        if (!note) { const asked = pageParts.setup.formNow(); store.set('postflop.solvedArgs', asked); pageParts.setup.stale.solved(asked, asked); }
        if (note) toast(`The form was set up in ${note}.`);
      }
      pageParts.decision.history.length = 0;
      await pageParts.decision.go('r:0');
      if (pageParts.sims.simOn) pageParts.sims.showSims('r:0');
      // (The Sims screen keeps them under "Solved with".)
      for (const note of fileSays(opened)) toast(`${note[0].toUpperCase()}${note.slice(1)}.`);
      return true;
    } catch (error) { toast(error, 'error'); return false; } finally { setStatus(); }
  }

  /** The open spot read from the server again, at `p`: the page opened again, or its amounts wanted in the other unit. */
  async function shownAgain(p) {
    const sp = store.get('postflop.solvedSpot', null) || {};
    showIn(pageParts.setup.f, { big_blind: sp.big_blind, equity: sp.model === 'icm' ? { model: 'icm' } : null });
    const n = await run('postflop_node', { handle: onScreen.handle, line: 'r:0' });
    const kept = pageParts.solving.keptSolve(n);
    if (!kept) throw new Error('another spot');
    onScreen.solveInfo = { ...kept, ...n.results, board: n.board };
    if (onScreen.solveInfo.accuracy) pageParts.solving.showAccuracy(onScreen.solveInfo, store.get('postflop.solvedArgs', null));
    pageParts.nodelocks.readLocks();
    await pageParts.decision.go(p);
  }
  /** The switch "bb / Chips": what is on screen of the open spot follows it. (A solve that runs is shown in it when it is there.) */
  function shownNow() {
    if (pageParts.solving.solve.isBusy) { showIn(pageParts.setup.f, { ...viewNow(), big_blind: viewNow().big, equity: viewNow().payouts ? { model: 'icm' } : null }); return; }
    if (!onScreen.handle) return;
    onScreen.solveTick++; // (views kept in the other unit)
    pageParts.ladder.ladderReset();
    pageParts.nodelocks.lockCompare = null;
    if (pageParts.sims.lastReport) pageParts.sims.lastReport = { ...pageParts.sims.lastReport, turn: undefined, river: undefined }; // (read from the tree again)
    shownAgain(onScreen.path).then(() => { if (pageParts.sims.simOn && onScreen.handle) pageParts.sims.showSims(pageParts.sims.sims?.node?.path || store.get('postflop.simPath', 'r:0')); }).catch((e) => toast(e, 'error'));
  }
  // The tree on screen: its file (opened, or saved exact), its autosave in the Sims folder, and whether it changed since.
  let treeFile = null;
  let treeAuto = null;
  function markTree(dirty) { desktop.mark('postflop', !!dirty && !!onScreen.handle); desktop.refreshMenu(); }
  /** The desktop app saves every finished solve into the Sims folder (files.js autosave); the same file after Exact. */
  async function autosaveTree() {
    markTree(true);
    const h0 = onScreen.handle;
    if (!h0 || !desktop.isDesktop()) return;
    const board = String(onScreen.solveInfo?.board || pageParts.setup.f.board || '').replace(/\s+/g, '');
    const p = await autosave({ kind: 'postflop', name: `Postflop ${board}`.trim(), path: treeAuto, write: (path) => run('postflop_save', { handle: h0, save: path, overwrite: true }) });
    if (!p || onScreen.handle !== h0) return;
    treeAuto = p;
    if (!treeFile) treeFile = p;
    markTree(false);
  }
  /** Save (⌘S): into the tree's .theta file when it has one, else Save As. */
  async function saveInPlace() {
    if (!onScreen.handle || pageParts.solving.solve.isBusy) { await saveTree(); return; }
    if (!treeFile) { await saveTree(); return; }
    try {
      await run('postflop_save', { handle: onScreen.handle, save: treeFile, overwrite: true });
      recent.add({ path: treeFile, kind: 'postflop', format: 'theta' });
      markTree(false);
      toast(`Saved ${treeFile}`);
    } catch (e) { toast(e, 'error'); }
  }
  const fileActions = {
    save: saveInPlace, saveAs: () => saveTree(),
    state: () => ({ save: !!onScreen.handle && !pageParts.solving.solve.isBusy }),
  };

  return {
    autosaveTree,
    fileActions,
    fileSays,
    get treeAuto() { return treeAuto; },
    set treeAuto(next) { treeAuto = next; },
    get treeFile() { return treeFile; },
    set treeFile(next) { treeFile = next; },
    markTree,
    openSaved,
    openTree,
    saveTree,
    shownAgain,
    shownNow,
  };
}
