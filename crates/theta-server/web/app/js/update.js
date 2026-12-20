// theta app: updates of the program (README "Updates"; crates/theta-server/src/update.rs). A quiet
// line under the top bar when a newer version was released (Update now: the server pulls, builds
// and restarts; the page waits for the new server and reloads), when this copy's files are newer
// than the program running (Build and restart), while an update runs, after it, or when it failed;
// and Check for updates in the ⋯ menu. The page asks nobody but its own server: GET /api/update
// says what the server last found and never waits for the network.
//
//   installUpdates(hostEl, { busy })  draws into hostEl; busy() says whether this page is solving
//   checkForUpdates()                 the dialog of the ⋯ menu
//   updateSentence(status)            one sentence on what a check found (About)
//   leavingForUpdate()                true while the page reloads for a new version

import { update } from './api.js';
import { h, clear, dialog, button } from './ui.js';

const ASK_EVERY_MS = 60_000;
const ASK_WHILE_UPDATING_MS = 1000;

let host = null;
let busyHere = () => false;
let status = null;
let loadedFrom = null;
let awaitingRestart = false;
let hiddenKey = null;
let timer = null;
let leaving = false;

const version = (n) => (n ? `version ${n}` : 'an unknown version');
const code = (t) => h('code', null, t);

export const leavingForUpdate = () => leaving;

/** What the line shows: the update's state, or what follows from this page's own knowledge. */
export function viewOf(s) {
  if (!s) return null;
  if (['updating', 'restarting', 'updated', 'failed', 'available', 'blocked', 'unsupported'].includes(s.state)) return s.state === 'unsupported' && !s.behind ? null : s.state;
  if (s.rebuild) return 'rebuild';
  if (loadedFrom && s.built && loadedFrom.built && s.built !== loadedFrom.built) return 'reload';
  return null;
}

/** The commands a copy that does not update itself needs; the whole instruction is the tooltip. */
const manualTip = (s) => s.instructions || 'This copy does not update itself: close theta, run git pull and cargo build --release in its folder, and start it again';
function manual() {
  return h('span', { class: 'up-note' }, ' · ', code('git pull'), ', then ', code('cargo build --release'));
}

function draw() {
  if (!host) return;
  const s = status;
  const kind = viewOf(s);
  const key = kind ? `${kind}:${s.latest ?? ''}:${s.current ?? ''}` : null;
  const running = kind === 'updating' || kind === 'restarting';
  if (!kind || (hiddenKey === key && !running)) { host.hidden = true; clear(host); return; }
  const strong = (t) => h('strong', null, t);
  // The line: a bold head, then short facts after "·"; a sentence that explains goes in a tooltip.
  const line = (head, rest, extra = null, tip = null) => {
    const el = h('span', { class: 'up-text' }, strong(head), rest ? ` · ${rest}` : '', extra);
    el.title = tip || el.textContent;
    return el;
  };
  const offer = [s.latest ? (s.current ? `you have ${s.current}` : '') : '', s.title || ''].filter(Boolean).join(' · ');
  const head = s.latest ? `Version ${s.latest}` : `${s.behind} change${s.behind === 1 ? '' : 's'}`;
  let parts = [];
  switch (kind) {
    case 'available':
      parts = s.manual
        ? [line(head, offer, manual(), manualTip(s))]
        : [line(head, offer), button('Update now', () => startUpdate(), { kind: 'sm primary', title: s.restarts ? 'Restarts theta; solves in progress stop' : 'Builds the new version; restart theta after' })];
      break;
    case 'rebuild':
      parts = s.manual
        ? [line(`Files are version ${s.current ?? '?'}`, `running ${s.built ?? '?'}`, manual(), manualTip(s))]
        : [line(`Files are version ${s.current ?? '?'}`, `running ${s.built ?? '?'}`, null, 'Updated without a restart, or its build failed'),
          button(s.restarts ? 'Build and restart' : 'Build', () => startUpdate(), { kind: 'sm primary', title: s.restarts ? 'Builds this copy and restarts theta; solves in progress stop' : 'Builds this copy; restart theta after' })];
      break;
    case 'updating':
      parts = [line('Updating theta', s.step || '…')];
      break;
    case 'restarting':
      parts = [line('Updated', 'restarting…')];
      break;
    case 'updated':
      parts = [line(`Updated to version ${s.current ?? '?'}`, 'restart theta to use it', null, `The program running is still ${version(s.built)}`)];
      break;
    case 'reload':
      parts = [line(`theta is now version ${s.built ?? '?'}`), button('Reload the page', () => reload(), { kind: 'sm primary', title: 'This page is from the version before' })];
      break;
    case 'unsupported':
      parts = [line(head, [offer, `can't install here: ${s.why}`].filter(Boolean).join(' · '), null, `It cannot be installed from here: ${s.why}. Get the new version from its repository`)];
      break;
    case 'blocked':
      parts = [line(head, [offer, s.why].filter(Boolean).join(' · '), manual(), `It cannot be installed automatically: ${s.why}. Update this copy with git pull, then cargo build --release`)];
      break;
    case 'failed':
      parts = [line('Update failed', s.why || ''), button('Try again', () => startUpdate(), { kind: 'sm', title: s.recover || null })];
      break;
    default:
  }
  clear(host, ...parts, running ? null : h('button', { type: 'button', class: 'btn ghost sm', 'aria-label': 'Hide this note', title: 'Hide', onclick: () => { hiddenKey = key; draw(); } }, 'Hide'));
  host.className = `up-line up-${kind}`;
  host.hidden = false;
}

