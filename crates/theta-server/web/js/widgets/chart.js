// A line chart drawn as SVG: the Quick Graph and the node plots.
//
//   const chart = createChart({ label: 'Quick Graph', height: 300 });
//   chart.setData({
//     xLabel, yLabel, y2Label,                    // axis titles
//     xRange: [min, max], yRange: [min, max],     // optional; otherwise from the points
//     xFormat: (v) => text, yFormat, y2Format,
//     zeroLine: true,
//     series: [{ id, name, color: 'var(--series-1)', points: [[x, y], ..], axis: 'left' | 'right',
//                dashed, dots, labels: ['AA', ..] }],     // labels: one per point, for the readout
//   });
//   chart.el, chart.redraw(), chart.resetZoom(), chart.savePng(name), chart.setHidden(id, bool)
//
// Pointer: a crosshair with the nearest point of every series; drag a rectangle to zoom, double
// click to reset; a click pins marker A, Shift+click marker B (the readout then has both and
// their distance); the context menu has Save as PNG, Reset zoom and Clear markers.
// Keyboard (the chart takes one tab stop): Left/Right move the crosshair along the points,
// + and - zoom, 0 resets, M sets marker A, N marker B, Escape clears the markers.

import { h, clear, svg } from '../dom.js';
import { resolveColor, saveBlob } from './gridcanvas.js';
import { popupMenu } from './menu.js';
import { registerKeys } from '../commands.js';

// The keys handled below, for Help > Keyboard Shortcuts.
registerKeys('Charts (Quick Graph, node plots), with the focus on the chart', [['← →', 'move the crosshair along the first series'], ['+ / -', 'zoom in / out'], ['0', 'reset the zoom'], ['M / N', 'set the first / second marker at the crosshair'], ['Esc', 'clear the markers'], ['Drag', 'zoom into a rectangle; double click resets'], ['Click / Shift+click', 'first / second marker']], 60);

function niceTicks(min, max, count = 6) {
  if (!(max > min)) return [min];
  const raw = (max - min) / count;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * power).find((s) => s >= raw) || raw;
  const ticks = [];
  for (let v = Math.ceil(min / step - 1e-9) * step; v <= max + step * 1e-9; v += step) ticks.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return ticks;
}

const trim = (v) => {
  const a = Math.abs(v);
  const text = a >= 100 ? v.toFixed(0) : a >= 10 ? v.toFixed(1) : a >= 1 ? v.toFixed(2) : v.toFixed(3);
  return text.includes('.') ? text.replace(/0+$/, '').replace(/\.$/, '') : text;
};

