// theta app: a board as text, for every page. boardCards reads it as it is written, Kh7d2c or Kh 7d 2c, never with commas (the owner, 2027-01-01):
// how many cards a board has is the length of what it read, not of the text. parseBoard (moved from Lab's board.js) also takes the shorthand
// that the board's field turns into cards, in any case and with or without spaces:
//   "Jh9d3d"           every card with its suit
//   "J84dcs"           the ranks first, then their suits in the same order (Jd 8c 4s)
//   "Jh93dd"           some cards with suits, the others' suits at the end, in order (Jh 9d 3d)
//   "K72r"  rainbow    "K72tt" two-tone    "K72m" monotone   (also "rainbow", "twotone", "mono")
// A texture picks one board of that kind, always the same one: the ranks high to low, with the
// first suits in the order spades, hearts, diamonds, clubs that give the texture (K72r = Ks7h2d,
// K72tt = Ks7s2h, K72m = Ks7s2s). Text only: which cards a texture means, nothing about play.

/** The cards, or what is wrong. @typedef {{ cards: string[], error?: undefined } | { error: string, cards?: undefined }} Parsed */

const RANKS = 'AKQJT98765432';
const SUITS = 'shdc';
const TEXTURES = [['rainbow', 'r'], ['twotones', 'tt'], ['twotone', 'tt'], ['monotone', 'm'], ['mono', 'm'], ['tt', 'tt'], ['r', 'r'], ['m', 'm']];

/** @param {string} c */
const isRank = (c) => RANKS.includes(c.toUpperCase());
/** @param {string} c */
const isSuit = (c) => SUITS.includes(c);
/** @param {string} rank @param {string} suit */
const card = (rank, suit) => rank.toUpperCase() + suit;

/** What a board that cannot be read is answered with. */
export const WRITE_BOARD = 'Write the board like Kh7d2c.';

/** The cards of a board as it is written, "Kh7d2c" or "Kh 7d 2c" in any case: ["Kh", "7d", "2c"]; none for a text that is no board.
 *  @param {string | null | undefined} text @returns {string[]} */
export function boardCards(text) {
  const s = String(text || '').replace(/\s+/g, '');
  return /^([2-9TJQKA][shdc])*$/i.test(s) ? (s.match(/../g) || []).map((c) => card(c[0], c[1].toLowerCase())) : [];
}

/** A typed board as cards: { cards: ["Ks", "7h", "2d"] } or { error }. `need` is how many cards are wanted (3-5), or null.
 *  @param {string} text @param {number | null} [need] @returns {Parsed} */
export function parseBoard(text, need = null) {
  const s = String(text || '').toLowerCase().replace(/\s+/g, '');
  if (!s) return { error: 'Enter a board.' };
  for (const [word, kind] of TEXTURES) {
    if (!s.endsWith(word)) continue;
    const ranks = s.slice(0, -word.length);
    if (!ranks.length || ![...ranks].every(isRank)) continue;
    if (need != null && ranks.length !== need) continue;
    return textured(ranks, kind);
  }
  // A run of suits at the end belongs to the cards written without one, in order.
  let end = s.length;
  while (end > 0 && isSuit(s[end - 1])) end -= 1;
  const tail = s.slice(end);
  const body = s.slice(0, end);
  const items = [];
  for (let i = 0; i < body.length; i++) {
    const c = body[i];
    if (!isRank(c)) return { error: WRITE_BOARD };
    const next = body[i + 1];
    if (next && isSuit(next)) { items.push(card(c, next)); i += 1; } else items.push(c);
  }
  const bare = items.filter((x) => x.length === 1).length;
  const suits = [...tail];
  // "Ks7h2d": the body is "Ks7h2" and the tail "d", the last card's own suit.
  if (bare !== suits.length) return { error: bare > suits.length ? 'Give every card a suit, or end with r, tt or m (rainbow, two-tone, monotone).' : 'More suits than cards.' };
  const cards = items.map((x) => (x.length === 1 ? card(x, suits.shift() ?? '') : x));
  return check(cards, need);
}

/** What stands in a board's field while it is typed: its cards, one or two of them or none too, or what is wrong. @param {string} text @returns {Parsed} */
export function typedBoard(text) {
  const cards = boardCards(text);
  return !text.trim() || (cards.length && cards.length < 3 && new Set(cards).size === cards.length) ? { cards } : parseBoard(text);
}

/** @param {string[]} cards @param {number | null} need @returns {Parsed} */
function check(cards, need) {
  if (new Set(cards).size !== cards.length) return { error: 'A card appears twice.' };
  if (need != null && cards.length !== need) return { error: `Enter ${need} cards.` };
  if (cards.length < 3 || cards.length > 5) return { error: 'A board has 3 to 5 cards.' };
  return { cards };
}

/** The first board, in the canonical order, with these ranks and this texture. @param {string} ranksText @param {string} kind @returns {Parsed} */
function textured(ranksText, kind) {
  const ranks = [...ranksText].map((r) => r.toUpperCase()).sort((a, b) => RANKS.indexOf(a) - RANKS.indexOf(b));
  const n = ranks.length;
  /** @param {string[]} suits */
  const ok = (suits) => {
    /** @type {Record<string, number>} */
    const counts = {};
    for (const x of suits) counts[x] = (counts[x] || 0) + 1;
    const distinct = Object.keys(counts).length;
    if (kind === 'r') return distinct === n;
    if (kind === 'm') return distinct === 1;
    return distinct === 2 && Math.max(...Object.values(counts)) <= 2;
  };
  const suits = new Array(n);
  /** @type {string[] | null} */
  let found = null;
  (function walk(i) {
    if (found) return;
    if (i === n) {
      const cards = ranks.map((r, k) => card(r, suits[k]));
      if (new Set(cards).size === n && ok(suits)) found = cards;
      return;
    }
    for (const x of SUITS) { suits[i] = x; walk(i + 1); if (found) return; }
  })(0);
  if (!found) return { error: `There is no ${kind === 'r' ? 'rainbow' : kind === 'm' ? 'monotone' : 'two-tone'} board with ${ranks.join('')}.` };
  return check(found, null);
}