function reload() {
  leaving = true;
  window.location.reload();
}

function schedule(ms) {
  clearTimeout(timer);
  timer = setTimeout(ask, ms);
}

async function ask() {
  let next = ASK_EVERY_MS;
  try {
    take(await update.status());
  } catch {
    // The server is away: restarting after an update, or stopped.
    if (awaitingRestart && status) { status = { ...status, state: 'restarting' }; draw(); }
  }
  if (awaitingRestart || ['updating', 'restarting'].includes(status?.state)) next = ASK_WHILE_UPDATING_MS;
  schedule(next);
}

function take(s) {
  loadedFrom ??= { boot: s.boot, built: s.built };
  if (s.state === 'updating' || s.state === 'restarting') awaitingRestart = true;
  if (awaitingRestart && s.boot !== loadedFrom.boot) {
    status = { ...s, state: 'restarting' };
    draw();
    reload();
    return;
  }
  if (awaitingRestart && ['failed', 'updated', 'none', 'available', 'blocked', 'unsupported'].includes(s.state)) awaitingRestart = false;
  status = s;
  draw();
}

async function confirmRestart(text) {
  return dialog({
    title: 'Update theta',
    body: [h('p', null, text), h('p', { class: 'small muted' }, 'A full tree comes back from its working file after the restart; a push/fold spot solves again in seconds.')],
    buttons: [['Cancel', null], ['Update and restart', true, 'danger']],
  });
}

/** "Update now": asks first if the restart would stop a solve, then lets the server do it. */
export async function startUpdate() {
  let force = false;
  if (status?.restarts && (busyHere() || status.running > 0)) {
    const n = Math.max(busyHere() ? 1 : 0, status.running || 0);
    if (!await confirmRestart(`${n === 1 ? 'A solve is' : `${n} solves are`} running. The update restarts the program, which stops ${n === 1 ? 'it' : 'them'}.`)) return;
    force = true;
  }
  try {
    awaitingRestart = !!status?.restarts;
    take(await update.apply(force));
  } catch (e) {
    awaitingRestart = false;
    if (e.status === 409 && e.body?.running && !force) {
      // A solve this page does not know of (another tab, another program).
      if (await confirmRestart(e.message)) {
        try {
          awaitingRestart = !!status?.restarts;
          take(await update.apply(true));
        } catch (again) {
          awaitingRestart = false;
          status = { ...(status || {}), state: 'failed', why: again.message, recover: null };
          draw();
        }
      }
    } else {
      status = { ...(status || {}), state: 'failed', why: e.message, recover: null };
      hiddenKey = null;
      draw();
    }
  }
  schedule(ASK_WHILE_UPDATING_MS);
}

/** One sentence on what a check found. */
export function updateSentence(s) {
  if (!s) return '';
  if (s.error) return `The check for updates did not work: ${s.error}`;
  if (s.state === 'available' || s.state === 'blocked' || s.state === 'unsupported') return `Version ${s.latest} is available${s.title ? ` (${s.title})` : ''}; this copy is ${version(s.current)}.`;
  if (!s.checked) return 'Updates have not been checked for yet.';
  if (!s.published) return `No update information has been published yet. This copy is ${version(s.current)}.`;
  return `theta is up to date: this copy is ${version(s.current)}, as is the version online.`;
}

/** The ⋯ menu's Check for updates: asks the version file now and says what it found. */
export async function checkForUpdates() {
  let s;
  try { s = await update.check(); } catch (e) { s = { error: e.message }; }
  if (!s.error) { hiddenKey = null; take(s); }
  const kind = viewOf(s);
  const more = [];
  if (!s.error && s.state === 'blocked') more.push(`It cannot be installed automatically: ${s.why}. Update this copy with git pull, then cargo build --release.`);
  if (!s.error && s.state === 'unsupported') more.push(`It cannot be installed from here: ${s.why}.`);
  if (kind === 'rebuild') more.push(`This copy's files are ${version(s.current)}, but the program running is ${version(s.built)}: it was updated without a restart, or its build failed.`);
  if (kind === 'failed') more.push(`The last update did not work: ${s.why}`);
  if (!s.error && s.manual && (s.state === 'available' || kind === 'rebuild')) more.push(s.instructions || 'This copy does not update itself: close theta, run git pull and cargo build --release in its folder, and start it again.');
  const can = !s.error && !s.manual && (s.state === 'available' || kind === 'rebuild');
  const answer = await dialog({
    title: 'Check for updates',
    width: 480,
    body: [
      h('p', { class: 'up-result' }, updateSentence(s)),
      more.map((line) => h('p', null, line)),
      can && s.restarts ? h('p', { class: 'small muted' }, 'Updating restarts the program: solves in progress stop.') : null,
      s.built ? h('p', { class: 'small muted' }, `The program running was built from ${version(s.built)}. The server asks by itself after it starts and every ten minutes.`) : null,
    ],
    buttons: can ? [['Later', null], [kind === 'rebuild' ? 'Build and restart' : 'Update now', true, 'primary']] : [['Close', null, 'primary']],
  });
  if (answer === true) await startUpdate();
  return s;
}

/** What the server last found (About); null when it cannot be asked. */
export const updateStatus = () => update.status().catch(() => null);

export function installUpdates(el, { busy } = {}) {
  host = el;
  if (busy) busyHere = busy;
  // Never in the way of the page's start: the first question waits a moment.
  schedule(1500);
  setTimeout(() => { if (!status?.checked) ask(); }, 12_000);
}
