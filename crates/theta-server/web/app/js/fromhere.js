// theta app: the note above a decision of a solved 2-way spot on the Sims screen: how exact the solution is right here, a warning where almost
// nobody gets here, "Solve on from here", and what that did. The words: fromheremodel.js.

import { run } from './api.js';
import { h, clear, runJob, toast, problemEl } from './ui.js';
import { pct } from './simsmodel.js';
import { qualityNote } from './qualitynote.js';
import { exactText, markHere, solvedOnLines, movedActions, canSolveOn } from './fromheremodel.js';

/**
 * @param {{ handle: string, off: () => string, onSolved: (answer: object) => Promise<void> }} o
 *   off: why nothing can be solved now ('': it can); onSolved: the spot has other strategies from this decision on
 * @returns {{ note: (node: object) => HTMLElement|null, dispose: () => void }}
 */
export function createFromHere({ handle, off, onSolved }) {
  const read = new Map(); // path -> the answer of postflop_accuracy_at, or its promise
  const did = new Map(); // path -> the last answer of postflop_solve_on
  let job = null;

  function accuracyAt(path) {
    if (!read.has(path)) {
      const p = run('postflop_accuracy_at', { handle, line: path });
      read.set(path, p);
      p.catch(() => read.delete(path));
    }
    return read.get(path);
  }

  async function solveOn(path, el) {
    const why = off();
    if (why) { toast(why); return; }
    job = runJob('postflop_solve_on', { handle, line: path });
    clear(el, h('p', null, 'Solving on from here…'), h('button', { type: 'button', class: 'rare-btn', onclick: () => job?.cancel() }, 'Stop'));
    try {
      const r = await job.promise;
      did.set(path, r);
      if (r.ending === 'put_in') read.clear();
      job = null;
      await onSolved(r);
    } catch (e) {
      job = null;
      clear(el, problemEl(e, { small: true }));
    }
  }

  function draw(el, node, here) {
    const exact = exactText(here);
    const mark = markHere(here);
    const r = did.get(node.path);
    el.className = `rare-note${mark ? ` rare-${mark.kind}` : ''}`;
    const moved = r?.ending === 'put_in' ? movedActions(r) : [];
    clear(el,
      // (The first decision's is the whole hand's: the page says it. What is rare here is said below.)
      r || node.path === 'r:0' ? null : qualityNote({ ...node.raw.quality, not_good: [], to_do: null }),
      mark ? h('p', null, h('b', null, `${mark.title}. `), mark.text) : null,
      r ? solvedOnLines(r).map((t) => h('p', null, t)) : h('p', { title: exact.tip }, exact.text),
      moved.length ? h('p', null, `Before and now: ${moved.map((a) => `${a.label} ${pct(a.before)} → ${pct(a.after)}`).join(', ')}.`) : null,
      canSolveOn(node.street) && !r ? h('p', null, h('button', {
        type: 'button', class: 'rare-btn', onclick: () => solveOn(node.path, el),
        title: 'Makes the play from this decision on very exact, usually in about a second. Everything before it stays as it is.',
      }, 'Solve on from here')) : null);
  }

  return {
    note(node) {
      if (node?.type !== 'decision') return null;
      const el = h('div', { class: 'rare-note', role: 'note' }, h('p', null, 'How exact is this spot…'));
      accuracyAt(node.path).then((a) => draw(el, node, a.here)).catch((e) => clear(el, h('p', null, `How exact this spot is: ${e.message}`)));
      return el;
    },
    dispose: () => job?.cancel(),
  };
}
