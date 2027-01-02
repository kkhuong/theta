// theta app: is the result on screen still the spot in the form? (operation spot_fingerprint, 2026-12-17 audit:
// an edited spot kept its old strategy on screen with no sign.) The server fingerprints the arguments the result
// was solved with and, after every edit, the form's; they differ only when the spot does (not its accuracy, mode,
// iterations or threads). The flag is logic only: a page shows it as it likes (the redesign styles it).
//
//   const stale = staleWatch('postflop_solve', (isStale) => ...)
//   stale.solved(args, formNow)  after a solve: the result's spot, and the form's arguments now (an edit made
//                        while it solved; default: the same)
//   stale.form(args)     after an edit (debounced by the page): the form's spot; calls back when the flag changes
//   stale.clear()        no result on screen (or one whose spot is unknown, a file opened)
//   stale.stale          the flag

import { run } from './api.js';

/** What a page says while the flag is up. */
export const CHANGED = 'The spot in the form has changed since this solve. Solve again to match it.';

/** @param {string} operation @param {((stale: boolean) => void) | null} onChange */
export function staleWatch(operation, onChange) {
  /** @type {string | null} */
  let result = null; // the result's fingerprint
  /** @type {object | null} */
  let formArgs = null;
  let stale = false;
  let solvedSeq = 0;
  let formSeq = 0;
  /** @param {object} args */
  const fingerprint = async (args) => (await run('spot_fingerprint', { operation, args: { ...args } })).fingerprint;
  /** @param {boolean} v */
  const set = (v) => { if (v !== stale) { stale = v; onChange?.(stale); } };
  async function check() {
    if (!result || !formArgs) return set(false);
    const my = ++formSeq;
    try {
      const f = await fingerprint(formArgs);
      if (my === formSeq && result) set(f !== result);
    } catch { /* a form the server cannot read: no verdict */ }
  }
  return {
    get stale() { return stale; },
    /** @param {object} args @param {object | null} [formNow] */
    async solved(args, formNow = args) {
      const my = ++solvedSeq;
      result = null;
      formArgs = formNow;
      set(false);
      if (!args) return;
      try { const f = await fingerprint(args); if (my === solvedSeq) { result = f; await check(); } } catch { /* unknown: no flag */ }
    },
    /** @param {object | null} args */
    form(args) { formArgs = args; return check(); },
    clear() { solvedSeq++; formSeq++; result = null; set(false); },
  };
}
