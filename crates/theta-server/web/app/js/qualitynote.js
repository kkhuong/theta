// theta app: the note above an answer that is not good, on every screen that shows one: what it is, why, and the button that helps. The words: qualitymodel.js.

import { h } from './ui.js';
import { qualityWords, helpLabel } from './qualitymodel.js';

/** @typedef {import('./qualitymodel.js').Quality} Quality */
/** @typedef {import('./qualitymodel.js').ToDo} ToDo */

/**
 * The note, or null where the answer is good.
 * @param {Quality | null | undefined} quality
 * @param {{ help?: ((todo: ToDo) => void) | null, sampled?: boolean }} [o] help: does what the note says would help (none: the page can't)
 */
export function qualityNote(quality, { help = null, sampled = false } = {}) {
  const words = qualityWords(quality);
  if (!words) return null;
  const { todo } = words;
  const label = help && todo ? helpLabel(todo, sampled) : '';
  return h('div', { class: `rare-note quality-note quality-${words.kind}`, role: 'note' },
    h('p', null, h('b', null, `${words.title}. `), words.text),
    words.more.map((t) => h('p', null, t)),
    label ? h('p', null, h('button', { type: 'button', class: 'rare-btn', onclick: () => help && todo && help(todo) }, label)) : null);
}

/** What stands there while the page does it. @param {() => void} stop */
export function solvingOnNote(stop) {
  return h('div', { class: 'rare-note quality-note', role: 'status' },
    h('p', null, 'Solving on. New numbers come when it is done.'), h('p', null, h('button', { type: 'button', class: 'rare-btn', onclick: stop }, 'Stop')));
}
