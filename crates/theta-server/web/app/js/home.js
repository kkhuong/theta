// theta app: the Sims home (the redesign's Home board): start a spot (Tournament spot, Postflop spot, Cash game,
// Open a file), Continue (the last spots and the recent files: the desktop app's Open Recent list, with the
// autosaves of the Sims folder, or this browser's), and the tournaments set up in the Quick MTT form.

import { h, clear, store } from './ui.js';
import { recent } from './files.js';
import { fs } from './api.js';
import * as desktop from './desktop.js';
import { tournaments, tournamentLine, forgetTournament, startPreflop, when } from './simsstore.js';

const KIND_LABEL = { preflop: 'Preflop', postflop: 'Postflop', report: 'Report', setup: 'Setup' };
const MOD = () => (/Mac/.test(navigator.platform) ? '⌘O' : 'Ctrl+O');

export function homePage() {
  const start = (title, text, run, extra = {}) => {
    const a = h('a', { class: 'sh-start', href: extra.href || '#/', ...extra.attrs }, h('span', { class: 'sh-start-t' }, title), h('span', { class: 'sh-start-d' }, text));
    a.addEventListener('click', (e) => { if (run) { e.preventDefault(); run(); } });
    return a;
  };
  const openFile = () => {
    if (desktop.isDesktop()) window.dispatchEvent(new CustomEvent('theta-desktop', { detail: { type: 'menu', id: 'open' } }));
    else location.hash = '#/files';
  };
  const starts = h('section', { class: 'sh-starts', 'aria-label': 'Start a spot' },
    start('Tournament spot', 'ICM over the field: payouts, players left, stacks', () => startPreflop('quick', store.get('preflop.qForm', null)), { attrs: { title: 'The Quick MTT form (P)' } }),
    start('Postflop spot', 'Positions, stacks, board and sizes', null, { href: '#/postflop', attrs: { title: 'Postflop (F)' } }),
    start('Cash game', 'Rake, straddles, live presets', () => startPreflop('cash')),
    start('Open a file', desktop.isDesktop() ? `theta, HRC, PioSOLVER · ${MOD()} or drop a file` : 'theta, HRC, PioSOLVER files in the theta folder', openFile, { attrs: { title: desktop.isDesktop() ? `Open… (${MOD()})` : 'Files in the theta folder (D)' } }));

  // ---------- Continue: the last spots, then the recent files ----------
  const contList = h('div', { class: 'sh-rows' });
  const row = ({ title, sub, right, href = '#/', onOpen, onRemove, tip }) => {
    const a = h('a', { class: 'sh-row', href, title: tip || null },
      h('span', { class: 'sh-row-main' }, h('span', { class: 'sh-row-t' }, title), sub ? h('span', { class: 'sh-row-s' }, sub) : null),
      right ? h('span', { class: 'sh-row-r' }, right) : null);
    if (onOpen) a.addEventListener('click', onOpen);
    if (!onRemove) return a;
    const x = h('button', { type: 'button', class: 'sh-row-x', title: 'Remove from the list (the file stays)', 'aria-label': `Remove ${title} from the list` }, '×');
    x.addEventListener('click', (e) => { e.preventDefault(); onRemove(); });
    return h('div', { class: 'sh-row-wrap' }, a, x);
  };
  async function drawContinue() {
    const rows = [];
    const last = store.get('preflop.lastSpot', null);
    if (last?.name || last?.summary) {
      rows.push(row({ title: last.name || 'Last preflop spot', sub: last.summary || '', right: last.at ? `Last spot · ${when(last.at)}` : 'Last spot', href: '#/preflop' }));
    }
    const pf = store.get('postflop.form', null);
    if (pf?.board) {
      rows.push(row({ title: `Postflop · ${pf.board}`, sub: [`pot ${pf.pot}bb`, `${pf.stack}bb behind`, pf.model === 'icm' ? 'ICM' : 'cEV'].join(' · '), right: 'Last spot', href: '#/postflop' }));
    }
    let files = [];
    try { files = (await recent.shown()).filter((e) => e.kind !== 'multiway'); } catch { files = []; }
    for (const e of files.slice(0, 8)) {
      const name = e.path.split(/[\\/]/).pop();
      const page = e.kind === 'postflop' || e.kind === 'report' ? 'postflop' : 'preflop';
      const setup = /setup|json/i.test(e.format || '') || /\.json$/i.test(name);
      rows.push(row({
        title: name.replace(/\.(theta|hrcz|hrcv|cfr|json)$/i, ''),
        sub: [KIND_LABEL[e.kind] || KIND_LABEL[page], e.format].filter(Boolean).join(' · '),
        right: e.at ? `${setup ? 'Setup' : 'Saved'} · ${when(e.at)}` : '',
        href: `#/${page}`, tip: e.path,
        onOpen: () => store.set('app.pendingOpen', { path: e.path, kind: page, as: e.kind || page }),
        onRemove: () => recent.remove(e.path).then(drawContinue),
      }));
    }
    clear(contList, rows.length ? rows : h('p', { class: 'sh-empty' }, 'Your sims and saved files appear here.'));
  }
  drawContinue();
  const continueEl = h('section', { class: 'sh-panel sh-continue', 'aria-label': 'Continue' },
    h('div', { class: 'sh-panel-h' }, h('h2', null, 'Continue'),
      desktop.isDesktop() ? h('button', { type: 'button', class: 'sh-link', title: 'Every finished solve is saved there', onclick: () => desktop.showSimsFolder().catch(() => {}) }, 'Sims folder') : null),
    contList);

  // ---------- Tournaments: the Quick MTT forms solved ----------
  const tourList = h('div', { class: 'sh-rows' });
  function drawTournaments() {
    const list = tournaments();
    clear(tourList, list.length ? list.map((t) => row({
      title: t.name || `${tournamentLine(t).split(' · ')[0]} tournament`,
      sub: tournamentLine(t),
      onOpen: (e) => { e.preventDefault(); startPreflop('quick', t.form); },
      onRemove: () => { forgetTournament(t.key); drawTournaments(); },
      tip: `Open in the tournament form: ${t.stages.map((n) => `${n} left`).join(', ')}`,
    })) : h('p', { class: 'sh-empty' }, 'Tournaments you solve appear here.'));
  }
  drawTournaments();
  const addBtn = h('button', { type: 'button', class: 'sh-link', title: 'A new tournament in the Quick MTT form' }, 'Add');
  addBtn.addEventListener('click', () => startPreflop('quick'));
  const tourEl = h('section', { class: 'sh-panel sh-tours', 'aria-label': 'Tournaments' },
    h('div', { class: 'sh-panel-h' }, h('h2', null, 'Tournaments'), addBtn), tourList);

  const about = h('p', { class: 'sh-home-about' });
  (async () => {
    try {
      const [s, info] = await Promise.all([fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json()), fs.info()]);
      about.append(`theta ${s.release != null ? `release ${s.release}` : s.version || ''} · theta folder `, h('span', { class: 'mono' }, info.workspace), ' · ', h('a', { href: '#/help' }, 'Help'));
    } catch { /* an older server */ }
  })();

  const el = h('div', { class: 'page sh-page' }, h('div', { class: 'sh-wrap' },
    h('h1', null, 'Sims'),
    starts,
    h('div', { class: 'sh-cols' }, continueEl, tourEl),
    about));
  // File > Clear Menu in the desktop app empties the list here too.
  window.addEventListener('theta-recent', drawContinue);
  return { el, dispose: () => window.removeEventListener('theta-recent', drawContinue) };
}
