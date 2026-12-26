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
