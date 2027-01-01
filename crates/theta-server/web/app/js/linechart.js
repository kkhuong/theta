// theta app: a line chart in SVG for the hand tools (Quick graph, node plots): series in the
// categorical colours of handtools.css (never the action colours), a legend whose entries switch
// series on and off, a crosshair with a tooltip of every series' value, keyboard ← → along the
// points, Save as PNG / SVG. Conventions as study.js's equity graph (GUI.md).
//
//   const c = lineChart({ label, height })
//   c.set({ xLabel, yLabel, y2Label, xFormat, yFormat, y2Format, zeroLine,
//           series: [{ name, points: [[x, y], ..], labels?: [..], axis?: 'right', dashed?, color? }] })
//   c.el, c.savePng(name), c.saveSvg(name)

import { h, clear, button } from './ui.js';
import { downloadBlob } from './handkit.js';

/** A line: points [x, y], a label per point. @typedef {{ name: string, points: Array<[number, number]>, labels?: string[], axis?: string, dashed?: boolean, area?: boolean, color?: string }} Series */
/** @typedef {(v: number) => string} Format */
/** @typedef {{ series: Series[], xLabel?: string, yLabel?: string, y2Label?: string, xFormat?: Format, yFormat?: Format, y2Format?: Format, yRange?: [number, number], y2Range?: [number, number], zeroLine?: boolean }} ChartData */

const NS = 'http://www.w3.org/2000/svg';
/** @param {string} tag @param {Record<string, string | number | null>} [attrs] @param {string} [text] */
const svg = (tag, attrs = {}, text) => {
  const e = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs || {})) if (v != null) e.setAttribute(k, String(v));
  if (text != null) e.textContent = text;
  return e;
};

/** @param {number} min @param {number} max @param {number} [count] */
function ticks(min, max, count = 5) {
  if (!(max > min)) return [min];
  const raw = (max - min) / count;
  const p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * p).find((s) => s >= raw) || raw;
  const out = [];
  for (let v = Math.ceil(min / step - 1e-9) * step; v <= max + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return out;
}
/** @param {number} v */
const trim = (v) => {
  const a = Math.abs(v);
  const t = a >= 100 ? v.toFixed(0) : a >= 10 ? v.toFixed(1) : a >= 1 ? v.toFixed(2) : v.toFixed(3);
  return t.includes('.') ? t.replace(/0+$/, '').replace(/\.$/, '') : t;
};
/** @param {Series[]} series @returns {[number, number]} */
function extent(series) {
  let lo = Infinity;
  let hi = -Infinity;
  for (const s of series) for (const p of s.points) { const v = p[1]; if (v == null || !Number.isFinite(v)) continue; lo = Math.min(lo, v); hi = Math.max(hi, v); }
  if (lo === Infinity) return [0, 1];
  if (lo === hi) return [lo - 1, hi + 1];
  const pad = (hi - lo) * 0.06;
  return [lo - pad, hi + pad];
}

