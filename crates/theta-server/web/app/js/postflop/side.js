// theta app, the Postflop page: the pane on the right: game value, both ranges, nodelocks; the trainer. (postflop.js puts the parts on the page.)
import { run } from '../api.js';
import { createRangeViewer } from '../rangeviewer.js';
import { CLASS_INDEX, combosIn, expandClasses } from '../range.js';
import { h, clear, fmt, button, toast, handoff } from '../ui.js';
import { weakerBeside, weakerSide } from '../problem.js';
import { openTrainer, postflopDeal, worthOf } from '../trainer.js';
import { trustPanel } from '../exploit.js';
import { playAsModelSection, playedModelNote } from '../models.js';
import { helpLink } from '../help.js';
import { amountUnit } from '../simsmodel.js';
import { fileHolds } from '../usedmodel.js';
import { fmtMb } from './common.js';

export function createSide(onScreen, pageParts) {
  const sideBody = h('div', { class: 'pane-body' });
  const side = h('aside', { class: 'pane pane-r', 'aria-label': 'Details' }, h('div', { class: 'pane-head' }, h('h2', null, 'Hand'), h('span', { class: 'small faint' }, 'hover the grid')), sideBody);

  function drawSide(deco) {
    const parts = [];
    if (deco) parts.push(h('div', { class: 'sec' }, pageParts.decision.rv.detailEl));
    // both ranges
    const rangesRow = h('div', { class: 'ranges-row' });
    for (const who of ['oop', 'ip']) {
      const p = onScreen.node.players?.[who];
      if (!p) continue;
      const w = new Float64Array(169);
      for (const [name, c] of Object.entries(p.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) w[k] = c / combosIn(k); }
      const v = createRangeViewer({ title: pageParts.decision.nameOf(who), compact: true, showDetail: false });
      v.setRange(w, { label: 'Range' });
      v.el.querySelector('.rv-tools').append(button('Edit', () => { handoff.editor = expandClasses(w); location.hash = '#/ranges'; }, { kind: 'ghost sm', title: 'Open in the range editor' }));
      rangesRow.append(h('div', null, v.el, h('p', { class: 'small muted', title: pageParts.values.EQR_HELP }, rangeValuesText(p))));
    }
    parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Ranges here', helpLink('eqr')), rangesRow));
    if (deco) parts.push(pageParts.nodelocks.lockSection(deco));
    if (deco && onScreen.handle) parts.push(playAsModelSection(pageParts.nodelocks.asModel));
    if (deco && pageParts.nodelocks.locks.canTrust) parts.push(h('div', { class: 'sec' }, trustPanel({ ...pageParts.nodelocks.trustState, unit: pageParts.values.unitOf() }, (lv) => pageParts.nodelocks.runTrust(lv))));
    if (onScreen.solveInfo) {
      const r = onScreen.node.results || onScreen.solveInfo;
      parts.push(h('div', { class: 'sec' }, h('div', { class: 'sec-t' }, 'Solve'),
        h('dl', { class: 'kv' },
          h('dt', null, `${pageParts.decision.nameOf('oop')} game value`), h('dd', null, `${fmt.num(r.game_value?.oop, 2)} ${pageParts.values.unitOf()}`),
          h('dt', null, `${pageParts.decision.nameOf('ip')} game value`), h('dd', null, `${fmt.num(r.game_value?.ip, 2)} ${pageParts.values.unitOf()}`),
          h('dt', null, 'Exploitable, average'), h('dd', { title: weakerSide(r, 3)?.tip }, `${fmt.num(r.exploitability_pct, 3)}% of the pot${weakerBeside(r, 3)}`, onScreen.solveInfo.accuracy_warning ? [' ', pageParts.solving.unstableBadge(onScreen.solveInfo)] : null, onScreen.solveInfo.settle_warning ? [' ', pageParts.solving.unsettledBadge(onScreen.solveInfo)] : null),
          r.worst_gain?.gain_pct != null ? [h('dt', null, 'Exploitable, worst player'), h('dd', { title: 'The larger of the two mistakes: what one player could still win by switching to the best response' }, `${fmt.num(r.worst_gain.gain_pct, 3)}% of the pot`)] : null,
          h('dt', null, 'Iterations'), h('dd', null, fmt.num(r.iterations, 0)),
          pageParts.files.fileSays(r).map((t) => [h('dt', null, 'Note'), h('dd', { class: 'warn-text' }, t)]),
          fileHolds(onScreen.solveInfo) ? [h('dt', null, 'File'), h('dd', null, fileHolds(onScreen.solveInfo))] : null,
          onScreen.solveInfo.file_info?.solved_with?.length ? [h('dt', null, 'Solved on'), h('dd', null, pageParts.ladder.solvedOn(onScreen.solveInfo.file_info.solved_with))] : null,
          onScreen.solveInfo.tree?.memory_mb ? [h('dt', null, 'Tree memory'), h('dd', null, fmtMb(onScreen.solveInfo.tree.memory_mb))] : null),
        h('div', { class: 'rin-btns' }, button('Save…', () => pageParts.files.saveTree(), { kind: 'sm', title: 'Save the solved tree: theta\'s .theta (exact, or small for viewing)' }))));
    }
    clear(sideBody, playedModelNote(pageParts.nodelocks.asModel), parts);
  }

  /** A range's EV · EQ · EQR line (postflop_node's players.*.values; EQR only at a decision). */
  function rangeValuesText(p) {
    const v = p.values || {};
    const ev = v.ev ?? p.ev;
    const eq = v.eq ?? p.equity;
    const unit = pageParts.values.unitOf();
    const chip = v.chip_ev !== undefined ? ` (chip EV ${fmt.num(v.chip_ev, 2)} ${amountUnit()})` : '';
    const eqr = pageParts.values.nodeHasEqr() ? `, EQR ${v.eqr != null ? fmt.pct(v.eqr) : '–'}` : '';
    return `EV ${fmt.num(ev, 2)} ${unit}${chip}, EQ ${fmt.pct1(eq)}${eqr}`;
  }

  function publishRanges() {
    const where = `${onScreen.solveInfo?.board || ''} ${pageParts.decision.history.slice(1).map((x) => x.path.split(':').pop()).join(' ')}`.trim();
    handoff.ranges = ['oop', 'ip'].map((who) => {
      const p = onScreen.node.players?.[who];
      if (!p) return null;
      const w = new Float64Array(169);
      for (const [name, c] of Object.entries(p.grid || {})) { const k = CLASS_INDEX.get(name); if (k != null) w[k] = c / combosIn(k); }
      return { label: pageParts.decision.nameOf(who), where: `at ${where} (postflop)`, weights: Array.from(w) };
    }).filter((x) => x && x.weights);
  }

  /** Trainer at this decision, with the hands the study filter leaves. */
  function quiz() {
    if (!onScreen.node || onScreen.node.type !== 'decision') { toast('Go to a decision to quiz yourself.'); return; }
    const at = onScreen.node;
    openQuiz(at, onScreen.path, () => onScreen.node === at, (hand) => pageParts.decision.study.matches(hand));
  }
  /** Trainer at the decision `at`, postflop_node's answer for `line`: hands dealt from the range of the player to act. `still`: it is the one on screen. */
  async function openQuiz(at, line, still, keep = () => true) {
    const asked = { ...at, hands: worthOf(at.hands || [], await run('postflop_exploit', { handle: onScreen.handle, line }).catch(() => null)) };
    const model = (await run('postflop_locks', { handle: onScreen.handle }).catch(() => null))?.model;
    if (!still()) return;
    const deco = pageParts.decision.decoOf(at);
    const steps = line.split(':').slice(2); // (After "r:0".)
    const where = `${pageParts.decision.nameOf(at.player)} on ${at.board}${steps.length ? ` after ${steps.join(' ')}` : ''}`;
    openTrainer({ title: `Quiz: ${where}`, deal: () => postflopDeal(asked, deco, keep), unit: at.ev_units === 'payout' ? '$' : amountUnit(), board: at.board, fixed: !!at.locked || (!!model && model.player === at.player) });
  }

  return {
    drawSide,
    openQuiz,
    publishRanges,
    quiz,
    side,
    sideBody,
  };
}
