// theta app: the postflop study flow (2-way, exact). Left: the spot builder (board picker,
// pot and stack in big blinds, both ranges with the range editor / paste / a preflop solve,
// bet-size presets, rake and cash presets, chip EV or ICM, accuracy) with the tree's memory
// shown live and asked about before a big solve. Middle: board + line breadcrumb, the actions,
// turn/river cards at chance nodes, the matrix of the player to act. Right: the hand panel,
// the per-combo table (sortable), both ranges, node locking with before/after.
//
// API: postflop_solve (a job, progress with estimate), postflop_node (line = Pio path
// "r:0:c:b33:Ah"), postflop_lock, postflop_close; memory check: postflop_solve with
// estimate_only (nothing is built).
//
// Study mode (settings.js studyMode, docs/GUI.md "Fast mode and Default mode"): every solve sends `mode`; Fast
// leaves the accuracy to the server (1.5 % of the pot or 60 s, a simpler tree where needed), the answer's
// `accuracy.text` is shown under the Solve button, and Exact solves the same spot in Default mode on the same
// handle (the server continues the Fast solve when it kept the tree). Packs… lists the server's packs
// (fast_pack): run one overnight, or open one of its spots (instant once the pack is solved).
import { holders } from './api.js';
import { h, store } from './ui.js';
import { setStatus } from './main.js';
import { pendingOpenEntry } from './files.js';
import * as desktop from './desktop.js';
import { setAmountUnit } from './simsmodel.js';
import { treeMemory } from './postflop/common.js';

import { createSolving } from './postflop/solving.js';
import { createNodelocks } from './postflop/nodelocks.js';
import { createSetup } from './postflop/setup.js';
import { createValues } from './postflop/values.js';
import { createBestResponse } from './postflop/bestresponse.js';
import { createLadder } from './postflop/ladder.js';
import { createDecision } from './postflop/decision.js';
import { createSide } from './postflop/side.js';
import { createSims } from './postflop/sims.js';
import { createFiles } from './postflop/files.js';

export { treeMemory } from './postflop/common.js';