export function lineChart({ label = 'Chart', height = 300 } = {}) {
  const W = 680;
  const H = height;
  const L = 52;
  const R = 52;
  const T = 12;
  const B = 34;
  const legend = h('div', { class: 'ht-legend', role: 'group', 'aria-label': 'Series shown' });
  const box = h('div', { class: 'ht-chartbox' });
  const tip = h('div', { class: 'ht-tip', hidden: true, role: 'status' });
  const el = h('div', { class: 'ht-chart' }, legend, h('div', { class: 'ht-chartwrap' }, box, tip));
  /** @type {ChartData} */
  let data = { series: [] };
  const hidden = new Set();
  /** @type {Element | null} */
  let svgEl = null;
  let cursor = -1;

  function draw() {
    const shown = data.series.map((s, i) => ({ ...s, i })).filter((s) => !hidden.has(s.i) && s.points?.length);
    const left = shown.filter((s) => s.axis !== 'right');
    const right = shown.filter((s) => s.axis === 'right');
    let xmin = Infinity;
    let xmax = -Infinity;
    for (const s of shown) for (const p of s.points) { xmin = Math.min(xmin, p[0]); xmax = Math.max(xmax, p[0]); }
    if (!(xmax > xmin)) { xmin = 0; xmax = 1; }
    const yr = data.yRange || extent(left.length ? left : shown);
    const y2r = right.length ? data.y2Range || extent(right) : null;
    const pw = W - L - (y2r ? R : 12);
    const ph = H - T - B;
    /** @param {number} v */
    const X = (v) => L + ((v - xmin) / (xmax - xmin)) * pw;
    /** @param {number} v @param {[number, number] | null} [r] */
    const Y = (v, r = yr) => { const [lo, hi] = r ?? yr; return T + (1 - (v - lo) / (hi - lo)) * ph; };
    const s = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'ht-svg', role: 'img', 'aria-label': `${label}: ${shown.map((x) => x.name).join(', ')}` });
    const xf = data.xFormat || trim;
    const yf = data.yFormat || trim;
    for (const t of ticks(yr[0], yr[1])) {
      s.append(svg('line', { x1: L, x2: L + pw, y1: Y(t), y2: Y(t), class: t === 0 && data.zeroLine ? 'ht-axis' : 'ht-grid' }));
      s.append(svg('text', { x: L - 6, y: Y(t) + 3, class: 'ht-tick', 'text-anchor': 'end' }, yf(t)));
    }
    if (y2r) for (const t of ticks(y2r[0], y2r[1])) s.append(svg('text', { x: L + pw + 6, y: Y(t, y2r) + 3, class: 'ht-tick' }, (data.y2Format || trim)(t)));
    for (const t of ticks(xmin, xmax, 6)) s.append(svg('text', { x: X(t), y: T + ph + 14, class: 'ht-tick', 'text-anchor': 'middle' }, xf(t)));
    s.append(svg('line', { x1: L, x2: L + pw, y1: T + ph, y2: T + ph, class: 'ht-axis' }));
    if (data.xLabel) s.append(svg('text', { x: L + pw / 2, y: H - 3, class: 'ht-tick', 'text-anchor': 'middle' }, data.xLabel));
    if (data.yLabel) s.append(svg('text', { x: 10, y: T + ph / 2, class: 'ht-tick', 'text-anchor': 'middle', transform: `rotate(-90 10 ${T + ph / 2})` }, data.yLabel));
    if (y2r && data.y2Label) s.append(svg('text', { x: W - 8, y: T + ph / 2, class: 'ht-tick', 'text-anchor': 'middle', transform: `rotate(90 ${W - 8} ${T + ph / 2})` }, data.y2Label));
    for (const ser of shown) {
      const r = ser.axis === 'right' ? y2r : yr;
      let d = '';
      for (const p of ser.points) { if (p[1] == null || !Number.isFinite(p[1])) continue; d += `${d ? 'L' : 'M'}${X(p[0]).toFixed(1)},${Y(p[1], r).toFixed(1)}`; }
      s.append(svg('path', { d, class: `ht-line ht-s${ser.i % 8}${ser.dashed ? ' dashed' : ''}`, style: ser.color ? `stroke:${ser.color}` : null }));
      // A direct label at the line's end, as GUI.md asks of charts.
      const lastP = [...ser.points].reverse().find((p) => p[1] != null && Number.isFinite(p[1]));
      if (lastP && shown.length <= 6) s.append(svg('text', { x: X(lastP[0]) - 4, y: Y(lastP[1], r) - 5, class: `ht-dlabel ht-t${ser.i % 8}`, 'text-anchor': 'end' }, ser.name));
    }
    const cross = svg('line', { y1: T, y2: T + ph, class: 'ht-cross', visibility: 'hidden' });
    const dots = shown.map((ser) => svg('circle', { r: 3.5, class: `ht-dot ht-f${ser.i % 8}`, visibility: 'hidden' }));
    s.append(cross, ...dots);
    const hit = svg('rect', { x: L, y: T, width: pw, height: ph, fill: 'transparent' });
    s.append(hit);
    const base = shown[0];
    /** @param {number} index */
    function at(index) {
      if (!base) return;
      cursor = Math.max(0, Math.min(base.points.length - 1, index));
      const x = base.points[cursor][0];
      cross.setAttribute('x1', String(X(x))); cross.setAttribute('x2', String(X(x))); cross.setAttribute('visibility', 'visible');
      /** @type {HTMLElement[]} */
      const rows = [];
      shown.forEach((ser, k) => {
        let best = null;
        for (const p of ser.points) if (best == null || Math.abs(p[0] - x) < Math.abs(best[0] - x)) best = p;
        const j = best ? ser.points.indexOf(best) : -1;
        if (best && best[1] != null && Number.isFinite(best[1])) {
          dots[k].setAttribute('cx', String(X(best[0]))); dots[k].setAttribute('cy', String(Y(best[1], ser.axis === 'right' ? y2r : yr))); dots[k].setAttribute('visibility', 'visible');
          rows.push(h('div', { class: 'ht-tiprow' }, h('span', { class: `sw ht-f${ser.i % 8}` }), `${ser.name}${ser.labels?.[j] ? ` ${ser.labels[j]}` : ''}: `, h('b', null, (ser.axis === 'right' ? data.y2Format || trim : yf)(best[1]))));
        } else dots[k].setAttribute('visibility', 'hidden');
      });
      clear(tip, h('div', { class: 'small muted' }, `${data.xLabel || 'x'} ${xf(x)}`), rows);
      tip.hidden = false;
    }
    hit.addEventListener('mousemove', (e) => {
      if (!base) return;
      const r = s.getBoundingClientRect();
      const x = xmin + ((((e.clientX - r.left) / r.width) * W - L) / pw) * (xmax - xmin);
      let best = 0;
      base.points.forEach((p, i) => { if (Math.abs(p[0] - x) < Math.abs(base.points[best][0] - x)) best = i; });
      at(best);
    });
    hit.addEventListener('mouseleave', () => { tip.hidden = true; cross.setAttribute('visibility', 'hidden'); dots.forEach((d) => d.setAttribute('visibility', 'hidden')); });
    box.tabIndex = 0;
    box.setAttribute('aria-label', `${label}: arrows move along the points`);
    box.onkeydown = (e) => {
      if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') { at(cursor + (e.key === 'ArrowRight' ? 1 : -1)); e.preventDefault(); e.stopPropagation(); }
      if (e.key === 'Escape') { tip.hidden = true; e.stopPropagation(); }
    };
    clear(box, s);
    svgEl = s;
  }

  function drawLegend() {
    clear(legend, data.series.map((ser, i) => {
      const b = h('button', { type: 'button', class: 'ht-leg', 'aria-pressed': String(!hidden.has(i)), title: 'Show or hide this series' }, h('span', { class: `sw ht-f${i % 8}${ser.dashed ? ' dashed' : ''}` }), ser.name);
      b.addEventListener('click', () => { if (hidden.has(i)) hidden.delete(i); else hidden.add(i); b.setAttribute('aria-pressed', String(!hidden.has(i))); draw(); });
      return b;
    }));
  }

  /** The SVG with the page's colours written in (for files: no stylesheet there). @param {Element} from */
  function standalone(from) {
    const copy = /** @type {SVGElement} */ (from.cloneNode(true));
    const live = from.querySelectorAll('*');
    copy.querySelectorAll('*').forEach((n, i) => {
      if (!(n instanceof SVGElement)) return;
      const cs = getComputedStyle(live[i]);
      for (const p of ['stroke', 'fill', 'stroke-width', 'stroke-dasharray', 'font-size', 'font-family', 'font-weight']) { const v = cs.getPropertyValue(p); if (v) n.style.setProperty(p, v); }
    });
    copy.setAttribute('xmlns', NS);
    const bg = getComputedStyle(document.body).backgroundColor || '#ffffff';
    copy.insertBefore(svg('rect', { x: 0, y: 0, width: W, height: H, fill: bg }), copy.firstChild);
    return new XMLSerializer().serializeToString(copy);
  }

  return {
    el,
    /** @param {ChartData} d */
    set(d) { data = d; hidden.clear(); drawLegend(); draw(); },
    redraw: draw,
    /** @param {string} name */
    saveSvg(name) { if (svgEl) downloadBlob(name, standalone(svgEl), 'image/svg+xml'); },
    /** @param {string} name */
    async savePng(name) {
      if (!svgEl) return;
      const url = URL.createObjectURL(new Blob([standalone(svgEl)], { type: 'image/svg+xml' }));
      const img = new Image();
      await new Promise((res, rej) => { img.onload = res; img.onerror = () => rej(new Error('The browser could not draw the chart.')); img.src = url; });
      const c = document.createElement('canvas');
      c.width = W * 2; c.height = H * 2;
      const g = /** @type {CanvasRenderingContext2D} */ (c.getContext('2d'));
      g.scale(2, 2);
      g.drawImage(img, 0, 0);
      URL.revokeObjectURL(url);
      await /** @type {Promise<void>} */ (new Promise((res) => { c.toBlob((b) => { if (b) downloadBlob(name, b, 'image/png'); res(); }, 'image/png'); }));
    },
    /** @param {string} name */
    tools(name) {
      return h('div', { class: 'row ht-charttools' },
        button('PNG', () => this.savePng(`${name}.png`).catch(() => this.saveSvg(`${name}.svg`)), { kind: 'ghost sm', ico: 'download', title: 'Save the chart as a PNG image' }),
        button('SVG', () => this.saveSvg(`${name}.svg`), { kind: 'ghost sm', ico: 'download', title: 'Save the chart as an SVG drawing' }));
    },
  };
}
