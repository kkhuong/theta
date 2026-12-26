// theta app: a number that fits its cell. A grid's cells are narrow, and what runs over is cut off or painted over: until
// 2026-12-26 an EV of 1000.02 showed as "000.02". A number gives up decimals first, then type size, then turns into
// thousands ("12.3k"); where nothing fits the cell stays empty. A digit is never cut off, and the whole number is in the
// cell's tooltip and the hand's detail. tests/grid_numbers.mjs runs the rule in node; only fitNumbersIn touches the page.

const UNITS = [[1e3, 'k'], [1e6, 'M'], [1e9, 'B'], [1e12, 'T']];

/** The smallest a cell's type gets: this share of its own size, and never under SMALLEST_PX. */
export const SMALLEST = 0.8;
const SMALLEST_PX = 7;
const least = (px) => Math.min(1, Math.max(SMALLEST, SMALLEST_PX / px));

/** `t` with every digit a 0, to measure: a table's digits are all that wide (tabular-nums), and a canvas grid whose 1s
 *  are narrower would give two EVs of the same length different forms ("−5M" beside "−5395059"). */
export const even = (t) => t.replace(/\d/g, '0');

/** `x` with `d` decimals, "−" for minus and never "−0"; `sign`: "+" above zero. */
export function plain(x, d, sign = false) {
  const t = Math.abs(x).toFixed(d);
  return `${Number(t) === 0 ? '' : x < 0 ? '−' : sign ? '+' : ''}${t}`;
}

/** `x` in thousands, millions .., the longer form first: 12345.6 → ["12.3k", "12k"]; none below 1000. */
export function short(x, sign = false) {
  const out = [];
  for (const d of [1, 0]) {
    // By the rounded number: 999,960 is 1M, not 1000k.
    const unit = UNITS.filter(([u]) => Number((Math.abs(x) / u).toFixed(d)) >= 1 && Math.abs(x) >= 999.5).pop();
    if (unit) out.push(plain(x / unit[0], d, sign).replace(/\.0$/, '') + unit[1]);
  }
  return out;
}

/**
 * How to write `x` in `room` pixels: { text, scale }, `scale` the share of the type size (1 to `min`), text '' where
 * nothing fits. `width(text)`: its width at full size; `d`: the decimals where there is room; `sign`: "+" above zero.
 */
export function fitNumber(x, room, width, { d = 2, sign = false, min = SMALLEST } = {}) {
  if (x == null || !Number.isFinite(x)) return { text: '', scale: 1 };
  const low = Math.abs(x) < 10 ? Math.min(d, 1) : 0; // 0.43 is not 0
  for (let k = d; k >= low; k--) {
    const text = plain(x, k, sign);
    if (width(text) <= room) return { text, scale: 1 };
  }
  for (const text of [plain(x, low, sign), ...short(x, sign)]) {
    const scale = Math.min(1, room / width(text));
    if (scale >= min) return { text, scale };
  }
  return { text: '', scale: 1 };
}

/** fitNumber for a canvas, in a type of `px` pixels at most: sets ctx.font and returns the text ('': nothing fits). */
export function canvasNumber(ctx, x, room, { px, font, d = 2, sign = false }) {
  ctx.font = `500 ${px}px ${font}`;
  const { text, scale } = fitNumber(x, room, (t) => ctx.measureText(even(t)).width, { d, sign, min: least(px) });
  if (scale < 1) ctx.font = `500 ${px * scale}px ${font}`;
  return text;
}

let ruler = null;

/** Fits every number under `root` marked data-fit="1000.02" (data-unit="bb": what follows it) to the element it is in. */
export function fitNumbersIn(root) {
  const els = [...root.querySelectorAll('[data-fit]')];
  if (!els.length) return;
  ruler ??= document.createElement('canvas').getContext('2d');
  for (const el of els) el.style.fontSize = '';
  // Everything is read before anything is written, so the page is laid out once.
  const found = els.map((el) => {
    const s = getComputedStyle(el);
    const box = getComputedStyle(el.parentElement);
    const room = el.parentElement.clientWidth - parseFloat(box.paddingLeft) - parseFloat(box.paddingRight) - 1;
    return { el, room, px: parseFloat(s.fontSize), font: `${s.fontWeight} ${s.fontSize} ${s.fontFamily}` };
  });
  for (const { el, room, px, font } of found) {
    if (!(room > 0)) continue; // not on screen: fitted when it is
    ruler.font = font;
    const unit = el.dataset.unit || '';
    const { text, scale } = fitNumber(Number(el.dataset.fit), room, (t) => ruler.measureText(even(t + unit)).width, { min: least(px) });
    el.textContent = text && text + unit;
    if (scale < 1) el.style.fontSize = `${px * scale}px`;
  }
}
