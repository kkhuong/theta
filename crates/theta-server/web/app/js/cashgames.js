// theta app: the live cash games, in dollars, in the one place the web app keeps them. The same games as `cash` in
// postflop_solve and `theta nash --cash` (crates/theta-study/src/cash.rs); tests/study_units.rs fails when a game or a
// field differs.

export const CASH_GAMES = {
  'wa-1-3': { sb: 1, bb: 3, thirdBlind: false, increment: 1, minBet: 3, maxBet: 300, maxRaises: 3, rake: { fraction: 0.1, cap: 5, type: 'no_flop_no_drop' } },
  'wa-3-5-10': { sb: 3, bb: 5, thirdBlind: true, increment: 5, minBet: 10, maxBet: 300, maxRaises: 3, rake: { fraction: 0.1, cap: 6, type: 'no_flop_no_drop' } },
};

/** The cap of a rake without one: the preflop solver always takes a cap (0 would mean no rake). */
export const NO_CAP = 1e9;
/** A cap field (dollars; blank: none) as the solver takes it, and back. */
/** @typedef {typeof CASH_GAMES['wa-1-3'] & { increment?: number }} Game @param {number | string | null | undefined} field */
export const capChips = (field) => (field === '' || field == null ? NO_CAP : Number(field));
/** @param {number | null | undefined} cap */
export const capField = (cap) => (cap == null || cap >= NO_CAP ? '' : cap);

/** @param {string} id @returns {Game | null} */
export const cashGame = (id) => (Object.hasOwn(CASH_GAMES, id) ? CASH_GAMES[/** @type {keyof typeof CASH_GAMES} */ (id)] : null);

/** The Cash form's fields of a game (the rake in percent, its cap in dollars). @param {string} id */
export function cashFields(id) {
  const { rake, ...g } = CASH_GAMES[/** @type {keyof typeof CASH_GAMES} */ (id)];
  return { ...g, rake: rake.fraction * 100, rakeCap: rake.cap, rakeType: rake.type };
}
