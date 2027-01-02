// theta app: the frequencies typed for a nodelock ("Set frequencies…", "Set AKs…"), so that what is typed is what is locked.
// No DOM, no imports but problem.js; tested in node (tests/page_settings.rs).
import { Problem } from './problem.js';

/**
 * Every action's share (0..1, adding up to 1). `now`: the shares before; `typed`: per action the % typed, null for one left alone.
 * What was typed stays as typed; the actions left alone share the rest in the proportions they had (equally if they had
 * nothing). A Problem when the typed ones cannot be kept.
 */
export function sharesOf(now, typed) {
  const own = typed.map((x) => (x == null || String(x).trim() === '' ? null : Number(x)));
  if (own.some((x) => x != null && !(x >= 0 && x <= 100))) throw new Problem('A frequency is a number from 0 to 100 %.');
  const sum = own.reduce((a, x) => a + (x ?? 0), 0);
  const free = own.map((x, i) => (x == null ? i : -1)).filter((i) => i >= 0);
  const text = `${Math.round(sum * 100) / 100} %`;
  if (sum > 100 + 1e-6) throw new Problem(`The frequencies add up to ${text}, more than 100 %.`, { fix: 'Lower one of them.' });
  if (!free.length && Math.abs(sum - 100) > 0.5) throw new Problem(`The frequencies add up to ${text}, not 100 %.`, { fix: 'Change one of them, or clear one: it takes the rest.' });
  const had = free.reduce((a, i) => a + (now[i] || 0), 0);
  const rest = Math.max(0, 1 - sum / 100);
  return own.map((x, i) => {
    if (x == null) return had > 1e-9 ? ((now[i] || 0) / had) * rest : rest / free.length;
    return free.length || !(sum > 0) ? x / 100 : x / sum;
  });
}

/**
 * The one action typed, for a fit that sets one action's share and leaves the others their proportions ("Scale", "Least exploitable"): its
 * place in `now`. A Problem when what is typed asks for more than one: such a fit would lock other numbers than the ones on screen.
 */
export function oneTyped(now, typed) {
  const shares = sharesOf(now, typed);
  const own = filled(typed);
  const alone = own.find((i) => sharesOf(now, typed.map((x, j) => (j === i ? x : null))).every((x, j) => Math.abs(x - shares[j]) < 0.005));
  if (own.length && alone == null) throw new Problem('This way sets one action\'s frequency; the others keep their proportions.', { fix: 'Type one frequency only, or choose Least EV loss, which takes them all.' });
  return alone ?? null;
}

const filled = (typed) => typed.map((x, i) => (x == null || String(x).trim() === '' ? -1 : i)).filter((i) => i >= 0);

/**
 * How what is typed is nodelocked: { action, share } (its place in `now`), the server fitting that one action, or { shares }, every action's as
 * typed, null for one left to the hands (postflop_lock's `frequencies`). "ev" (Least EV loss) sets one action when exactly one field is filled: with more, each number typed
 * is locked, also where they happen to be in proportion. The other fits set one action (oneTyped); nothing typed, the largest as it is.
 */
export function planOf(now, typed, fit) {
  const shares = sharesOf(now, typed);
  const own = filled(typed);
  if (fit === 'ev' && own.length !== 1) return { shares: own.length ? shares.map((x, i) => (own.includes(i) ? x : null)) : shares };
  const action = fit === 'ev' ? own[0] : oneTyped(now, typed) ?? now.indexOf(Math.max(...now));
  return { action, share: shares[action] };
}

/** The shares to show in the fields: null for one that the hands decide. Each hand keeps its own proportions of the
 *  actions left alone, so their shares of the range are not known before the nodelock; a single one left takes the rest. */
export function shownShares(now, typed, fit) {
  const shares = sharesOf(now, typed);
  const own = filled(typed);
  return fit && own.length && now.length - own.length > 1 ? shares.map((x, i) => (own.includes(i) ? x : null)) : shares;
}

/** `shares` (in the order of `deco`) in postflop_node's order: what postflop_lock's `frequencies` takes. */
export function inNodeOrder(deco, shares) {
  const out = new Array(deco.length).fill(0);
  deco.forEach((a, i) => { out[a.index] = shares[i]; });
  return out;
}
