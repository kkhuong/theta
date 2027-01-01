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
 * typed, the hands given out by fillByEv. "ev" (Least EV loss) goes to the server when exactly one field is filled: with more, each number typed
 * is locked, also where they happen to be in proportion. The other fits set one action (oneTyped); nothing typed, the largest as it is.
 */
export function planOf(now, typed, fit) {
  const shares = sharesOf(now, typed);
  const own = filled(typed);
  if (fit === 'ev' && own.length !== 1) return { shares };
  const action = fit === 'ev' ? own[0] : oneTyped(now, typed) ?? now.indexOf(Math.max(...now));
  return { action, share: shares[action] };
}

/** The shares to show in the fields: null for one that the hands decide. With one action typed each hand keeps its own proportions of the
 *  others, so their shares of the range are not known before the nodelock; between two actions the other takes the rest. */
export function shownShares(now, typed, fit) {
  const shares = sharesOf(now, typed);
  const own = filled(typed);
  return fit && own.length === 1 && now.length > 2 ? shares.map((x, i) => (i === own[0] ? x : null)) : shares;
}

/**
 * For filling a nodelock only (a grade asks the server what an action is worth: trainer.js, worthOf): `hands` (postflop_node's) with an EV for every
 * action, also one a hand never took, which has none of its own. Such a hand gets its best play after each action, as the server's own nodelock
 * does (lock.rs, action_values). `exploit`: runs postflop_exploit
 * at the decision; asked only where an EV is missing. Without its answer: the hands as they are.
 */
export async function valued(hands, exploit) {
  const lacks = (x) => x.weight > 0 && (x.action_ev || []).some((v) => v == null);
  if (!hands.some(lacks)) return hands;
  const best = await exploit().catch(() => null);
  const values = new Map((best?.hands || []).map((x) => [x.hand, x.values]));
  return hands.map((x) => (lacks(x) && values.get(x.hand)?.every((v) => v != null) ? { ...x, action_ev: values.get(x.hand) } : x));
}

/** `shares` (in the order of `deco`) in postflop_node's order: what postflop_lock's `filled` takes. */
export function filledShares(deco, shares) {
  const out = new Array(deco.length).fill(0);
  deco.forEach((a, i) => { out[a.index] = shares[i]; });
  return out;
}

/**
 * Per-combo strategies that give each action its share of the range: combos are assigned by EV gain (the action's EV minus the best
 * other), greedily, the last combo of an action in part. An action no hand has an EV for (`valued` had no answer) says nothing of
 * who would take it first: every hand takes it as often. `hands`: valued(postflop_node's); `shares` in the order of `deco`.
 * `facts`: what the server knows of the decision (postflop_locks with its line), so that the hands here are the ones its own nodelock takes:
 * - `unbeaten`: the hands that never fold (on the river what nothing in the other range beats); they are placed first, so that the others
 *   leave them room in what is not a fold, and the others make up for them; where those cannot, the fold stays under its share.
 * - `call_value`, against a bet the solve hardly ever makes: per hand what its call is worth over its fold. It stands in for the call's own EV,
 *   which says little there, and a fold goes by it alone.
 * Returns { "AhKh": [freqs], ... } for postflop_lock, which gets the shares too (filledShares).
 */
export function fillByEv(hands, deco, shares, { unbeaten = [], call_value = {} } = {}) {
  const n = deco.length;
  const fold = deco.find((a) => a.token === 'f')?.index ?? -1;
  const call = fold >= 0 ? deco.find((a) => a.token === 'c')?.index ?? -1 : -1;
  const never = new Set(unbeaten);
  const barred = (x, a) => a === fold && never.has(x.hand);
  const live = hands.filter((x) => x.weight > 0).map((x) => {
    const over = call_value[x.hand];
    const folded = x.action_ev?.[fold];
    return call < 0 || over == null || folded == null ? x : { ...x, action_ev: x.action_ev.map((ev, a) => (a === call ? folded + over : ev)) };
  });
  const total = live.reduce((s, x) => s + x.weight, 0);
  const share = new Array(n).fill(0);
  deco.forEach((a, i) => { share[a.index] = shares[i]; });
  const known = share.map((_, a) => live.some((x) => x.action_ev?.[a] != null));
  const blind = share.map((v, a) => (known[a] ? 0 : v));
  const strategy = new Map(live.map((x) => [x.hand, blind.slice()]));
  const rest = Math.max(0, 1 - blind.reduce((s, v) => s + v, 0));
  const left = new Map(live.map((x) => [x.hand, rest]));
  for (const x of live) if (fold >= 0 && barred(x, fold) && blind[fold] > 0) { strategy.get(x.hand)[fold] = 0; left.set(x.hand, rest + blind[fold]); }
  const need = share.map((v, a) => (known[a] ? v * total : 0));
  const pairs = [];
  for (const x of live) {
    const ev = x.action_ev || [];
    for (let a = 0; a < n; a++) {
      if (ev[a] == null || barred(x, a)) continue;
      let best = -Infinity;
      if (a === fold && call_value[x.hand] != null) best = ev[call];
      else for (let b = 0; b < n; b++) if (b !== a && ev[b] != null) best = Math.max(best, ev[b]);
      pairs.push({ hand: x.hand, a, first: never.has(x.hand) ? 1 : 0, gain: ev[a] - (best === -Infinity ? 0 : best), w: x.weight });
    }
  }
  pairs.sort((p, q) => q.first - p.first || q.gain - p.gain);
  for (const p of pairs) {
    const l = left.get(p.hand);
    if (l <= 1e-9 || need[p.a] <= 1e-9) continue;
    const take = Math.min(l, need[p.a] / p.w);
    strategy.get(p.hand)[p.a] += take;
    left.set(p.hand, l - take);
    need[p.a] -= take * p.w;
  }
  // What a hand has left (a hand without the EV of an action others have it for): the actions that are still short, then its best one.
  for (const x of [...live].sort((p, q) => never.has(q.hand) - never.has(p.hand))) {
    let l = left.get(x.hand);
    for (let a = 0; a < n && l > 1e-9; a++) {
      if (barred(x, a)) continue;
      const take = Math.min(l, Math.max(0, need[a]) / x.weight);
      strategy.get(x.hand)[a] += take; need[a] -= take * x.weight; l -= take;
    }
    if (l > 1e-9) { const ev = x.action_ev || []; let bi = barred(x, 0) ? 1 : 0; for (let a = bi + 1; a < n; a++) if (!barred(x, a) && (ev[a] ?? -Infinity) > (ev[bi] ?? -Infinity)) bi = a; strategy.get(x.hand)[bi] += l; }
  }
  return Object.fromEntries(strategy);
}
