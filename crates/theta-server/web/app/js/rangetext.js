// theta app: a range as text, read in one place for every form, tool and import: by the server (gtow_range: GTO Wizard, Pio and HRC notation, single combos, 1326 numbers).
// What it cannot read is refused by name; nothing is left out of a range without a word.
import { run } from './api.js';
import { CLASS_NAMES, classMeans, comboIndexes } from './range.js';
import { Problem } from './problem.js';

/** A range read: a weight for each combo, the mean of each of the 169 hands, its text in HRC notation. `note`: what a person should know of it (a hand named twice). @typedef {{ combos: Float64Array, classes: Float64Array, notation: string, note?: string }} ReadRange */

/** 1326 numbers, as GTO Wizard copies a range. @param {string} t */
export const isNumbers = (t) => /^\[?\s*[\d.]+(\s*[, ]\s*[\d.]+){100,}\s*\]?$/.test(t);

/** @param {unknown} text @returns {Promise<ReadRange>} */
export async function readRange(text) {
  const t = String(text ?? '').trim();
  if (!t) throw new Problem('The range is empty.');
  const source = isNumbers(t) ? { combos: JSON.parse(t.startsWith('[') ? t : `[${t.replace(/[\s,]+/g, ',')}]`) } : { text: t };
  const r = await run('gtow_range', { range: source });
  const combos = Float64Array.from(r.weights);
  return { combos, classes: classMeans(combos), notation: r.notation, note: r.note };
}

/**
 * The 169 hands of a range, for what has no place for suits (the preflop solver, the equity calculator): a hand with some of its combos only is refused,
 * its suits would be lost.
 * @param {unknown} text
 */
export async function readHands(text) {
  const r = await readRange(text);
  for (let k = 0; k < CLASS_NAMES.length; k++) {
    const ws = comboIndexes(k).map((i) => r.combos[i]);
    if (ws.some((w) => Math.abs(w - ws[0]) > 1e-6)) throw new Problem(`This takes whole hands only, and the range has single combos of ${CLASS_NAMES[k]}.`, { fix: `Write ${CLASS_NAMES[k]}, with a weight for a part of it (${CLASS_NAMES[k]}:0.5).` });
  }
  return r;
}
