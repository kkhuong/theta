// theta app: the product brand (docs/design/brand/README.md). The one switch: BRAND below selects the name the app shows
// (the top bar's wordmark and its aria-label, About). Program names, the window title and <title> stay "theta".
// After changing it run docs/design/brand/tools/switch.sh (no argument) so tauri.conf.json's file types follow;
// `switch.sh poker` / `switch.sh solver` edits this line and syncs in one step.

import { h } from './ui.js';

export const BRAND = 'solver';

/** Each brand: the full name, and the word after "Theta" (regular weight in the one-line wordmark). */
export const BRANDS = {
  solver: { name: 'Theta Solver', sub: 'Solver' },
  poker: { name: 'Theta Poker', sub: 'Poker' },
};

export const brand = BRANDS[BRAND];

const SVG = 'http://www.w3.org/2000/svg';

/** The bird (docs/design/brand/tools/make_brand.py): a θ for a body, a beak and a forked tail. The same for every brand. @param {string} cls */
export function bird(cls) {
  const s = document.createElementNS(SVG, 'svg');
  s.setAttribute('viewBox', '1.8 9.3 35.4 27.9');
  s.setAttribute('class', cls);
  s.setAttribute('aria-hidden', 'true');
  for (const [tag, attrs] of [
    ['path', { d: 'M26.4 13.4 L36.6 14.4 L28.5 16.6 Z', fill: '#00175A' }],
    ['path', { d: 'M9.5 26.4 L2.4 30.4 L7.2 31.6 L5.4 36.6 L13 30.9 Z', fill: '#00175A' }],
    ['ellipse', { cx: 19, cy: 21.5, rx: 10.5, ry: 11.5, fill: '#006FCF' }],
    ['rect', { x: 8.5, y: 20.2, width: 21, height: 2.6, fill: '#FFFFFF' }],
    ['circle', { cx: 24.2, cy: 15.4, r: 1.4, fill: '#FFFFFF' }],
  ]) {
    const e = document.createElementNS(SVG, String(tag));
    for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
    s.append(e);
  }
  return s;
}

/** The one-line wordmark (docs/design/brand/theta-<brand>-one-line.svg): the bird, "Theta" bold, the brand's word regular. */
export function wordmark() {
  return [bird('brand-mark'), h('span', { class: 'brand-name' }, 'Theta', h('span', { class: 'brand-sub' }, ` ${brand.sub}`))];
}
