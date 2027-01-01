// theta app: a number that fits its cell. A grid's cells are narrow, and what runs over is cut off or painted over: until
// 2026-12-26 an EV of 1000.02 showed as "000.02". A number gives up decimals first, then type size, then turns into
// thousands ("12.3k"); where nothing fits the cell stays empty. A digit is never cut off, and the whole number is in the
// cell's tooltip and the hand's detail. tests/grid_numbers.mjs runs the rule in node; only fitNumbersIn and fitTablesIn touch the page.

/** @type {Array<[number, string]>} */
const UNITS = [[1e3, 'k'], [1e6, 'M'], [1e9, 'B'], [1e12, 'T']];

/** The smallest a cell's type gets: this share of its own size, and never under SMALLEST_PX. */
export const SMALLEST = 0.8;
const SMALLEST_PX = 7;
/** @param {number} px */
const least = (px) => Math.min(1, Math.max(SMALLEST, SMALLEST_PX / px));

/** `t` with every digit a 0, to measure: a table's digits are all that wide (tabular-nums), and a canvas grid whose 1s
 *  are narrower would give two EVs of the same length different forms ("−5M" beside "−5395059").
 *  @param {string} t */
export const even = (t) => t.replace(/\d/g, '0');

/** The sign of `x` as it reads with `d` decimals: none where it reads as 0; `sign`: "+" above zero. @param {number} x @param {number} d @param {boolean} [sign] */
export const signOf = (x, d, sign = false) => (Number(Math.abs(x).toFixed(d)) === 0 ? '' : x < 0 ? '−' : sign ? '+' : '');

/** `x` with `d` decimals, "−" for minus and never "−0"; `sign`: "+" above zero. @param {number} x @param {number} d @param {boolean} [sign] */
export function plain(x, d, sign = false) {
  return `${signOf(x, d, sign)}${Math.abs(x).toFixed(d)}`;
}

/** `x` in thousands, millions .., the longer form first: 12345.6 → ["12.3k", "12k"]; none below 1000. @param {number} x @param {boolean} [sign] */
export function short(x, sign = false) {
  const a = Math.abs(x);
  if (!(a >= 999.5)) return [];
  // The unit is the number's own: 611,619 is 612k, never 1M. Only what rounds to 1000 of it moves up: 999,950 is 1M.
  const own = Math.max(0, UNITS.findLastIndex(([u]) => a >= u));
  return [1, 0].map((d) => {
    const up = own + 1 < UNITS.length && Number((a / UNITS[own][0]).toFixed(d)) >= 1000;
    const [u, name] = UNITS[up ? own + 1 : own];
    return plain(x / u, d, sign).replace(/\.0$/, '') + name;
  });
}

/**
 * How to write `x` in `room` pixels: { text, scale }, `scale` the share of the type size (1 to `min`), text '' where
 * nothing fits. `width(text)`: its width at full size; `d`: the decimals where there is room; `sign`: "+" above zero.
 * @param {number} x @param {number} room @param {(text: string) => number} width @param {{ d?: number, sign?: boolean, min?: number }} [options]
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

/** fitNumber for a canvas, in a type of `px` pixels at most: sets ctx.font and returns the text ('': nothing fits).
 *  @param {CanvasRenderingContext2D} ctx @param {number} x @param {number} room @param {{ px: number, font: (px: number) => string, d?: number, sign?: boolean }} options */
export function canvasNumber(ctx, x, room, { px, font, d = 2, sign = false }) {
  ctx.font = `500 ${px}px ${font}`;
  const { text, scale } = fitNumber(x, room, (t) => ctx.measureText(even(t)).width, { d, sign, min: least(px) });
  if (scale < 1) ctx.font = `500 ${px * scale}px ${font}`;
  return text;
}

/** `t` and its unit: "1000bb", and "12.3k bb". @param {string} t @param {string} unit */
const withUnit = (t, unit) => `${t}${unit && /[kMBT]$/.test(t) ? ' ' : ''}${unit}`;

/** The forms a table's number goes through, one step for the whole table: as it is, fewer decimals, then thousands.
 *  @param {number} x @param {string} full @param {string} [unit] @param {boolean} [sign] */
export function tableForms(x, full, unit = '', sign = false) {
  if (Math.abs(x) < 10) return Array(5).fill(full);
  const s = short(x, sign);
  const forms = [full];
  for (const t of [plain(x, 1, sign), plain(x, 0, sign), s[0], s[1]]) {
    const last = forms[forms.length - 1];
    forms.push(t && withUnit(t, unit).length < last.length ? withUnit(t, unit) : last);
  }
  return forms;
}

/** Fits every table under `root` with cells marked data-num="847000.5" (data-unit, data-sign as they show it) to its card. @param {ParentNode} root */
export function fitTablesIn(root) {
  for (const table of root.querySelectorAll('table')) {
    const cells = /** @type {HTMLElement[]} */ ([...table.querySelectorAll('[data-num]')]);
    const card = table.parentElement;
    if (!cells.length || !card) continue;
    const box = getComputedStyle(card);
    const room = card.clientWidth - parseFloat(box.paddingLeft) - parseFloat(box.paddingRight);
    if (!(room > 0)) continue; // not on screen: fitted when it is
    table.style.fontSize = '';
    const px = parseFloat(getComputedStyle(table).fontSize);
    for (const el of cells) el.dataset.tip ??= el.title;
    const forms = cells.map((el) => tableForms(Number(el.dataset.num), el.dataset.full ??= el.textContent, el.dataset.unit, !!el.dataset.sign));
    // Fewer decimals, then smaller type, then thousands, as in a cell.
    for (const [form, scale] of [[0, 1], [1, 1], [2, 1], [2, SMALLEST], [3, 1], [3, SMALLEST], [4, SMALLEST]]) {
      table.style.fontSize = scale < 1 ? `${px * scale}px` : '';
      cells.forEach((el, i) => { el.textContent = forms[i][form]; el.title = forms[i][form] !== forms[i][0] ? forms[i][0] : el.dataset.tip; });
      if (table.getBoundingClientRect().width <= room + 0.5) break;
    }
  }
}

/** @type {CanvasRenderingContext2D | null} */
let ruler = null;

/** Fits every number under `root` marked data-fit="1000.02" (data-unit="bb": what follows it) to the element it is in. @param {ParentNode} root */
export function fitNumbersIn(root) {
  fitTablesIn(root);
  const els = /** @type {HTMLElement[]} */ ([...root.querySelectorAll('[data-fit]')]);
  if (!els.length) return;
  const rule = ruler ??= /** @type {CanvasRenderingContext2D} */ (document.createElement('canvas').getContext('2d'));
  for (const el of els) el.style.fontSize = '';
  // Everything is read before anything is written, so the page is laid out once.
  const found = els.map((el) => {
    const s = getComputedStyle(el);
    const cell = el.parentElement ?? el;
    const box = getComputedStyle(cell);
    const room = cell.clientWidth - parseFloat(box.paddingLeft) - parseFloat(box.paddingRight) - 1;
    return { el, room, px: parseFloat(s.fontSize), font: `${s.fontWeight} ${s.fontSize} ${s.fontFamily}` };
  });
  for (const { el, room, px, font } of found) {
    if (!(room > 0)) continue; // not on screen: fitted when it is
    rule.font = font;
    const unit = el.dataset.unit || '';
    const { text, scale } = fitNumber(Number(el.dataset.fit), room, (t) => rule.measureText(even(withUnit(t, unit))).width, { min: least(px) });
    el.textContent = text && withUnit(text, unit);
    if (scale < 1) el.style.fontSize = `${px * scale}px`;
  }
}
