// The device audit of one page state (results/sims_polish_2026-12-19; it extends the phone / tablet audit of
// results/sims_redesign_2026-12-19/phone_audit.js). Evaluated in the page (devices.mjs passes it to the browser as
// the text of a function of `opts`): `{ touch }`. Returns a plain object:
//   over       how far the document scrolls sideways (0 is right)
//   small      visible controls under 44px on a touch screen (grid cells and the card picker left out)
//   scrollers  elements that scroll sideways (only the strip and a wide table may)
//   overlap    pairs of visible text runs that cover each other (text over text)
//   clipped    text cut by a box that hides its overflow (not a scroll box): "…" endings and cut labels
//   contrast   text under WCAG AA (4.5:1; 3:1 from 24px, or 18.66px bold), its colour on the boxes behind it
//   grid       the 13x13 range grid: its size, square, inside the window, never scrolled to
//   fonts      document.fonts.status and whether the page's own font is there
//   safe       the viewport asks for the whole screen (viewport-fit=cover) and the bottom bars pad by the safe area
(opts) => {
  const W = innerWidth;
  const H = innerHeight;
  const touch = !!opts?.touch;
  const name = (e) => `${e.tagName.toLowerCase()}${e.className && typeof e.className === 'string' ? `.${e.className.trim().split(/\s+/).slice(0, 2).join('.')}` : ''}`;
  const styleCache = new Map();
  const cs = (e) => { let s = styleCache.get(e); if (!s) { s = getComputedStyle(e); styleCache.set(e, s); } return s; };
  const vis = (e) => {
    const r = e.getBoundingClientRect();
    if (!(r.width > 0 && r.height > 0)) return false;
    // The content of a closed <details> has a box but is not drawn.
    if (e.checkVisibility && !e.checkVisibility()) return false;
    for (let x = e; x && x !== document.documentElement; x = x.parentElement) {
      const s = cs(x);
      if (s.display === 'none' || s.visibility === 'hidden' || Number(s.opacity) === 0) return false;
    }
    return true;
  };
  const inGrid = (e) => !!e.closest('.sm-cell, .sm-deck-c, .grid, .rg-grid, canvas');

  // ---- sideways scroll and touch targets
  const over = document.documentElement.scrollWidth - W;
  const controls = [...document.querySelectorAll('button, a[href], input:not([type=hidden]), select, textarea, [role=tab], summary')].filter(vis).filter((e) => !inGrid(e));
  // the strip's compact rows are the README's exception (every action is in the 52px bottom bar): listed apart
  const stripSmall = [];
  // heat maps keep their cells (the runout hotness: 52 cards in 13 columns, like the range grid's cells)
  const small = !touch ? [] : controls.filter((e) => !e.closest('.sm-runs')).filter((e) => {
    const r = e.getBoundingClientRect();
    if (e.type === 'checkbox' || e.type === 'radio') { const l = e.closest('label'); const lr = l?.getBoundingClientRect(); return !lr || lr.height < 44; }
    const tiny = r.height < 43.5 || r.width < 43.5;
    if (tiny && e.closest('.sm-strip')) { stripSmall.push(`${name(e)}:${Math.round(r.width)}x${Math.round(r.height)}`); return false; }
    return tiny;
  }).map((e) => { const r = e.getBoundingClientRect(); return `${name(e)}:${(e.textContent || e.value || e.getAttribute('aria-label') || '').trim().slice(0, 14)}:${Math.round(r.width)}x${Math.round(r.height)}`; });
  const scrollers = [...document.querySelectorAll('body *')].filter((e) => e.scrollWidth > e.clientWidth + 1 && ['auto', 'scroll'].includes(cs(e).overflowX) && vis(e)).map(name);

  // ---- text runs: every visible text node's line boxes
  const runs = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, { acceptNode: (n) => (n.nodeValue.trim() ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT) });
  const range = document.createRange();
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const e = n.parentElement;
    if (!e || ['SCRIPT', 'STYLE', 'NOSCRIPT', 'OPTION', 'TEXTAREA', 'TITLE'].includes(e.tagName) || !vis(e)) continue;
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) {
      if (r.width < 1 || r.height < 1) continue;
      if (r.bottom < 0 || r.top > H * 3) continue;
      runs.push({ n, e, r, text: n.nodeValue.trim().slice(0, 24) });
    }
  }
  // fixed / sticky layers: text in one never "overlaps" scrolled text under it (a bar over the page is the design)
  const layerOf = (e) => { for (let x = e; x; x = x.parentElement) { const p = cs(x).position; if (p === 'fixed' || p === 'sticky') return x; } return null; };
  for (const t of runs) t.layer = layerOf(t.e);

  const overlap = [];
  const cell = 64;
  const bins = new Map();
  runs.forEach((t, i) => {
    for (let x = Math.floor(t.r.left / cell); x <= Math.floor(t.r.right / cell); x++) for (let y = Math.floor(t.r.top / cell); y <= Math.floor(t.r.bottom / cell); y++) {
      const k = `${x},${y}`; (bins.get(k) || bins.set(k, []).get(k)).push(i);
    }
  });
  const seen = new Set();
  for (const list of bins.values()) for (let a = 0; a < list.length; a++) for (let b = a + 1; b < list.length; b++) {
    const i = list[a]; const j = list[b];
    const key = i < j ? `${i}:${j}` : `${j}:${i}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const p = runs[i]; const q = runs[j];
    if (p.n === q.n || p.layer !== q.layer) continue;
    if (inGrid(p.e) && inGrid(q.e)) continue;
    const w = Math.min(p.r.right, q.r.right) - Math.max(p.r.left, q.r.left);
    const hh = Math.min(p.r.bottom, q.r.bottom) - Math.max(p.r.top, q.r.top);
    // line boxes of neighbouring lines touch by a pixel or two (line-height under the font's height): 3px is real
    if (w > 2 && hh > 3) overlap.push(`"${p.text}" × "${q.text}" (${Math.round(w)}x${Math.round(hh)} at ${Math.round(p.r.left)},${Math.round(p.r.top)})`);
  }

  // ---- clipped text: a run outside a box that hides overflow, or an ellipsis
  const clipped = [];
  // per axis, the boxes that hide overflow up to the first box that scrolls (what a scroll box holds is reached by
  // scrolling it, so a box further out never cuts it for good)
  const clipBoxes = (e, axis) => {
    const out = [];
    for (let x = e; x && x !== document.body; x = x.parentElement) {
      const o = cs(x)[axis];
      if (o === 'auto' || o === 'scroll') break;
      if (o === 'hidden' || o === 'clip') out.push(x);
    }
    return out;
  };
  const doneEl = new Set();
  for (const t of runs) {
    if (inGrid(t.e) || t.r.bottom < 0 || t.r.top > H) continue;
    let cut = null;
    for (const box of clipBoxes(t.e, 'overflowX')) { const b = box.getBoundingClientRect(); if (t.r.right > b.right + 1 || t.r.left < b.left - 1) { cut = `"${t.text}" cut by ${name(box)} (sideways)`; break; } }
    if (!cut) for (const box of clipBoxes(t.e, 'overflowY')) { const b = box.getBoundingClientRect(); if (t.r.bottom > b.bottom + 2 || t.r.top < b.top - 2) { cut = `"${t.text}" cut by ${name(box)} (height)`; break; } }
    if (cut) clipped.push(cut);
    const e = t.e;
    if (!doneEl.has(e)) {
      doneEl.add(e);
      if (cs(e).textOverflow === 'ellipsis' && e.scrollWidth > e.clientWidth + 1) clipped.push(`"${t.text}" ends in … (${name(e)})`);
    }
  }

  // ---- contrast (WCAG 2.x relative luminance)
  const parse = (c) => { const m = String(c).match(/rgba?\(([^)]+)\)/); if (!m) return null; const v = m[1].split(/[ ,/]+/).filter(Boolean).map(Number); return { r: v[0], g: v[1], b: v[2], a: v.length > 3 ? v[3] : 1 }; };
  const over2 = (top, bot) => ({ r: top.r * top.a + bot.r * (1 - top.a), g: top.g * top.a + bot.g * (1 - top.a), b: top.b * top.a + bot.b * (1 - top.a), a: 1 });
  const lum = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b); };
  const ratio = (a, b) => { const x = lum(a); const y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const bgOf = (e) => {
    const layers = [];
    for (let x = e; x; x = x.parentElement) {
      const s = cs(x);
      if (s.backgroundImage && s.backgroundImage !== 'none') return null; // a gradient or image: not measured
      const c = parse(s.backgroundColor);
      if (c && c.a > 0) { layers.push(c); if (c.a >= 1) break; }
    }
    let bg = { r: 255, g: 255, b: 255, a: 1 };
    for (const c of layers.reverse()) bg = over2(c, bg);
    return bg;
  };
  const contrast = [];
  const doneC = new Set();
  for (const t of runs) {
    const e = t.e;
    if (doneC.has(e) || inGrid(e) || t.r.bottom < 0 || t.r.top > H) continue;
    doneC.add(e);
    if (e.closest('[disabled], [aria-disabled=true], [aria-hidden=true], .sm-chart, svg')) continue; // disabled and decorative text: WCAG's exceptions
    // a box painted over its parent by position (the grid's fills, chips) is not in the ancestor chain: skip those
    if (e.closest('.sm-cell, .sm-fill, .ts-barc')) continue;
    const s = cs(e);
    let fg = parse(s.color);
    const bg = bgOf(e);
    if (!fg || !bg) continue;
    let op = 1; for (let x = e; x; x = x.parentElement) op *= Number(cs(x).opacity);
    fg = over2({ ...fg, a: fg.a * op }, bg);
    const size = parseFloat(s.fontSize);
    const bold = Number(s.fontWeight) >= 700;
    const need = size >= 24 || (bold && size >= 18.66) ? 3 : 4.5;
    const got = ratio(fg, bg);
    if (got < need - 0.005) contrast.push(`"${t.text}" ${got.toFixed(2)}:1 < ${need} (${s.color} on rgb(${Math.round(bg.r)},${Math.round(bg.g)},${Math.round(bg.b)}), ${name(e)})`);
  }

  // ---- the range grid
  let grid = null;
  const g = [...document.querySelectorAll('.sm-grid')].find(vis);
  if (g) {
    const r = g.getBoundingClientRect();
    let scrolled = 0;
    for (let x = g.parentElement; x; x = x.parentElement) scrolled += x.scrollTop || 0;
    scrolled += scrollY;
    grid = { w: Math.round(r.width), h: Math.round(r.height), square: Math.abs(r.width - r.height) <= 2, inside: r.left >= -0.5 && r.right <= W + 0.5 && r.top >= -0.5 && r.bottom <= H + 0.5, scrolled: Math.round(scrolled) };
  }

  // ---- fonts and safe areas
  const fam = cs(document.querySelector('.sm-page, .ts-page, .sh-page, .sr-page') || document.body).fontFamily;
  const first = fam.split(',')[0].trim();
  const fonts = { status: document.fonts?.status, family: first, present: document.fonts ? document.fonts.check(`13px ${first}`) : null };
  const vp = document.querySelector('meta[name=viewport]')?.content || '';
  const bars = [...document.querySelectorAll('.sm-actbar, .ts-bar')].filter(vis);
  const safe = { cover: /viewport-fit\s*=\s*cover/.test(vp), bars: bars.map((b) => `${name(b)} pb ${cs(b).paddingBottom}`) };
  const coarse = matchMedia('(pointer: coarse)').matches;
  return { W, H, coarse, over, nsmall: small.length, small: small.slice(0, 40), stripSmall: stripSmall.length, scrollers, overlap: overlap.slice(0, 30), clipped: clipped.slice(0, 30), contrast: contrast.slice(0, 30), grid, fonts, safe };
}
