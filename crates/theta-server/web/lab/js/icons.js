// Line icons of the Lab interface: 20 x 20, drawn with the current text colour.

const SVG = 'http://www.w3.org/2000/svg';

const PATHS = {
  home: 'M3.5 9.2 10 3.8l6.5 5.4V16a.8.8 0 0 1-.8.8H12v-4.6H8v4.6H4.3a.8.8 0 0 1-.8-.8z',
  spot: 'M10 2.8v2.4M10 14.8v2.4M2.8 10h2.4M14.8 10h2.4M10 15.2a5.2 5.2 0 1 0 0-10.4 5.2 5.2 0 0 0 0 10.4zM10 11.6a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2z',
  cash: 'M10 3.2c3.6 0 6.4 1.2 6.4 2.8S13.6 8.8 10 8.8 3.6 7.6 3.6 6 6.4 3.2 10 3.2zM3.6 6v4c0 1.6 2.8 2.8 6.4 2.8s6.4-1.2 6.4-2.8V6M3.6 10v4c0 1.6 2.8 2.8 6.4 2.8s6.4-1.2 6.4-2.8v-4',
  grid: 'M3.5 3.5h5.2v5.2H3.5zM11.3 3.5h5.2v5.2h-5.2zM3.5 11.3h5.2v5.2H3.5zM11.3 11.3h5.2v5.2h-5.2z',
  trophy: 'M6.4 3.6h7.2v4a3.6 3.6 0 0 1-7.2 0zM6.4 5H3.6v1.2a2.4 2.4 0 0 0 2.8 2.4M13.6 5h2.8v1.2a2.4 2.4 0 0 1-2.8 2.4M10 11.2v2.8M7.2 16.4h5.6M8 14h4v2.4H8z',
  review: 'M3.6 4.4h12.8v9.2H8.4l-3.2 2.8v-2.8H3.6zM6.8 8h6.4M6.8 10.8h4',
  ranges: 'M10 3.4 16.6 7 10 10.6 3.4 7zM3.4 10 10 13.6 16.6 10M3.4 13 10 16.6 16.6 13',
  folder: 'M3.2 5.6a1 1 0 0 1 1-1h3.6l1.6 1.8h6.4a1 1 0 0 1 1 1v7.4a1 1 0 0 1-1 1H4.2a1 1 0 0 1-1-1z',
  book: 'M4 4.4c2-.8 4-.8 6 .6 2-1.4 4-1.4 6-.6v11c-2-.8-4-.8-6 .6-2-1.4-4-1.4-6-.6zM10 5v11',
  swap: 'M4 7.2h11.2l-3-3M16 12.8H4.8l3 3',
  stop: 'M5.6 5.6h8.8v8.8H5.6z',
  copy: 'M7.2 7.2h8.4v8.4H7.2zM12.8 7.2V4.4H4.4v8.4h2.8',
  back: 'M11.6 5.2 6.8 10l4.8 4.8',
  restart: 'M4.4 10a5.6 5.6 0 1 0 1.7-4M4.4 3.6V6.4h2.8',
  save: 'M4.4 3.6h9l2.2 2.2v10.6H4.4zM7 3.6v3.6h5.2V3.6M6.8 16.4v-5h6.4v5',
  scale: 'M10 3.6v12.8M6 16.4h8M4.4 6h11.2M4.4 6l-2 5.2a2 2 0 0 0 4 0zM15.6 6l-2 5.2a2 2 0 0 0 4 0z',
  collapse: 'M4 3.6h12a.4.4 0 0 1 .4.4v12a.4.4 0 0 1-.4.4H4a.4.4 0 0 1-.4-.4V4a.4.4 0 0 1 .4-.4zM7.6 3.6v12.8M12.4 7.6 10.4 10l2 2.4',
  chevron: 'M8 5.2 12.8 10 8 14.8',
  check: 'M4.4 10.4 8 14l7.6-8',
};

/** An icon element: icon('home'). */
export function icon(name, size = 18) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('width', size);
  svg.setAttribute('height', size);
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('class', 'ico');
  const path = document.createElementNS(SVG, 'path');
  path.setAttribute('d', PATHS[name] || '');
  path.setAttribute('fill', 'none');
  path.setAttribute('stroke', 'currentColor');
  path.setAttribute('stroke-width', '1.5');
  path.setAttribute('stroke-linecap', 'round');
  path.setAttribute('stroke-linejoin', 'round');
  svg.append(path);
  return svg;
}
