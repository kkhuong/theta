// theta app: the About dialog (⋯ menu): the version and what the last update check found, the
// compatibility mode, the server (address, process, cores, uptime), its memory and the machine's,
// the live solves it keeps, the number of API operations, the theta folder.

import { getOperations, fs } from './api.js';
import { h, dialog, fmt } from './ui.js';
import { updateSentence, updateStatus } from './update.js';
import { wordmark } from './brand.js';

/** @param {number | null | undefined} b */
const gb = (b) => (b == null ? '–' : b >= 1e9 ? `${fmt.num(b / 1e9, 1)} GB` : `${fmt.num(b / 1e6, 0)} MB`);

/** @returns {Promise<import('#types/server').ServerStatus>} */
export async function serverInfo() {
  return fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json());
}

/** @param {number | null | undefined} seconds */
function since(seconds) {
  if (!seconds) return '';
  const d = Math.max(0, Date.now() / 1000 - seconds);
  if (d < 3600) return `${Math.round(d / 60)} min`;
  if (d < 86400) return `${fmt.num(d / 3600, 1)} h`;
  return `${fmt.num(d / 86400, 1)} days`;
}

export async function openAbout() {
  const [s, u, ops, info] = await Promise.all([serverInfo().catch(() => null), updateStatus(), getOperations().catch(() => null), fs.info().catch(() => null)]);
  const count = ops?.length;
  const rows = [
    ['Version', `${s?.release != null ? `release ${s.release}` : 'unknown'}${s?.version ? ` (${s.version})` : ''}`],
    ['Updates', u ? updateSentence(u) : 'unknown'],
    ['Compatibility', s?.compat === 'hrc' ? 'HRC mode: HRC\'s own bugs are reproduced (theta-website http --compat hrc)' : s?.compat === 'fixed' ? 'fixed: HRC\'s known bugs are fixed (the default)' : 'unknown'],
    ['Server', `${location.host}${s?.pid ? `, process ${s.pid}` : ''}${s?.cores ? `, ${s.cores} cores` : ''}${s?.started ? `, up ${since(s.started)}` : ''}`],
    ['Memory', s?.memory ? `${gb(s.memory.process)} used by theta-website, ${gb(s.memory.available)} free of ${gb(s.memory.total)}` : '–'],
    ['Live solves', s?.live ? `${s.live.count} of at most ${s.live.max_sessions} (${gb(s.live.bytes)} of ${gb(s.live.max_bytes)}); each kept ${Math.round((s.live.idle_seconds || 0) / 60)} min after its last use, a full tree written every ${Math.round((s.live.autosave_seconds || 0) / 60)} min` : '–'],
    ['Operations', count != null ? `${count} (the same over HTTP, MCP and theta call)` : '–'],
    ['theta folder', info?.workspace || '–'],
    ['Settings', 'kept in this browser'],
  ];
  return dialog({
    title: 'About theta',
    width: 560,
    body: [
      h('div', { class: 'brand about-brand' }, ...wordmark()),
      h('p', null, h('b', null, 'theta'), ': an open-source poker solver (AGPL-3.0). Preflop with ICM and FGS from a port of HoldemResources Calculator\'s engines, exact 2-way postflop solving, play and study tools. Every calculation runs in theta-website on this machine.'),
      h('dl', { class: 'kv sh-about' }, rows.map(([k, v]) => [h('dt', null, k), h('dd', null, v)])),
      h('p', { class: 'small muted' }, 'Not a product of, and not endorsed by, the makers of HoldemResources Calculator, PioSOLVER or GTO Wizard.'),
    ],
  });
}
