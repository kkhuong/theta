// theta app: the fill of a grid cell whose hand has no strategy: diagonal lines, no action's colour. (The Sims screen's grid is HTML:
// .sm-unsolved in app.css.)

/** Hatches the square at x, y on a canvas context.
 *  @param {CanvasRenderingContext2D} g @param {number} x @param {number} y @param {number} side @param {string} color */
export function hatch(g, x, y, side, color, step = 6) {
  g.save();
  g.beginPath();
  g.rect(x, y, side, side);
  g.clip();
  g.strokeStyle = color;
  g.lineWidth = 1.5;
  g.beginPath();
  for (let d = step / 2; d < 2 * side; d += step) { g.moveTo(x + d, y); g.lineTo(x + d - side, y + side); }
  g.stroke();
  g.restore();
}
