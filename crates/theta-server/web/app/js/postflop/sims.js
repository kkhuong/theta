// theta app, the Postflop page: the Sims screen of the solved spot, and the flop reports. (postflop.js puts the parts on the page.)
import { h, clear, toast, store } from '../ui.js';
import { setCrumbs } from '../main.js';
import { openReport, reportHooks } from '../report.js';
import { playedModelNote } from '../models.js';
import { bunchingLabel } from '../postflopform.js';
import { viewNow } from '../answerunit.js';
import { asksAnte } from '../payouts.js';
import { showUsed } from '../usedsettings.js';
import { postflopSims } from '../simspost.js';
import { stopLabel } from '../simsmodel.js';
import { createReports } from '../simsreport.js';

export function createSims(onScreen, pageParts) {
  const el = h('div', { class: 'study' }, pageParts.setup.spotPane, pageParts.decision.center, pageParts.side.side);

  const simHost = h('div', { class: 'sm-host', hidden: true });
  // A report without a solved spot (a report file, or a report run from the setup): the report page on its own.
  const rpHost = h('div', { class: 'sm-host sr-host', hidden: true });
  let sims = null;
  let reports = null;
  let simsHandle = null;
  let simOn = store.get('postflop.simView', true);
  function simSpot() {
    const sp = store.get('postflop.solvedSpot', null) || {};
    const pos = { oop: sp.oop || 'OOP', ip: sp.ip || 'IP' };
    const info = {
      // (In the unit on screen; a question's own are chips.)
      pot: Number(onScreen.solveInfo?.spot?.pot ?? sp.pot ?? pageParts.setup.f.pot) / viewNow().per,
      stack: Number(onScreen.solveInfo?.spot?.stack ?? sp.stack ?? pageParts.setup.f.stack) / viewNow().per,
      board: onScreen.solveInfo?.board || sp.board || pageParts.setup.f.board,
      name: pageParts.files.treeFile ? pageParts.files.treeFile.split(/[\\/]/).pop() : '',
    };
    return { pos, info, model: sp.model === 'icm' ? 'icm' : 'chip' };
  }
  function showSims(p = 'r:0') {
    if (!onScreen.handle) { toast('Solve the spot first, or open a saved one.'); return; }
    if (!sims || simsHandle !== onScreen.handle || sims.solveTick !== onScreen.solveTick) {
      sims?.dispose();
      const { pos, info, model } = simSpot();
      reports?.dispose();
      // The street card's chance node (TURN, RIVER), or a path given (Runout hotness's Full report).
      const at = (c) => c?.path || (c?.index != null ? sims.line[c.index]?.path : null);
      sims = postflopSims({
        handle: onScreen.handle, info, pos, model,
        edit: () => showSetup(),
        noLock: () => pageParts.nodelocks.noLock(),
        quiz: (raw, at) => pageParts.side.openQuiz(raw, at, () => sims?.node?.path === at),
        noSolveOn: () => (pageParts.solving.solve.isBusy ? 'Another solve is running.' : pageParts.nodelocks.strategiesAlone() ? 'Opened to study: this file has the strategies only. Solve it again from the start first.' : ''),
        onSolvedOn: pageParts.solving.solvedFromHere,
        solveOn: async (todo) => {
          const going = pageParts.solving.resolveAgain(todo.accuracy);
          sims?.refresh();
          await going;
          showSims(sims?.node?.path || 'r:0');
        },
        solving: () => (pageParts.solving.solve.isBusy ? () => pageParts.solving.solve.stop() : null),
        save: pageParts.files.saveTree,
        lock: async (q) => { showSetup(); await pageParts.decision.go(q); if (onScreen.node?.type === 'decision' && onScreen.path === q) pageParts.nodelocks.openPanel(pageParts.decision.decoOf(onScreen.node)); },
        flopReport: (n) => reports.flop(null, null, n?.actorKey === 'ip' ? 'reply' : 'first'),
        turnReport: (c) => { const q = at(c); if (q) reports.turn(q); },
        riverReport: (c) => { const q = at(c); if (q) reports.river(q); },
        stop: () => stopLabel(onScreen.solveInfo),
        bunching: () => bunchingLabel(onScreen.solveInfo),
        used: () => showUsed(onScreen.solveInfo, onScreen.solveInfo?.spot || store.get('postflop.solvedArgs', null)),
      });
      reports = reportsFor(sims, { pos, info, model });
      sims.below = () => playedModelNote(pageParts.nodelocks.asModel);
      sims.solveTick = onScreen.solveTick;
      simsHandle = onScreen.handle;
      clear(simHost, sims.el);
    }
    simOn = true;
    store.set('postflop.simView', true);
    el.hidden = true;
    simHost.hidden = false;
    sims.open(p).catch((e) => toast(e, 'error'));
    store.set('postflop.simPath', p);
  }
  /** The Sims reports on a screen (sims) or on their own page (rpHost). */
  function reportsFor(screen, { pos, info, model }) {
    const r = createReports({
      screen, host: screen ? null : rpHost, handle: () => (screen ? onScreen.handle : null), pos, info, model,
      solveInfo: () => onScreen.solveInfo,
      spot: () => reportSpot(),
      pickFlop: (flop) => { pageParts.setup.f.board = flop; pageParts.setup.save(); pageParts.setup.drawForm(); showSetup(); toast(`Board ${flop}: solve it for the full tree`); },
      settings: () => flopReport(true),
      onChange: (st) => noteReports(st),
      onClose: screen ? null : () => showSetup(),
    });
    if (lastReport) r.seed(lastReport);
    return r;
  }
  function showSetup() {
    rpHost.hidden = true;
    simOn = false;
    store.set('postflop.simView', false);
    if (sims?.node) store.set('postflop.simPath', sims.node.path);
    simHost.hidden = true;
    el.hidden = false;
    setCrumbs(['Postflop', '#/postflop'], ['Setup']);
  }

  function back() { if (pageParts.decision.history.length > 1) pageParts.decision.go(pageParts.decision.history[pageParts.decision.history.length - 2].path); }

  /** The spot of the form without its board: what a flop report solves on every flop. */
  function reportSpot() {
    let args;
    try { args = pageParts.setup.argsOf(); } catch (e) { if (e.field !== 'board') throw e; args = pageParts.setup.argsOf({ noBoard: true }); }
    const { board, ...spot } = args;
    void board;
    asksAnte(pageParts.setup.f);
    return spot;
  }
  /** The flop report: on the Sims screen of the solved spot, else on its own page; `classic` opens the report dialog
   *  (settings, best size, compare, CSV, Insights). */
  async function flopReport(classic = false) {
    if (!await pageParts.setup.foldsKnown()) return;
    let spot;
    try { spot = reportSpot(); } catch (e) { toast(e, 'error'); return; }
    if (classic) { showReport(spot); return; }
    reportPage((r) => r.showFlop(null, null, 'first'));
  }
  /** Shows a report: on the Sims screen when a spot is solved, else on the report page. */
  function reportPage(fn, { own = false } = {}) {
    if (onScreen.handle && !own) {
      if (!sims || simsHandle !== onScreen.handle || sims.solveTick !== onScreen.solveTick || simHost.hidden) showSims(sims?.node?.path || store.get('postflop.simPath', 'r:0'));
      fn(reports);
      return;
    }
    const sp = store.get('postflop.solvedSpot', null) || {};
    const spot = lastReport?.request?.spot || lastReport?.flop?.spot || {};
    reports?.dispose();
    reports = reportsFor(null, { pos: { oop: sp.oop || pageParts.setup.f.oopPos || 'OOP', ip: sp.ip || pageParts.setup.f.ipPos || 'IP' }, info: { pot: Number(spot.pot ?? pageParts.setup.f.pot), stack: Number(spot.stack ?? pageParts.setup.f.stack), board: '' }, model: spot.model?.kind === 'icm' || sp.model === 'icm' ? 'icm' : 'chip' });
    el.hidden = true;
    simHost.hidden = true;
    rpHost.hidden = false;
    setCrumbs(['Postflop', '#/postflop'], ['Report']);
    fn(reports);
  }
  /** The reports on screen changed (a flop report finished, a turn or river report was read): another page of them starts with these. */
  function noteReports(st) {
    lastReport = { flop: st.flop || lastReport?.flop || null, request: st.request || lastReport?.request || null, turn: st.turn, river: st.river };
  }

  let lastReport = null; // { flop, request, turn, river }: the report on screen (reports are not saved to files: docs/reference/reports-parked.md)
  function showReport(spot) {
    reportHooks({
      onReport: (r, request) => {
        if (r.partial || r.cancelled) return;
        lastReport = { ...(lastReport || {}), flop: r, request };
        reports?.setFlop(r, request);
      },
    });
    openReport({ spot, onUnit: () => reports?.redraw(), pos: { oop: pageParts.setup.f.oopPos, ip: pageParts.setup.f.ipPos }, onPick: (flop) => { pageParts.setup.f.board = flop; pageParts.setup.save(); pageParts.setup.drawForm(); toast(`Board ${flop}: solve it for the full tree`); } });
  }

  return {
    back,
    el,
    flopReport,
    get lastReport() { return lastReport; },
    set lastReport(next) { lastReport = next; },
    get simOn() { return simOn; },
    get sims() { return sims; },
    rpHost,
    showSetup,
    showSims,
    simHost,
  };
}