export function createChart({ label = 'Chart', height = 320 } = {}) {
  const plot = h('div', { class: 'chart-plot', tabIndex: 0, role: 'img', 'aria-label': label });
  const legend = h('div', { class: 'chart-legend', role: 'group', 'aria-label': 'Displayed series' });
  const readout = h('div', { class: 'chart-readout', role: 'status' });
  const el = h('div', { class: 'linechart' }, legend, plot, readout);
  let data = { series: [] };
  let zoom = null; // { x: [a, b], y: [a, b] } in data coordinates of the left axis
  const hidden = new Set();
  let geometry = null;
  let cursor = null; // { x (data), index } of the crosshair
  const markers = [null, null];
  let width = 640;

  const visible = () => data.series.filter((s) => !hidden.has(s.id ?? s.name) && s.points?.length);

  function extent(series, pick) {
    let lo = Infinity;
    let hi = -Infinity;
    for (const s of series) for (const p of s.points) {
      const v = pick(p);
      if (v == null || !Number.isFinite(v)) continue;
      if (v < lo) lo = v;
      if (v > hi) hi = v;
    }
    if (lo === Infinity) return [0, 1];
    if (lo === hi) return [lo - 1, hi + 1];
    const pad = (hi - lo) * 0.05;
    return [lo - pad, hi + pad];
  }

  function draw() {
    const shown = visible();
    const left = shown.filter((s) => s.axis !== 'right');
    const right = shown.filter((s) => s.axis === 'right');
    const xr = zoom?.x || data.xRange || extent(shown, (p) => p[0]);
    const yr = zoom?.y || data.yRange || extent(left.length ? left : shown, (p) => p[1]);
    const y2r = right.length ? data.y2Range || extent(right, (p) => p[1]) : null;
    const m = { left: 62, right: y2r ? 58 : 16, top: 12, bottom: 42 };
    const w = Math.max(240, width);
    const iw = w - m.left - m.right;
    const ih = height - m.top - m.bottom;
    const sx = (x) => m.left + ((x - xr[0]) / (xr[1] - xr[0])) * iw;
    const sy = (y) => m.top + ih - ((y - yr[0]) / (yr[1] - yr[0])) * ih;
    const sy2 = y2r ? (y) => m.top + ih - ((y - y2r[0]) / (y2r[1] - y2r[0])) * ih : null;
    geometry = { m, w, iw, ih, xr, yr, y2r, sx, sy, sy2, ix: (px) => xr[0] + ((px - m.left) / iw) * (xr[1] - xr[0]), iy: (py) => yr[0] + ((m.top + ih - py) / ih) * (yr[1] - yr[0]) };

    const c = { text: resolveColor('var(--text)'), text2: resolveColor('var(--text-2)'), line: resolveColor('var(--line)'), strong: resolveColor('var(--line-strong)'), surface: resolveColor('var(--surface)'), focus: resolveColor('var(--focus)') };
    const fx = data.xFormat || trim;
    const fy = data.yFormat || trim;
    const fy2 = data.y2Format || trim;
    // Presentation attributes, not a style attribute: the page's content security policy has no inline styles.
    const root = svg('svg', { xmlns: 'http://www.w3.org/2000/svg', width: w, height, viewBox: `0 0 ${w} ${height}`, 'font-family': 'system-ui, -apple-system, "Segoe UI", sans-serif', 'font-size': 11.5 });
    root.append(svg('rect', { x: 0, y: 0, width: w, height, fill: c.surface }));
    const clipId = `clip-${Math.random().toString(36).slice(2)}`;
    root.append(svg('defs', null, svg('clipPath', { id: clipId }, svg('rect', { x: m.left, y: m.top, width: iw, height: ih }))));
    for (const t of niceTicks(xr[0], xr[1], Math.max(3, Math.floor(iw / 90)))) {
      const x = sx(t);
      root.append(svg('line', { x1: x, x2: x, y1: m.top, y2: m.top + ih, stroke: c.line }),
        svg('text', { x, y: m.top + ih + 16, 'text-anchor': 'middle', fill: c.text2 }, fx(t)));
    }
    for (const t of niceTicks(yr[0], yr[1], Math.max(3, Math.floor(ih / 44)))) {
      const y = sy(t);
      root.append(svg('line', { x1: m.left, x2: m.left + iw, y1: y, y2: y, stroke: c.line }),
        svg('text', { x: m.left - 8, y: y + 4, 'text-anchor': 'end', fill: c.text2 }, fy(t)));
    }
    if (y2r) for (const t of niceTicks(y2r[0], y2r[1], Math.max(3, Math.floor(ih / 44)))) {
      root.append(svg('text', { x: m.left + iw + 8, y: sy2(t) + 4, 'text-anchor': 'start', fill: c.text2 }, fy2(t)));
    }
    root.append(svg('rect', { x: m.left, y: m.top, width: iw, height: ih, fill: 'none', stroke: c.strong }));
    if (data.zeroLine && yr[0] < 0 && yr[1] > 0) root.append(svg('line', { x1: m.left, x2: m.left + iw, y1: sy(0), y2: sy(0), stroke: c.text2, 'stroke-width': 1.2 }));
    if (data.xLabel) root.append(svg('text', { x: m.left + iw / 2, y: height - 8, 'text-anchor': 'middle', fill: c.text }, data.xLabel));
    if (data.yLabel) root.append(svg('text', { x: 14, y: m.top + ih / 2, 'text-anchor': 'middle', fill: c.text, transform: `rotate(-90 14 ${m.top + ih / 2})` }, data.yLabel));
    if (y2r && data.y2Label) root.append(svg('text', { x: w - 10, y: m.top + ih / 2, 'text-anchor': 'middle', fill: c.text, transform: `rotate(90 ${w - 10} ${m.top + ih / 2})` }, data.y2Label));

    const lines = svg('g', { 'clip-path': `url(#${clipId})` });
    for (const s of shown) {
      const yOf = s.axis === 'right' ? sy2 : sy;
      const color = resolveColor(s.color);
      let d = '';
      let pen = false;
      for (const p of s.points) {
        if (p[1] == null || !Number.isFinite(p[1])) { pen = false; continue; }
        d += `${pen ? 'L' : 'M'}${sx(p[0]).toFixed(1)} ${yOf(p[1]).toFixed(1)}`;
        pen = true;
      }
      lines.append(svg('path', { d, fill: 'none', stroke: color, 'stroke-width': 2, 'stroke-linejoin': 'round', 'stroke-dasharray': s.dashed ? '6 4' : null }));
      if (s.dots) for (const p of s.points) if (p[1] != null && Number.isFinite(p[1])) lines.append(svg('circle', { cx: sx(p[0]), cy: yOf(p[1]), r: 2.2, fill: color }));
    }
    root.append(lines);

    // markers and the crosshair
    const overlay = svg('g', { 'clip-path': `url(#${clipId})` });
    markers.forEach((marker, i) => {
      if (!marker) return;
      const color = resolveColor(i === 0 ? 'var(--series-2)' : 'var(--series-7)');
      overlay.append(svg('line', { x1: sx(marker.x), x2: sx(marker.x), y1: m.top, y2: m.top + ih, stroke: color, 'stroke-dasharray': '4 3' }),
        svg('line', { x1: m.left, x2: m.left + iw, y1: sy(marker.y), y2: sy(marker.y), stroke: color, 'stroke-dasharray': '4 3' }),
        svg('text', { x: sx(marker.x) + 4, y: m.top + 12, fill: color, 'font-weight': 600 }, i === 0 ? 'A' : 'B'));
    });
    if (cursor) {
      overlay.append(svg('line', { x1: sx(cursor.x), x2: sx(cursor.x), y1: m.top, y2: m.top + ih, stroke: c.focus }));
      if (cursor.y != null) overlay.append(svg('line', { x1: m.left, x2: m.left + iw, y1: sy(cursor.y), y2: sy(cursor.y), stroke: c.focus, 'stroke-opacity': 0.5 }));
      for (const near of nearest(cursor.x)) {
        const yOf = near.series.axis === 'right' ? sy2 : sy;
        overlay.append(svg('circle', { cx: sx(near.point[0]), cy: yOf(near.point[1]), r: 4, fill: resolveColor(near.series.color), stroke: c.surface, 'stroke-width': 1.5 }));
      }
    }
    if (drag) {
      const x = Math.min(drag.x0, drag.x1);
      const y = Math.min(drag.y0, drag.y1);
      overlay.append(svg('rect', { x, y, width: Math.abs(drag.x1 - drag.x0), height: Math.abs(drag.y1 - drag.y0), fill: c.focus, 'fill-opacity': 0.15, stroke: c.focus }));
    }
    root.append(overlay);
    clear(plot).append(root);
    drawReadout();
  }

  /** For every visible series the point nearest to x: [{ series, point, index }]. */
  function nearest(x) {
    const out = [];
    for (const s of visible()) {
      let best = -1;
      let distance = Infinity;
      s.points.forEach((p, i) => {
        if (p[1] == null || !Number.isFinite(p[1])) return;
        const d = Math.abs(p[0] - x);
        if (d < distance) { distance = d; best = i; }
      });
      if (best >= 0) out.push({ series: s, point: s.points[best], index: best });
    }
    return out;
  }

  function drawReadout() {
    clear(readout);
    const fx = data.xFormat || trim;
    const parts = [];
    if (cursor) {
      const near = nearest(cursor.x);
      if (near.length) {
        parts.push(h('span', null, h('strong', null, `${data.xLabel || 'x'} ${fx(near[0].point[0])}`)));
        for (const n of near) {
          const f = n.series.axis === 'right' ? data.y2Format || trim : data.yFormat || trim;
          const swatch = h('span', { class: 'swatch' });
          swatch.style.background = n.series.color;
          parts.push(h('span', null, swatch, `${n.series.name}${n.series.labels?.[n.index] ? ` (${n.series.labels[n.index]})` : ''}: ${f(n.point[1])}`));
        }
      }
    }
    const fy = data.yFormat || trim;
    markers.forEach((marker, i) => { if (marker) parts.push(h('span', null, `${i === 0 ? 'A' : 'B'}: ${fx(marker.x)} / ${fy(marker.y)}`)); });
    if (markers[0] && markers[1]) parts.push(h('span', null, `B − A: ${fx(markers[1].x - markers[0].x)} / ${fy(markers[1].y - markers[0].y)}`));
    if (!parts.length) parts.push(h('span', { class: 'hint' }, visible().length ? 'Move over the chart for values; drag to zoom, double click to reset; click sets marker A, Shift+click marker B.' : 'No series to show.'));
    readout.append(...parts);
  }

  function drawLegend() {
    clear(legend);
    for (const s of data.series) {
      const id = s.id ?? s.name;
      const box = h('input', { type: 'checkbox', checked: !hidden.has(id) });
      box.addEventListener('change', () => {
        if (box.checked) hidden.delete(id);
        else hidden.add(id);
        draw();
      });
      const swatch = h('span', { class: 'swatch' });
      swatch.style.background = s.color;
      legend.append(h('label', { class: 'chart-key' }, box, swatch, s.name));
    }
  }

  // ---- pointer ----

  let drag = null;
  const local = (e) => {
    const r = plot.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const inside = (p) => geometry && p.x >= geometry.m.left && p.x <= geometry.m.left + geometry.iw && p.y >= geometry.m.top && p.y <= geometry.m.top + geometry.ih;

  plot.addEventListener('pointermove', (e) => {
    if (!geometry) return;
    const p = local(e);
    if (drag) {
      drag.x1 = Math.max(geometry.m.left, Math.min(geometry.m.left + geometry.iw, p.x));
      drag.y1 = Math.max(geometry.m.top, Math.min(geometry.m.top + geometry.ih, p.y));
    }
    cursor = inside(p) ? { x: geometry.ix(p.x), y: geometry.iy(p.y) } : drag ? cursor : null;
    draw();
  });
  plot.addEventListener('pointerleave', () => {
    if (drag) return;
    cursor = null;
    draw();
  });
  plot.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || !geometry) return;
    const p = local(e);
    if (!inside(p)) return;
    drag = { x0: p.x, y0: p.y, x1: p.x, y1: p.y, shift: e.shiftKey };
    plot.setPointerCapture(e.pointerId);
  });
  plot.addEventListener('pointerup', (e) => {
    if (!drag || !geometry) return;
    const d = drag;
    drag = null;
    try { plot.releasePointerCapture(e.pointerId); } catch { /* not captured */ }
    if (Math.abs(d.x1 - d.x0) > 8 && Math.abs(d.y1 - d.y0) > 8) {
      const xs = [geometry.ix(Math.min(d.x0, d.x1)), geometry.ix(Math.max(d.x0, d.x1))];
      const ys = [geometry.iy(Math.max(d.y0, d.y1)), geometry.iy(Math.min(d.y0, d.y1))];
      zoom = { x: xs, y: ys };
    } else {
      markers[d.shift ? 1 : 0] = { x: geometry.ix(d.x0), y: geometry.iy(d.y0) };
    }
    draw();
  });
  plot.addEventListener('dblclick', () => { resetZoom(); });
  plot.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    popupMenu([
      { label: 'Save as PNG...', onSelect: () => savePng() },
      { label: 'Reset zoom', disabled: !zoom, onSelect: resetZoom },
      { label: 'Clear markers', disabled: !markers[0] && !markers[1], onSelect: clearMarkers },
    ], { x: e.clientX, y: e.clientY, label: 'Chart' });
  });

  plot.addEventListener('keydown', (e) => {
    if (!geometry) return;
    const first = visible()[0];
    const key = e.key;
    if ((key === 'ArrowLeft' || key === 'ArrowRight') && first) {
      const xs = first.points.filter((p) => p[1] != null).map((p) => p[0]);
      let at = cursor ? nearest(cursor.x)[0]?.index ?? 0 : key === 'ArrowRight' ? -1 : xs.length;
      at = Math.max(0, Math.min(first.points.length - 1, at + (key === 'ArrowRight' ? 1 : -1)));
      cursor = { x: first.points[at][0], y: first.points[at][1] };
    } else if (key === '+' || key === '=' || key === '-') {
      const f = key === '-' ? 1 / 0.7 : 0.7;
      const cx = cursor ? cursor.x : (geometry.xr[0] + geometry.xr[1]) / 2;
      const cy = (geometry.yr[0] + geometry.yr[1]) / 2;
      zoom = { x: [cx - (cx - geometry.xr[0]) * f, cx + (geometry.xr[1] - cx) * f], y: [cy - (cy - geometry.yr[0]) * f, cy + (geometry.yr[1] - cy) * f] };
    } else if (key === '0') {
      zoom = null;
    } else if ((key === 'm' || key === 'n') && cursor) {
      const near = nearest(cursor.x)[0];
      if (near) markers[key === 'm' ? 0 : 1] = { x: near.point[0], y: near.point[1] };
    } else if (key === 'Escape' && (markers[0] || markers[1])) {
      markers[0] = markers[1] = null;
      e.stopPropagation();
    } else {
      return;
    }
    e.preventDefault();
    draw();
  });
  plot.addEventListener('blur', () => { cursor = null; draw(); });

  function resetZoom() {
    zoom = null;
    draw();
  }
  function clearMarkers() {
    markers[0] = markers[1] = null;
    draw();
  }

  /** The chart as a PNG (without the crosshair), handed to the browser as a download. */
  async function savePng(name = `${label}.png`) {
    const keep = cursor;
    cursor = null;
    draw();
    const node = plot.querySelector('svg');
    const text = new XMLSerializer().serializeToString(node);
    cursor = keep;
    const image = new Image();
    const url = URL.createObjectURL(new Blob([text], { type: 'image/svg+xml;charset=utf-8' }));
    try {
      await new Promise((resolve, reject) => {
        image.onload = resolve;
        image.onerror = () => reject(new Error('The browser could not draw the chart.'));
        image.src = url;
      });
      const canvas = document.createElement('canvas');
      const scale = 2;
      canvas.width = node.width.baseVal.value * scale;
      canvas.height = node.height.baseVal.value * scale;
      const g = canvas.getContext('2d');
      g.scale(scale, scale);
      g.drawImage(image, 0, 0);
      const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
      if (!blob) throw new Error('The browser could not make the image.');
      saveBlob(blob, name.replace(/[\\/:*?"<>|]+/g, '_'), 'image/png');
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  const observer = new ResizeObserver(() => {
    const w = Math.floor(plot.clientWidth);
    if (w > 0 && w !== width) {
      width = w;
      draw();
    }
  });
  observer.observe(plot);

  return {
    el,
    setData(next) {
      const same = data.series.length === next.series.length && data.xLabel === next.xLabel;
      data = next;
      if (!same) {
        zoom = null;
        markers[0] = markers[1] = null;
      }
      drawLegend();
      if (plot.clientWidth > 0) width = Math.floor(plot.clientWidth);
      draw();
    },
    redraw: draw,
    resetZoom,
    clearMarkers,
    savePng,
    zoomed: () => !!zoom,
    setHidden(id, off) {
      if (off) hidden.add(id);
      else hidden.delete(id);
      drawLegend();
      draw();
    },
    dispose: () => observer.disconnect(),
  };
}
