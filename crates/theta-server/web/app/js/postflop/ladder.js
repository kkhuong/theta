// theta app, the Postflop page: the exploit ladder: its steps and their trees. (postflop.js puts the parts on the page.)
import { run, call as apiCall, unique } from '../api.js';
import { h, fmt, toast, store } from '../ui.js';
import { setStatus } from '../main.js';
import { ladderPanel } from '../ladder.js';
import { ladderArgs } from '../laddermodel.js';

export function createLadder(onScreen, pageParts) {
  // The exploit ladder (ladder.js): the record shown, the spot it ran on ({ handle, path }), the column picked, the reply
  // shown, the spot's saved ladders, and the step trees opened (column key -> handle).
  let ladder = { record: null, base: null, picked: 'theory', reply: 0, saved: [], savedIndex: null, steps: new Map(), loadedFor: null };
  let ladderSetup = store.get('postflop.ladderSetup', { leak: 'overfold', steps: '+5 +10 +20', earlier: true });
  /** The base spot's ladders: the list, and the newest one shown when none is. */
  async function ladderLoad() {
    const base = ladder.base?.handle || onScreen.handle;
    const key = `${base}|${onScreen.solveTick}`;
    if (ladder.loadedFor === key || !base) return;
    ladder.loadedFor = key;
    try {
      const l = await run('postflop_ladders', { handle: base });
      ladder.saved = (l.ladders || []).map((x) => ({ index: x.index, name: x.name }));
      if (!ladder.record && ladder.saved.length) {
        const last = ladder.saved[ladder.saved.length - 1].index;
        const r = await run('postflop_ladders', { handle: base, index: last });
        ladder.record = r.ladder;
        ladder.savedIndex = last;
        ladder.base = { handle: base, path: r.ladder.path };
      }
    } catch { ladder.saved = []; }
    if (onScreen.view === 'ladder' && onScreen.node) pageParts.decision.draw();
  }
  function ladderView() {
    ladderLoad();
    return ladderPanel({
      record: ladder.record,
      names: pageParts.decision.sideNames(),
      node: onScreen.node,
      picked: ladder.picked,
      reply: ladder.reply,
      busy: pageParts.solving.solve.isBusy,
      unit: pageParts.values.unitOf(),
      setup: ladderSetup,
      saved: ladder.saved,
      savedIndex: ladder.savedIndex,
      onSetup: (s) => { ladderSetup = s; store.set('postflop.ladderSetup', s); },
      onRun: (s) => { ladderSetup = s; store.set('postflop.ladderSetup', s); runLadder(); },
      onPick: (c) => pickStep(c),
      onReply: (i) => { ladder.reply = i; pageParts.decision.draw(); },
      onRemove: ladder.savedIndex == null ? null : async () => {
        const base = ladder.base?.handle || onScreen.handle;
        try { await run('postflop_ladders', { handle: base, index: ladder.savedIndex, remove: true }); } catch (e) { toast(e, 'error'); return; }
        await ladderBack();
        ladder.record = null; ladder.savedIndex = null; ladder.loadedFor = null; ladder.picked = 'theory';
        pageParts.decision.draw();
      },
      onExport: (format) => exportLadder(format),
      onSaved: async (i) => {
        const base = ladder.base?.handle || onScreen.handle;
        const r = await run('postflop_ladders', { handle: base, index: i }).catch((e) => { toast(e, 'error'); return null; });
        if (!r) return;
        await ladderBack();
        ladder.record = r.ladder;
        ladder.savedIndex = i;
        ladder.picked = 'theory';
        ladder.base = { handle: base, path: r.ladder.path };
        pageParts.decision.draw();
      },
    });
  }
  async function runLadder() {
    if (!onScreen.handle || pageParts.solving.solve.isBusy || onScreen.node?.type !== 'decision') return;
    let args;
    try { args = ladderArgs({ handle: onScreen.handle, line: onScreen.path, leak: ladderSetup.leak, steps: ladderSetup.steps, earlier: ladderSetup.earlier, accuracy: pageParts.setup.f.accuracy, maxIterations: pageParts.setup.f.maxIterations, accuracyOf: pageParts.setup.ruleTyped || pageParts.setup.f.accuracyOf, saveTo: `work/ladders/${unique()}` }); } catch (e) { toast(e, 'error'); return; }
    await pageParts.solving.solve.during({ doing: 'Ladder: solving the steps…' }, async (ask) => {
      const r = await ask('postflop_ladder', pageParts.setup.byTheForm(() => args));
      closeSteps();
      ladder = { ...ladder, record: r, base: { handle: onScreen.handle, path: onScreen.path }, picked: 'theory', reply: 0, savedIndex: r.index, loadedFor: null };
      toast(r.cancelled ? 'Ladder stopped: the steps so far' : 'Ladder solved');
      pageParts.decision.draw();
    }).catch((why) => toast(why, 'error'));
  }
  /** Open a step's tree (Theory: back to the spot); the line stays the ladder's decision. */
  async function pickStep(c) {
    if (!ladder.base) return;
    if (c.key === 'theory') { await ladderBack(); return; }
    if (!c.file) return;
    let h2 = ladder.steps.get(c.key);
    try {
      if (!h2) {
        setStatus(`Opening ${c.label}…`);
        const r = await run('postflop_load', { file: c.file });
        h2 = r.handle;
        ladder.steps.set(c.key, h2);
      }
      ladder.picked = c.key;
      await switchHandle(h2);
    } catch (e) { toast(e, 'error'); } finally { setStatus(); }
  }
  async function ladderBack() {
    if (!ladder.base) return;
    ladder.picked = 'theory';
    if (onScreen.handle !== ladder.base.handle) await switchHandle(ladder.base.handle);
    else pageParts.decision.draw();
  }
  /** Show another open spot (a ladder step or its base) on this page without closing the one shown. */
  async function switchHandle(h2) {
    onScreen.handle = h2;
    onScreen.solveTick++;
    pageParts.nodelocks.lockCompare = null;
    pageParts.nodelocks.locks.reset();
    pageParts.nodelocks.readLocks();
    const n = await run('postflop_node', { handle: onScreen.handle, line: 'r:0' });
    onScreen.solveInfo = { ...n.results, board: n.board };
    pageParts.decision.history.length = 0;
    await pageParts.decision.goLine(ladder.base?.path || 'r:0');
  }
  function closeSteps() {
    for (const h2 of ladder.steps.values()) if (h2 !== onScreen.handle) run('postflop_close', { handle: h2 }).catch(() => {});
    ladder.steps = new Map();
  }
  /** Before another solve or file: the step trees close, and the ladder's spot if another one is shown. */
  function ladderReset() {
    const base = ladder.base?.handle;
    closeSteps();
    if (base && base !== onScreen.handle) run('postflop_close', { handle: base }).catch(() => {});
    ladder = { record: null, base: null, picked: 'theory', reply: 0, saved: [], savedIndex: null, steps: new Map(), loadedFor: null };
  }
  async function exportLadder(format) {
    const base = ladder.base?.handle;
    if (!base || ladder.savedIndex == null) return;
    try {
      const r = await apiCall('postflop_ladders', { handle: base, index: ladder.savedIndex, format });
      const blob = new Blob([r.text], { type: format === 'csv' ? 'text/csv' : 'application/json' });
      const a = h('a', { href: URL.createObjectURL(blob), download: `theta-ladder-${(ladder.record?.name || 'ladder').replace(/[^\w+-]+/g, '_')}.${format}` });
      document.body.append(a);
      a.click();
      a.remove();
    } catch (e) { toast(e, 'error'); }
  }

  /** The machines a file was solved on, as it notes them (nothing goes by them). */
  function solvedOn(list) {
    return list.map((m) => `${(m.device !== 'cpu' && m.gpus?.[0]) || m.cpu || m.device}, ${m.threads} threads, ${m.iterations_to} ${m.unit || 'iterations'}, ${fmt.num(m.seconds, 0)} s`).join('; ');
  }

  return {
    ladderReset,
    ladderView,
    solvedOn,
  };
}
