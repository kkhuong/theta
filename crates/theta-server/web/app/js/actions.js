// theta app: the action colours and order, the same everywhere (grid, legend, line, tables).
//
// A cell is split left to right from the most aggressive action to fold. These are fixed
// (not themed): a player learns them once. Text on a fill takes ACTION_INK.

/** An action as a page has it: kind 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin'. @typedef {{ kind: string, size?: number | null }} Act */
/** The same with its place before ordering, its colour and the ink on it. @template A @typedef {A & { index: number, color: string, ink: string, series: string }} Decorated */

export const ACTION_COLORS = {
  allin: '#6616BB',
  raise: ['#B0574A', '#C9705F', '#DA9083', '#E4ABA0', '#ECC3BA', '#F2D6CF'], // big to small; more sizes: the last again
  call: '#A5C9A2', // and check
  fold: '#6DA2C0',
};
/** The actions without a size, by the letter a path and a ladder have for them. @type {Record<string, string>} */
export const PASSIVE = { f: 'fold', x: 'check', c: 'call' };
/** Dark and light ink. @type {[string, string]} */
const INK = ['#16181b', '#ffffff'];

/** Readable ink on an action fill. @param {string} color @param {[string, string]} [options] */
export function inkOn(color, [dark, light] = INK) {
  const c = color.replace('#', '');
  const r = parseInt(c.slice(0, 2), 16) / 255;
  const g = parseInt(c.slice(2, 4), 16) / 255;
  const b = parseInt(c.slice(4, 6), 16) / 255;
  /** @param {number} x */
  const lin = (x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);
  const L = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  return L > 0.28 ? dark : light;
}

/**
 * Decorates actions with display order and colour.
 * Each input action: { kind: 'fold'|'check'|'call'|'bet'|'raise'|'allin', size?: number (chips or bb, bigger = bigger), label }
 * Returns a new array in display order (aggressive first), each with { ...a, index (original), color, ink, series }.
 * @template {Act} A @param {readonly A[]} actions @returns {Array<Decorated<A>>}
 */
export function decorate(actions, ink = INK) {
  const withIndex = actions.map((a, index) => ({ ...a, index, color: '', ink: '', series: '' }));
  const aggressive = withIndex.filter((a) => a.kind === 'bet' || a.kind === 'raise').sort((x, y) => (y.size ?? 0) - (x.size ?? 0));
  const reds = ACTION_COLORS.raise;
  aggressive.forEach((a, i) => { a.color = reds[Math.min(i, reds.length - 1)]; a.series = `bet${i + 1}`; });
  for (const a of withIndex) {
    if (a.kind === 'allin') { a.color = ACTION_COLORS.allin; a.series = 'allin'; }
    if (a.kind === 'call' || a.kind === 'check') { a.color = ACTION_COLORS.call; a.series = a.kind; }
    if (a.kind === 'fold') { a.color = ACTION_COLORS.fold; a.series = 'fold'; }
    if (!a.color) { a.color = '#9aa0a6'; a.series = 'other'; }
    a.ink = inkOn(a.color, ink);
  }
  /** @param {Act} a */
  const rank = (a) => (a.kind === 'allin' ? 0 : a.kind === 'bet' || a.kind === 'raise' ? 1 : a.kind === 'call' || a.kind === 'check' ? 3 : a.kind === 'fold' ? 4 : 2);
  return withIndex.sort((x, y) => rank(x) - rank(y) || (y.size ?? 0) - (x.size ?? 0));
}