export function postflopPage() {
  /** The open spot: what every part of the page shows something of. */
  const onScreen = {
    handle: null,
    path: 'r:0',
    node: null,
    /** the solve's result (game values, exploitability) */
    solveInfo: null,
    /** Grid views beside the solved strategy (exploit.js): best response, WHY. */
    view: store.get('postflop.view', 'solved'),
    /** bumped by every solve and lock edit: cached views are stale after it */
    solveTick: 0,
  };
  /** The parts of the page, for what they do for one another. Each keeps its own things to itself. */
  const pageParts = {};
  pageParts.solving = createSolving(onScreen, pageParts);
  pageParts.nodelocks = createNodelocks(onScreen, pageParts);
  pageParts.setup = createSetup(onScreen, pageParts);
  pageParts.values = createValues(onScreen, pageParts);
  pageParts.bestresponse = createBestResponse(onScreen, pageParts);
  pageParts.ladder = createLadder(onScreen, pageParts);
  pageParts.decision = createDecision(onScreen, pageParts);
  pageParts.side = createSide(onScreen, pageParts);
  pageParts.sims = createSims(onScreen, pageParts);
  pageParts.files = createFiles(onScreen, pageParts);

  const page = h('div', { class: 'pf-page' }, pageParts.sims.el, pageParts.sims.simHost, pageParts.sims.rpHost);

  function onKey(e) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') { pageParts.solving.startSolve(); return true; }
    // In the desktop app ⌘S / ⌘O are the File menu's (fileActions).
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && (e.key === 's' || e.key === 'S')) { pageParts.files.saveTree(); return true; }
    if (!desktop.isDesktop() && (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && (e.key === 'o' || e.key === 'O')) { pageParts.files.openSaved(); return true; }
    if (e.key === 'Escape' && !pageParts.nodelocks.trustDrop.hidden) { pageParts.nodelocks.toggleTrustDrop(false); return true; }
    const tg = e.target;
    const typing = tg && (tg.tagName === 'INPUT' || tg.tagName === 'TEXTAREA' || tg.tagName === 'SELECT');
    if ((e.metaKey || e.ctrlKey) && !e.altKey && (e.key === 'z' || e.key === 'Z') && !typing && onScreen.handle) {
      if (e.shiftKey) pageParts.nodelocks.locks.redo(); else pageParts.nodelocks.locks.undo();
      return true;
    }
    if (e.key === 'Escape' && pageParts.solving.solve.isBusy) { pageParts.solving.solve.stop(); return true; }
    const t = e.target;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.tagName === 'CANVAS')) return false;
    if (e.metaKey || e.ctrlKey || e.altKey || !onScreen.node) return false;
    if (/^[1-9]$/.test(e.key) && onScreen.node.type === 'decision') {
      const a = pageParts.decision.decoOf(onScreen.node)[Number(e.key) - 1];
      if (a) { pageParts.decision.go(`${onScreen.path}:${a.token}`); return true; }
    }
    if (e.key === 'Backspace') { pageParts.sims.back(); return true; }
    if (e.key === 'Home') { pageParts.decision.go('r:0'); return true; }
    if (e.key === 'l' && onScreen.node.type === 'decision') { pageParts.nodelocks.doLock({}); return true; }
    if (e.key === 'n' && onScreen.node.type === 'decision') { pageParts.nodelocks.openPanel(pageParts.decision.decoOf(onScreen.node)); return true; }
    if (e.key === 'q' && onScreen.node.type === 'decision') { pageParts.side.quiz(); return true; }
    if (e.key === 'v' && onScreen.node.type === 'decision') { pageParts.decision.pair.toggle(); return true; }
    if (e.key === 'b' && onScreen.node.type === 'decision') { pageParts.bestresponse.setView(onScreen.view === 'best' ? 'solved' : 'best'); return true; }
    if (e.key === 'w' && onScreen.node.type === 'decision') { pageParts.bestresponse.setView(onScreen.view === 'why' ? 'solved' : 'why'); return true; }
    if (e.key === 'x' && onScreen.node.type === 'decision') { pageParts.bestresponse.setView(onScreen.view === 'ladder' ? 'solved' : 'ladder'); return true; }
    if (e.key === 'ArrowLeft') return pageParts.decision.stepCard(-1);
    if (e.key === 'ArrowRight') return pageParts.decision.stepCard(1);
    return false;
  }

  pageParts.setup.drawForm();
  pageParts.setup.memoryCheck();
  // A spot solved before (this server, this browser): show it again.
  const saved = store.get('postflop.handle', null);
  const asked = pendingOpenEntry('postflop');
  const goOn = async () => {
    pageParts.decision.emptyState();
    if (await pageParts.solving.followSolve()) return;
    showSaved();
  };
  if (asked) pageParts.files.openTree(asked.path, asked.as).then((opened) => { if (!opened) goOn(); });
  else goOn();
  function showSaved() {
    if (!saved) { pageParts.decision.emptyState(); return; }
    onScreen.handle = saved;
    holders.hold(`spot:${onScreen.handle}`);
    pageParts.setup.stale.solved(store.get('postflop.solvedArgs', null), pageParts.setup.formNow());
    pageParts.files.shownAgain('r:0').then(() => { if (pageParts.sims.simOn && onScreen.handle) pageParts.sims.showSims(store.get('postflop.simPath', 'r:0')); }).catch(() => { onScreen.handle = null; pageParts.decision.emptyState(); });
  }
  // A file for this page while it is on screen (files.js routeOpen without the page's own handler).
  const onPending = () => { const a = pendingOpenEntry('postflop'); if (a) pageParts.files.openTree(a.path, a.as); };
  window.addEventListener('theta-pending-open', onPending);

  // The Sims screen's keys first; the page's ⌘ / Ctrl keys (Solve, Save, Open, undo / redo of locks) work there too.
  const pageKey = (e) => (!pageParts.sims.simHost.hidden && pageParts.sims.sims ? pageParts.sims.sims.onKey(e) || ((e.metaKey || e.ctrlKey) && onKey(e)) : onKey(e));
  return { el: page, onKey: pageKey, openPath: (p, kind) => pageParts.files.openTree(p, kind), fileActions: pageParts.files.fileActions, dispose: () => { pageParts.solving.solve.leave(); clearTimeout(pageParts.setup.memTimer); window.removeEventListener('theta-pending-open', onPending); pageParts.sims.sims?.dispose(); setAmountUnit(); setStatus(); } };
}
