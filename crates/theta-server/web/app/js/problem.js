// theta app: what an error says to the person who meets it. No DOM and no imports: tests/problems.mjs runs it in node.
//
// The server answers an error with its text (`error`, written for programs) and, where it knows more, `code` (stable),
// `plain` (what is wrong), `fix` (what to do) and `field` (the argument at fault); theta-runtime `fault`. The app shows
// plain and fix, marks the field, and keeps the text behind "Details" (ui.js showProblem and toast). Nothing here looks
// into the texts to find out what happened: that is what `code` is for.

/** An error for a person: `message` is what every screen shows, `fix` part of it. */
export class Problem extends Error {
  /** `plain`: one sentence on what is wrong; `fix`: one on what to do; `field`: the form's field; `details`: the technical text. */
  constructor(plain, { fix = '', field = null, code = null, details = '', status = null, body = null } = {}) {
    super([plain, fix].filter(Boolean).join(' '));
    this.name = 'Problem';
    Object.assign(this, { plain, fix, field, code, details, status, body });
  }
  /** `field` by the name the settings' own checks use (advancedmodel.js, pageadvanced.js). */
  get arg() { return this.field; }
}

/** Texts no person can use: what a program printed instead of an answer. */
const NOT_WORDS = /\bNaN\b|\bundefined\b|\[object |panicked|^\s*[{[]|null, expected|::/;

export const INTERNAL = { plain: 'Something went wrong inside Theta. This is a bug, not your settings.', fix: 'Try again. If it happens again, report it with the details.' };
export const OFFLINE = { plain: 'Theta is not answering.', fix: 'Check that it is still running, then try again.' };

/** An error answer ({ error, code, plain, fix, field }: a refused call, a failed job, a live session's status) as a Problem. */
export function problemOf(answer, { status = null, fallback = INTERNAL } = {}) {
  const text = typeof answer?.error === 'string' ? answer.error.trim() : '';
  const more = { field: answer?.field || null, code: answer?.code || null, status, body: answer };
  if (answer?.plain) return new Problem(answer.plain, { ...more, fix: answer.fix || '', details: text });
  if (!text) return new Problem(fallback.plain, { ...more, fix: fallback.fix, details: status ? `HTTP ${status}` : '' });
  if (NOT_WORDS.test(text)) return new Problem(INTERNAL.plain, { ...more, fix: INTERNAL.fix, details: text });
  // Nobody described this one yet: its own text, as a sentence.
  return new Problem(sentence(text), more);
}

/** Any thrown thing as a Problem: one stays as it is, a script's own fault (a TypeError) is a bug and says so. */
export function asProblem(e) {
  if (e instanceof Problem) return e;
  if (typeof e === 'string') return new Problem(sentence(e));
  const own = e instanceof TypeError || e instanceof ReferenceError || e instanceof RangeError;
  const text = String(e?.message || e || '');
  // A form's own check names its argument with `arg` (payouts.js, advancedmodel.js).
  const field = e?.arg || null;
  if (own || !text || NOT_WORDS.test(text)) return new Problem(INTERNAL.plain, { fix: INTERNAL.fix, details: own ? `${e.name}: ${text}` : text });
  return new Problem(sentence(text), { field });
}

/** A capital first and a full stop last, unless the text starts with a name or a file. */
function sentence(text) {
  const t = /^[a-z]+[ ,;]/.test(text) ? text[0].toUpperCase() + text.slice(1) : text;
  return /[.!?:)…]$/.test(t) ? t : `${t}.`;
}

/** Stopped before there was anything to show: a note, not an error. */
export const isStop = (e) => e?.code === 'stopped';

/** The problem on something the page is about ("Report", "Nodelock"): "Report: OOP's range is empty. Add hands to it." */
export function about(what, e) {
  const p = asProblem(e);
  return new Problem(`${what}: ${p.plain}`, p);
}

/** The names a form may have a server field under, the exact one first: "bets.river.bet", "bets.river", "bets". */
export function fieldNames(field) {
  if (!field) return [];
  const parts = String(field).split('.');
  return parts.map((_, i) => parts.slice(0, parts.length - i).join('.'));
}

/** Which of a form's named controls (elements with data-arg: argument names, spaces between them) an error's field means:
 *  the one of that name, else of the nearest part of it, or the first control of a group ("bets"). "ranges" is both. */
export function controlsOf(field, controls) {
  if (field === 'ranges') return ['oop_range', 'ip_range'].flatMap((n) => controlsOf(n, controls));
  const args = (x) => x.dataset.arg.split(' ');
  const shown = (list) => list.find((x) => !x.closest?.('[hidden]')) || list[0];
  for (const n of fieldNames(field)) {
    const hit = shown(controls.filter((x) => args(x).includes(n))) || shown(controls.filter((x) => args(x).some((a) => a.startsWith(`${n}.`))));
    if (hit) return [hit];
  }
  return [];
}

/** The flops a report left out because no hands can be dealt on them (`skipped_flops`): a note, null without any. */
export function skippedText(r) {
  const l = r?.skipped_flops || [];
  if (!l.length) return null;
  const names = l.slice(0, 12).map((x) => x.flop).join(', ') + (l.length > 12 ? ` and ${l.length - 12} more` : '');
  return `${l.length} ${l.length === 1 ? 'flop' : 'flops'} left out: ${names}. On ${l[0].flop}: ${l[0].why}`;
}

/**
 * The worst player's gain beside a 2-way solve's accuracy, `{ text: "worst: in position 0.55%", tip }`; null for an answer without it. `r`: an answer, a progress
 * event or a report's row. The player named could still win that much; it is the other player's strategy that is less exact (docs/design/two_way_accuracy_2026-12-25.md).
 */
export function worstGain(r, digits = 2) {
  const w = r?.worst_gain ?? r?.accuracy?.worst_gain;
  if (!w || !Number.isFinite(w.gain_pct)) return null;
  const [who, other] = w.player === 'ip' ? ['in position', 'out-of-position'] : ['out of position', 'in-position'];
  return { text: `worst: ${who} ${w.gain_pct.toFixed(digits)}%`, tip: `The player ${who} could still win ${w.gain_pct.toFixed(digits)}% of the pot by switching: the ${other} strategy is the less exact one.\nThe solve stops on the average of both players.` };
}

/**
 * How a postflop solve that a person or the clock ended stands: not an error, but how good its strategy is. null for one
 * that reached its accuracy. `r`: the solve's result.
 */
export function stopText(r) {
  const run = r?.run || {};
  const pct = r?.exploitability_pct ?? r?.accuracy?.exploitability_pct;
  const at = Number.isFinite(pct) ? `accurate to ${pct >= 10 ? Math.round(pct) : Number(pct.toPrecision(2))} % of the pot${worstGain(r) ? ` (${worstGain(r).text})` : ''}` : 'not measured yet';
  const by = run.stopped_by || r?.accuracy?.stopped_by;
  if (run.cancelled || r?.cancelled) return `Stopped. The strategy so far is ${at}.`;
  if (by === 'time') return `Out of time. The strategy is ${at}.`;
  if (by === 'iterations' || (run.converged === false && !by)) return `Out of iterations. The strategy is ${at}.`;
  return null;
}

/**
 * An operation's answer, unless its file was not written (`save_error`, theta-runtime unsaved.rs): the solve is done, but what a page does
 * next (reads the file, deletes the one before, says "Saved") would be about another file or none. Every call of a page goes through here (api.js).
 */
export function written(result) {
  if (!result?.save_error) return result;
  throw new Problem('The result could not be saved, so it cannot be shown or kept.', { fix: 'Make room on the disk, then try again.', code: 'not_saved', details: result.save_error });
}
