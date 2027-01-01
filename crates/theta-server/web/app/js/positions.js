// theta app: the names of the positions, the one place that lists, orders and reads them: the twin of crates/theta-cards/src/positions.rs
// (tests/positions.rs holds the two together). Our names count back from the big blind: n-handed = the last n of U9 U8 U7 LJ HJ CO BTN SB BB.
// No DOM.

/** Every position, the big blind first. */
export const POSITIONS = ['BB', 'SB', 'BTN', 'CO', 'HJ', 'LJ', 'U7', 'U8', 'U9'];
/** The same, first to act before the flop first. */
export const SEATS = [...POSITIONS].reverse();
/** The positions opponent models tell apart: EP is every seat before the LJ. */
export const GROUPS = ['EP', ...SEATS.slice(3)];

/** The names of an n-handed table in the order they act before the flop; ten or more players add U10, U11 ... before U9. @param {number} n */
export const seatLabels = (n) => [...Array.from({ length: Math.max(0, n - 9) }, (_, i) => `U${n - i}`), ...SEATS.slice(Math.max(0, 9 - n))];

/** One of our names from a file's, which may call the button BU; null for any other. @param {string} name */
export const positionNamed = (name) => (name === 'BU' ? 'BTN' : POSITIONS.includes(name) ? name : null);

/** The place in the order they act after the flop: the blinds first, the button last, what is no position after it. Heads-up the big blind is first:
 *  the button posts the small blind, and is called BTN or SB. @param {string} position @param {number | string | null | undefined} dealtIn players dealt in; not said, more than two */
export function afterFlop(position, dealtIn) {
  if (!SEATS.includes(position)) return SEATS.length;
  return Number(dealtIn) === 2 ? Number(position !== 'BB') : (SEATS.indexOf(position) + 2) % SEATS.length;
}

/** The place of a position in a table of `n` in preflop order (the big blind last), below 0 for none. `deadSb`: no small blind. @param {string} position @param {number} n */
export function seatOf(position, n, deadSb = false) {
  if (n === 2) return position === 'BB' ? 1 : ['SB', 'BTN'].includes(position) ? 0 : -1;
  const back = POSITIONS.filter((p) => !(deadSb && p === 'SB')).indexOf(position);
  return back < 0 ? -1 : n - 1 - back;
}

/** The position of a place in a table of `n`, null for one without a name here. @param {number} seat @param {number} n */
export const positionOf = (seat, n, deadSb = false) => POSITIONS.find((p) => (n > 2 || p !== 'BTN') && seatOf(p, n, deadSb) === seat && seat >= 0) || null;
