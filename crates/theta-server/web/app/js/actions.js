// theta app: the action colours and order, the same everywhere (grid, legend, line, tables).
//
//   all-in              #6616bb
//   bets/raises big→small  #b0574a  #c9705f  #da9083  #e4aba0   (more sizes: the last repeats lighter)
//   call / check        #a5c9a2
//   fold                #6da2c0
//
// A cell is split left to right from the most aggressive action to fold. These are fixed
// (not themed): a player learns them once. Text on a fill takes ACTION_INK.

export const ACTION_COLORS = {
  allin: '#6616bb',
  raise: ['#b0574a', '#c9705f', '#da9083', '#e4aba0'],
  call: '#a5c9a2',
  check: '#a5c9a2',
  fold: '#6da2c0',
};

/** Readable ink on an action fill. */
export function inkOn(color) {
  const c = color.replace('#', '');
  const r = parseInt(c.slice(0, 2), 16) / 255;
  const g = parseInt(c.slice(2, 4), 16) / 255;
  const b = parseInt(c.slice(4, 6), 16) / 255;
  const lin = (x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);
  const L = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  return L > 0.28 ? '#16181b' : '#ffffff';
}

const extra = ['#ecc3ba', '#f2d6cf'];

/**
 * Decorates actions with display order and colour.
 * Each input action: { kind: 'fold'|'check'|'call'|'bet'|'raise'|'allin', size?: number (chips or bb, bigger = bigger), label }
 * Returns a new array in display order (aggressive first), each with { ...a, index (original), color, ink, series }.
 */
export function decorate(actions) {
  const withIndex = actions.map((a, index) => ({ ...a, index }));
  const aggressive = withIndex.filter((a) => a.kind === 'bet' || a.kind === 'raise').sort((x, y) => (y.size ?? 0) - (x.size ?? 0));
  const reds = [...ACTION_COLORS.raise, ...extra];
  aggressive.forEach((a, i) => { a.color = reds[Math.min(i, reds.length - 1)]; a.series = `bet${i + 1}`; });
  for (const a of withIndex) {
    if (a.kind === 'allin') { a.color = ACTION_COLORS.allin; a.series = 'allin'; }
    if (a.kind === 'call' || a.kind === 'check') { a.color = ACTION_COLORS.call; a.series = a.kind; }
    if (a.kind === 'fold') { a.color = ACTION_COLORS.fold; a.series = 'fold'; }
    if (!a.color) { a.color = '#9aa0a6'; a.series = 'other'; }
    a.ink = inkOn(a.color);
  }
  const rank = (a) => (a.kind === 'allin' ? 0 : a.kind === 'bet' || a.kind === 'raise' ? 1 : a.kind === 'call' || a.kind === 'check' ? 3 : a.kind === 'fold' ? 4 : 2);
  return withIndex.sort((x, y) => rank(x) - rank(y) || (y.size ?? 0) - (x.size ?? 0));
}
