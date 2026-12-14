// The 13x13 grid on a canvas: the small strategy grids of the tree rows, the
// info popup and the PNG export. It takes the same cell specs as
// widgets/grid.js (see there), so a range mode draws alike everywhere.
//
//   drawGrid(canvas, cellOf, { cell: 4, gap: 0, labels: false })
//   gridPng(cellOf, { title, cell: 56 })      -> Promise<Blob>

import { CLASS_NAMES } from './grid.js';

const cache = new Map();
const inkCache = new Map();
let inkProbe = null;
let cacheTheme = null;
let probe = null;

/** A CSS colour (with var() or color-mix()) as something a canvas takes. */
export function resolveColor(css) {
  const root = document.documentElement;
  // The theme and the colours of Preferences > Colors (set on the root element) decide what a token resolves to.
  const theme = getComputedStyle(root).getPropertyValue('--surface') + getComputedStyle(root).getPropertyValue('--series-1') + root.style.cssText;
  if (theme !== cacheTheme) {
    cache.clear();
    cacheTheme = theme;
  }
  if (cache.has(css)) return cache.get(css);
  if (!probe) {
    probe = document.createElement('span');
    probe.style.display = 'none';
    document.body.append(probe);
  }
  probe.style.color = '';
  probe.style.color = css;
  const value = getComputedStyle(probe).color || '#888';
  cache.set(css, value);
  return value;
}

/**
 * Black or white, whichever reads better on a CSS colour, for a fill whose colour is mixed from
 * tokens the user can change (the EV colormap of Preferences > Colors).
 */
export function inkOn(css) {
  const value = resolveColor(css);
  if (inkCache.has(value)) return inkCache.get(value);
  // The browser gives a mixed colour in the space it was mixed in (oklab ..); a pixel of a canvas
  // gives it as sRGB, which is what the contrast of the two inks is measured in.
  if (!inkProbe) {
    const canvas = document.createElement('canvas');
    canvas.width = 1;
    canvas.height = 1;
    inkProbe = canvas.getContext('2d', { willReadFrequently: true });
  }
  inkProbe.fillStyle = '#808080';
  inkProbe.fillStyle = value;
  inkProbe.fillRect(0, 0, 1, 1);
  const [r, g, b] = [...inkProbe.getImageData(0, 0, 1, 1).data].slice(0, 3).map((v) => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; });
  // From a relative luminance of 0.179 up black contrasts more than white, and there both reach
  // 4.58 : 1: pure black, because the text colour of the light theme (#0b0b0b) would fall just short.
  const ink = 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 ? '#000000' : '#ffffff';
  inkCache.set(value, ink);
  return ink;
}

const KIND = (row, col) => (row === col ? '--cell-pair' : row < col ? '--cell-suited' : '--cell-offsuit');

/**
 * Draws the grid. `cell` is the width of a cell in CSS pixels (its height follows `aspect`),
 * `gap` the space between cells; with `labels` each cell carries its hand and value.
 */
export function drawGrid(canvas, cellOf, { cell = 4, gap = 0, labels = false, aspect = 1, ratio = window.devicePixelRatio || 1, top = 0, background = null } = {}) {
  const w = cell;
  const hgt = cell / aspect;
  const width = 13 * w + 12 * gap;
  const height = 13 * hgt + 12 * gap + top;
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  canvas.style.width = `${width}px`;
  canvas.style.height = `${height}px`;
  const g = canvas.getContext('2d');
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  g.clearRect(0, 0, width, height);
  if (background) {
    g.fillStyle = resolveColor(background);
    g.fillRect(0, 0, width, height);
  }
  const text = resolveColor('var(--text)');
  const muted = resolveColor('var(--text-2)');
  for (let row = 0; row < 13; row++) {
    for (let col = 0; col < 13; col++) {
      const index = (12 - row) * 13 + (12 - col);
      const x = col * (w + gap);
      const y = top + row * (hgt + gap);
      let spec = null;
      try {
        spec = cellOf(index);
      } catch {
        spec = null;
      }
      g.fillStyle = resolveColor(`var(--act-inactive, var(${KIND(row, col)}))`);
      g.fillRect(x, y, w, hgt);
      let ink = muted;
      let outlined = false;
      if (spec?.dim) {
        g.fillStyle = resolveColor('color-mix(in oklab, var(--page) 70%, var(--muted))');
        g.fillRect(x, y, w, hgt);
      } else if (spec?.segments) {
        let at = 0;
        for (const segment of spec.segments) {
          const part = Math.min(1 - at, Math.max(0, segment.fraction));
          g.fillStyle = resolveColor(segment.color);
          g.fillRect(x + at * w, y, part * w, hgt);
          at += part;
        }
        ink = '#ffffff';
        outlined = true;
      } else if (spec?.pie) {
        let at = -Math.PI / 2;
        const r = Math.min(w, hgt) * 0.42;
        for (const segment of spec.pie) {
          const to = at + Math.max(0, segment.fraction) * 2 * Math.PI;
          g.beginPath();
          g.moveTo(x + w / 2, y + hgt / 2);
          g.arc(x + w / 2, y + hgt / 2, r, at, to);
          g.closePath();
          g.fillStyle = resolveColor(segment.color);
          g.fill();
          at = to;
        }
        ink = '#ffffff';
        outlined = true;
      } else if (spec && spec.fraction > 0) {
        const fraction = Math.min(1, spec.fraction);
        g.fillStyle = resolveColor(spec.color);
        g.fillRect(x, y, fraction * w, hgt);
        ink = fraction >= 0.55 ? resolveColor(spec.on || 'var(--on-fill)') : text;
      }
      if (!labels) continue;
      const size = Math.max(8, Math.round(w * 0.24));
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      const lines = [CLASS_NAMES[index]];
      if (spec?.value != null && !spec.dim) lines.push(String(spec.value));
      lines.forEach((line, i) => {
        g.font = `${i === 0 ? 600 : 500} ${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
        const ly = y + hgt / 2 + (i - (lines.length - 1) / 2) * (size + 2);
        if (outlined) {
          g.lineWidth = 2.5;
          g.strokeStyle = 'rgba(0, 0, 0, 0.55)';
          g.strokeText(line, x + w / 2, ly);
        }
        g.fillStyle = ink;
        g.fillText(line, x + w / 2, ly);
      });
    }
  }
  return canvas;
}

/** The grid as a PNG, with a title line above it. */
export function gridPng(cellOf, { title = '', cell = 56 } = {}) {
  const canvas = document.createElement('canvas');
  const top = title ? 34 : 0;
  drawGrid(canvas, cellOf, { cell, gap: 2, labels: true, aspect: 1.18, ratio: 2, top, background: 'var(--surface)' });
  if (title) {
    const g = canvas.getContext('2d');
    g.fillStyle = resolveColor('var(--text)');
    g.font = '600 15px system-ui, -apple-system, "Segoe UI", sans-serif';
    g.textAlign = 'left';
    g.textBaseline = 'middle';
    g.fillText(title, 4, 16, 13 * cell + 16);
  }
  return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('The browser could not make the image.'))), 'image/png'));
}

/** Hands a blob or text to the browser as a download. */
export function saveBlob(content, name, type = 'application/octet-stream') {
  const blob = content instanceof Blob ? content : new Blob([content], { type });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.style.display = 'none';
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}
