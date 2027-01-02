// theta app: the note above a decision of a solved 2-way spot on the Sims screen: how exact the solution is right here, a warning where almost
// nobody gets here, "Solve on from here", and what that did. The words: fromheremodel.js.

import { run } from './api.js';
import { h, clear, runJob, toast, problemEl } from './ui.js';
import { pct } from './simsmodel.js';
import { qualityNote } from './qualitynote.js';
import { canGetExacter, exactText, markHere, solvedOnLines, movedActions } from './fromheremodel.js';
import { markLine, noteClass } from './rarenote.js';

/** How long a decision is looked at before it is measured, ms: the measuring holds the spot, and who only passes by would wait for it at the next decision. */
const PAUSE = 500;

/** What postflop_accuracy_at answers. @typedef {{ here: import('./fromheremodel.js').Here, can_solve_on: boolean, solve_on: { accuracy: number, to_text: string }, ranges_text: string | null, quality: object }} At */

/**
 * @param {{ handle: string, off: () => string, before: <A>(question: () => Promise<A>) => Promise<A>, onSolved: (answer: import('./fromheremodel.js').SolvedOn) => Promise<void> }} o
 *   off: why nothing can be solved now ('': it can); before: asks ahead of the spot's slow questions (slowquestions.js); onSolved: the spot has other strategies from this decision on
 * @returns {{ note: (node: import('./simsmodel.js').PostNode) => HTMLElement|null, dispose: () => void }}
 */
export function createFromHere({ handle, off, before, onSolved }) {
  /** @type {Map<string, Promise<At>>} */
  const read = new Map(); // by path: postflop_accuracy_at's answer
  /** The last answer and where: another one changes the decisions before and after it too. @type {{ path: string, answer: import('./fromheremodel.js').SolvedOn } | null} */
  let last = null;
  /** @type {{ cancel: () => unknown } | null} */
  let job = null;

  /** @param {string} path */
  function accuracyAt(path) {
    const kept = read.get(path);
    if (kept) return kept;
    const answer = before(() => run('postflop_accuracy_at', { handle, line: path }));
    read.set(path, answer);
    answer.catch(() => read.delete(path));
    return answer;
  }

  /** @param {{ path: string, raw: { quality: import('./qualitymodel.js').Quality } }} node @param {HTMLElement} el @param {At} at */
  async function solveOn(node, el, at) {
    const why = job ? 'Another solve is running.' : off();
    if (why) { toast(why); return; }
    const solve = runJob('postflop_solve_on', { handle, line: node.path });
    job = solve;
    clear(el, h('p', null, 'Solving on from here…'), h('button', { type: 'button', class: 'sm-linkbtn', onclick: () => solve.cancel() }, 'Stop'));
    try {
      const answer = await before(() => solve.promise);
      last = { path: node.path, answer };
      if (answer.ending === 'put_in') read.clear();
      job = null;
      await onSolved(answer);
    } catch (problem) {
      job = null;
      draw(el, node, at);
      el.append(problemEl(problem, { small: true }));
    }
  }

  /** @param {HTMLElement} el @param {{ path: string, raw: { quality: import('./qualitymodel.js').Quality } }} node @param {At} at */
  function draw(el, node, at) {
    const exact = exactText(at.here);
    const mark = markHere(at.here);
    const answer = last?.path === node.path ? last.answer : null;
    el.className = noteClass(mark);
    const moved = answer?.ending === 'put_in' ? movedActions(answer) : [];
    // (What was put in says its accuracy itself.)
    clear(el,
      // (The first decision's is the whole hand's: the page says it. What is rare here and how exact it is stand below.)
      answer || node.path === 'r:0' ? null : qualityNote({ .../** @type {import('./qualitymodel.js').Quality} */ (at.quality), to_do: null }, { marked: !!mark, gain: false }),
      markLine(mark),
      answer ? solvedOnLines(answer).map((line) => h('p', null, line)) : null,
      answer?.ending === 'put_in' ? null : h('p', { title: exact.tip }, exact.text),
      answer || !at.ranges_text ? null : h('p', null, at.ranges_text),
      moved.length ? h('p', null, `Before and now: ${moved.map((action) => `${action.label} ${pct(action.before)} → ${pct(action.after)}`).join(', ')}.`) : null,
      canGetExacter(at) && (!answer || answer.ending === 'cancelled') ? h('p', null, h('button', {
        type: 'button', class: 'sm-linkbtn', onclick: () => solveOn(node, el, at),
        title: `Solves the play from this decision on ${at.solve_on.to_text}, usually in about a second. Everything before it stays as it is.`,
      }, 'Solve on from here')) : null);
  }

  return {
    note(node) {
      if (node?.type !== 'decision') return null;
      const el = h('div', { class: 'rare-note', role: 'note' });
      const measure = () => {
        clear(el, h('p', null, 'How exact is this spot…'));
        accuracyAt(node.path).then((at) => draw(el, node, at)).catch((problem) => clear(el, h('p', null, `How exact this spot is: ${problem.message}`)));
      };
      if (read.has(node.path) || last?.path === node.path) measure();
      // (On a flop it is nearly the whole hand to go through.)
      else if (node.street === 'flop') clear(el, node.path === 'r:0' ? null : qualityNote({ ...node.raw.quality, to_do: null }, { later: true }), h('p', null, h('button', { type: 'button', class: 'sm-linkbtn', onclick: measure }, 'How exact is this spot?')));
      else {
        el.append(h('p', null, 'How exact is this spot…'));
        setTimeout(() => { if (el.isConnected) measure(); }, PAUSE);
      }
      return el;
    },
    dispose: () => job?.cancel(),
  };
}
