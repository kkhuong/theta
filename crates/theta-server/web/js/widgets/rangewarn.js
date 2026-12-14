// What the range parser ignored or misread, shown next to a range input.
//
//   const warn = createRangeWarnings();          // warn.el goes right under the input
//   warn.show(result);                           // result of any operation: its range_warnings
//   warn.show(result, text);                     // only those about this text
//   warn.clear();
//
// Every operation that reads a range returns `range_warnings`: [{range, warning}] when the parser
// dropped something (an unknown token, "100%" in HRC mode, a weight above 1, a hand given twice).

import { h } from '../dom.js';

/** The warnings of `result` (about `text` only, if given). */
export function rangeWarningsOf(result, text) {
  const list = Array.isArray(result?.range_warnings) ? result.range_warnings : [];
  return text == null ? list : list.filter((w) => w.range.trim() === String(text).trim());
}

export function createRangeWarnings() {
  const el = h('ul', { class: 'range-warnings', role: 'status', 'aria-live': 'polite', hidden: true });
  return {
    el,
    show(result, text) {
      const list = rangeWarningsOf(result, text);
      const several = new Set(list.map((w) => w.range)).size > 1;
      el.replaceChildren(...list.map((w) => h('li', null, several ? `"${w.range}": ${w.warning}` : w.warning)));
      el.hidden = !list.length;
      el.title = list.length ? 'The range parser ignored or misread part of the text' : '';
    },
    clear() {
      el.replaceChildren();
      el.hidden = true;
    },
  };
}

/** A toast-ready line for operations whose ranges are not typed next to the result (locks, pastes). */
export function rangeWarningText(result) {
  const list = rangeWarningsOf(result);
  if (!list.length) return '';
  return `Range: ${list.map((w) => `"${w.range}": ${w.warning}`).join('; ')}`;
}
