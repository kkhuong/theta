// theta app: range grids fit the window (the owner, 2026-12-16: "I should never need to scroll down to see a range or
// edit a range"). A grid's side is the smallest of the width it is given, its largest size (CSS) and the height left
// under its top in the pane, page or dialog body that scrolls it, measured as if that were scrolled to the top. So a
// grid on any page or dialog shows whole, its bottom edge inside the window, at any window size; cells stay square.
// A grid further down a scrolling list (ranges of every player in a side panel) is never taller than what shows.
//
//   fitGrid(wrap, { min, below, onFit })   wrap: the square box of a grid (.rv-gridwrap). Sets --rv-fit on it (px)
//                                           and measures again whenever the window, the box or what scrolls it
//                                           changes size. min: never smaller (default 240: labels stay readable),
//                                           below: px kept free under the grid (default 8), onFit(side) after each change.
//                                           Calling it again for the same box (a viewer put back on the page) only
//                                           measures again.
//   refitGrids()                           measures every grid on the page again
//
// One window listener and one ResizeObserver serve every grid; a box that left the page is dropped at the next
// measure (its options stay with it, so putting it back and calling fitGrid again resumes).

/** @typedef {{ min?: number, below?: number, onFit?: ((px: number) => void) | null }} FitOptions */

/** @type {WeakMap<HTMLElement, { min: number, below: number, onFit: ((px: number) => void) | null, last: number | null }>} */
const opts = new WeakMap();
/** @type {Set<HTMLElement>} */
const live = new Set();
/** @type {Set<Element>} */
const watched = new Set(); // what scrolls the grids, and its content
let queued = false;

const ro = typeof ResizeObserver === 'function' ? new ResizeObserver(() => refitGrids()) : null;
if (typeof window !== 'undefined') window.addEventListener('resize', () => refitGrids());

/** @param {HTMLElement} wrap @param {FitOptions} [options] */
export function fitGrid(wrap, options) {
  if (options || !opts.has(wrap)) {
    const { min = 240, below = 8, onFit = null } = options || {};
    opts.set(wrap, { min, below, onFit, last: null });
  }
  if (!live.has(wrap)) { live.add(wrap); ro?.observe(wrap); }
  refitGrids();
}

export function refitGrids() {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    for (const wrap of [...live]) {
      if (!wrap.isConnected) { live.delete(wrap); ro?.unobserve(wrap); continue; }
      fit(wrap);
    }
    for (const x of [...watched]) if (!x.isConnected) { watched.delete(x); ro?.unobserve(x); }
  });
}

/** @param {Element} el */
const scrolls = (el) => { const o = getComputedStyle(el).overflowY; return o === 'auto' || o === 'scroll'; };

/** The nearest ancestor that scrolls (a pane, a page, a dialog body), or null for the window. @param {Element} el */
function scroller(el) {
  for (let p = el.parentElement; p && p !== document.body && p !== document.documentElement; p = p.parentElement) if (scrolls(p)) return p;
  return null;
}

/** @param {HTMLElement} wrap */
function fit(wrap) {
  const o = opts.get(wrap);
  const r = wrap.getBoundingClientRect();
  if (!o || (!r.width && !r.height)) return; // not shown (a closed tab, display: none)
  const c = scroller(wrap);
  let top; // the grid's top in what scrolls it, from its top edge, as if scrolled to the top
  let room; // the height that shows
  if (c) {
    // What scrolls the grid, and its content: a change of either (a note above the grid, a pane resized) measures again.
    for (const x of [c, ...c.children]) if (ro && !watched.has(x)) { watched.add(x); ro.observe(x); }
    const cs = getComputedStyle(c);
    const edge = c.getBoundingClientRect().top + c.clientTop;
    top = r.top - edge + c.scrollTop;
    room = c.clientHeight;
    // A box that grows with its content up to a max-height (a dialog body) shows up to that height, and the dialog
    // around it still fits the window; any other box shows no further than the window's bottom edge.
    const max = parseFloat(cs.maxHeight);
    if (Number.isFinite(max) && c.scrollHeight <= c.clientHeight + 1) room = Math.max(room, max - 2 * c.clientTop);
    else room = Math.min(room, window.innerHeight - edge);
    room -= parseFloat(cs.paddingBottom) || 0;
  } else {
    top = r.top + window.scrollY;
    room = window.innerHeight;
  }
  // A grid that can show whole under what is above it takes that height. One that starts too far down to (a range in
  // a list of ranges further down a side panel) is not shrunk for nothing: it keeps its size, at most what shows at
  // once, so scrolling to it shows it whole.
  const under = Math.floor(room - top - o.below - 2);
  const side = under >= o.min ? under : Math.max(o.min, Math.floor(room - o.below - 48));
  if (side === o.last) return;
  o.last = side;
  wrap.style.setProperty('--rv-fit', `${side}px`);
  o.onFit?.(side);
}
