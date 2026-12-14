// Updates of the program (README.md, "Updates"): a banner at the bottom of the page (a line above
// the status line) when a
// newer version was released, "Update now" (the server pulls it, builds it and restarts
// itself; the page waits for the new server and reloads), and Help > Check for Updates.
//
// The page itself asks nobody but its own server: the server reads the public version file
// (GET api/update says what it last found and never waits for the network).

import { update } from './api.js';
import { registerCommand } from './commands.js';
import { clear, h } from './dom.js';
import { hands } from './state.js';
import { confirmDialog, openModal } from './widgets/modal.js';

/** How often the server is asked what it knows, and how often while an update runs. */
const ASK_EVERY_MS = 60_000;
const ASK_WHILE_UPDATING_MS = 1000;

let banner;
let status = null;
/** The server this page was loaded from: its start (`boot`) and the version it was built from. */
let loadedFrom = null;
/** An update was started from this page, or seen running: the page reloads when the server is back. */
let awaitingRestart = false;
/** The banner the user closed; it comes back when there is something else to say. */
let hidden = null;
let timer = null;
let leaving = false;

const version = (n) => (n ? `version ${n}` : 'an unknown version');
const changes = (s) => (s.latest ? `version ${s.latest}${s.current ? ` (you have ${s.current})` : ''}` : `${s.behind} change${s.behind === 1 ? '' : 's'}`);

/** What the page calculates right now (a step applied to a hand or a session being repeated is not the user's). */
const runningHere = () => [...hands.values()].filter((hand) => hand.run && !hand.run.quiet && !hand.run.restoring);

/** What the banner shows: the state of the update, or what follows from this page's own knowledge. */
function view(s) {
  if (!s) return null;
  if (['updating', 'restarting', 'updated', 'failed', 'available', 'blocked', 'unsupported'].includes(s.state)) {
    return s.state === 'unsupported' && !s.behind ? null : s.state;
  }
  // Pulled but not built: by hand, or by an update whose build failed before a restart of the old program.
  if (s.rebuild) return 'rebuild';
  // The server was restarted with another version than the one this page came from.
  if (loadedFrom && s.built && loadedFrom.built && s.built !== loadedFrom.built) return 'reload';
  return null;
}

function draw() {
  const s = status;
  const kind = view(s);
  const key = kind ? `${kind}:${s.latest ?? ''}:${s.current ?? ''}` : null;
  const busy = kind === 'updating' || kind === 'restarting';
  if (!kind || (hidden === key && !busy)) {
    banner.hidden = true;
    return;
  }
  const button = (label, onclick, primary = true) => h('button', { type: 'button', class: primary ? 'primary' : '', onclick }, label);
  const title = s.title ? h('span', { class: 'update-title' }, ` · ${s.title}`) : null;
  const note = (text) => h('span', { class: 'update-note' }, text);
  let parts;
  switch (kind) {
    case 'available':
      if (s.manual) {
        parts = [h('span', { class: 'update-text' }, h('strong', null, 'Update available'), ` · ${changes(s)}`, title, manualNote(s))];
        break;
      }
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'Update available'), ` · ${changes(s)}`, title,
        note(s.restarts ? 'Updating restarts the program: calculations in progress are stopped.' : 'Updating builds the new version; the program must then be restarted.')),
      button('Update now', () => startUpdate())];
      break;
    case 'rebuild':
      if (s.manual) {
        parts = [h('span', { class: 'update-text' }, h('strong', null, `This copy's files are ${version(s.current)}`), ` · the program running is ${version(s.built)}`, manualNote(s))];
        break;
      }
      // Whether it is built already (pie update apply, cargo build by hand) cannot be told from here; building again is quick then.
      parts = [h('span', { class: 'update-text' }, h('strong', null, `This copy's files are ${version(s.current)}`), ` · the program running is ${version(s.built)}`,
        note(`It was updated without a restart, or its build failed. Building takes a few minutes, or a moment if it is built${s.restarts ? '; the program then restarts, and calculations in progress are stopped' : ''}.`)),
      button(s.restarts ? 'Build and restart' : 'Build', () => startUpdate())];
      break;
    case 'updating':
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'Updating pie-rs'), ` · ${s.step || '…'}`)];
      break;
    case 'restarting':
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'Updated'), ' · restarting…')];
      break;
    case 'updated':
      parts = [h('span', { class: 'update-text' }, h('strong', null, `Updated to ${version(s.current)}`),
        ' · stop the program and start it again to use it', note(`The program running is still ${version(s.built)}.`))];
      break;
    case 'reload':
      parts = [h('span', { class: 'update-text' }, h('strong', null, `pie-rs is now ${version(s.built)}`), ' · this page is from the version before'),
        button('Reload the page', () => reload())];
      break;
    case 'unsupported':
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'Update available'), ` · ${changes(s)}`, title,
        note(`It can't be installed from here: ${s.why}. Get the new version from its repository.`))];
      break;
    case 'blocked':
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'Update available'), ` · ${changes(s)}`, title,
        h('span', { class: 'update-note' }, `It can't be installed automatically: ${s.why}. Update this copy with `,
          h('code', null, 'git pull'), ', then ', h('code', null, 'cargo build --release'), '.'))];
      break;
    case 'failed':
      parts = [h('span', { class: 'update-text' }, h('strong', null, 'The update didn\'t work'), `: ${s.why}`, s.recover ? note(s.recover) : null),
        button('Try again', () => startUpdate())];
      break;
    default:
      parts = [];
  }
  clear(banner);
  banner.className = `update-banner ${kind}`;
  banner.append(...parts);
  if (!busy) banner.append(h('button', { type: 'button', class: 'quiet icon', 'aria-label': 'Hide', title: 'Hide', onclick: () => { hidden = key; draw(); } }, '×'));
  banner.hidden = false;
}

/** Where the program does not update itself (THETA_UPDATE_MANUAL=1): the steps by hand, in place of "Update now". */
function manualNote(s) {
  return h('span', { class: 'update-note' }, 'This copy doesn\'t update itself: close pie-rs, run ',
    h('code', null, 'git pull'), ' and ', h('code', null, 'cargo build --release'), ' in its folder, and start it again.');
}

/** The page is being reloaded for a new version: no question about leaving it (see help.js). */
export const leavingForUpdate = () => leaving;

/** Reloads the page without the browser's question: the hands come back from the session. */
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
    // The server is away: restarting after an update, or stopped. Nothing to show for the latter.
    if (awaitingRestart && status) {
      status = { ...status, state: 'restarting' };
      draw();
    }
  }
  if (awaitingRestart || ['updating', 'restarting'].includes(status?.state)) next = ASK_WHILE_UPDATING_MS;
  schedule(next);
}

function take(s) {
  loadedFrom ??= { boot: s.boot, built: s.built };
  if (s.state === 'updating' || s.state === 'restarting') awaitingRestart = true;
  if (awaitingRestart && s.boot !== loadedFrom.boot) {
    // The new program answers: this page is the old one's.
    status = { ...s, state: 'restarting' };
    draw();
    reload();
    return;
  }
  if (awaitingRestart && ['failed', 'updated', 'none', 'available', 'blocked', 'unsupported'].includes(s.state)) awaitingRestart = false;
  status = s;
  draw();
}

/** "Update now": asks first if the restart would stop something, then lets the server do it. */
async function startUpdate() {
  const here = runningHere();
  let force = false;
  if (status?.restarts && (here.length || status.running > 0)) {
    const count = Math.max(here.length, status.running || 0);
    const lines = [
      `${count === 1 ? 'A calculation is' : `${count} calculations are`} running${here.length ? ` (${here.map((hand) => hand.name).join(', ')})` : ''}. The update restarts the program, which stops ${count === 1 ? 'it' : 'them'}: what ${count === 1 ? 'it has' : 'they have'} not saved is lost.`,
      'Open hands are read again after the restart: a Monte Carlo hand from its working file, an enumerated hand by repeating its calculation.',
    ];
    if (!await confirmDialog(lines, { title: 'Update pie-rs', okLabel: 'Update and restart', danger: true })) return;
    force = true;
  }
  try {
    awaitingRestart = !!status?.restarts;
    take(await update.apply(force));
  } catch (e) {
    awaitingRestart = false;
    if (e.status === 409 && e.body?.running && !force) {
      // A calculation this page does not know of (another tab, another program).
      if (await confirmDialog([e.message], { title: 'Update pie-rs', okLabel: 'Update and restart', danger: true })) {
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
      hidden = null;
      draw();
    }
  }
  schedule(ASK_WHILE_UPDATING_MS);
}

/** One sentence on what a check found, for the dialog and for Help > About. */
export function updateSentence(s) {
  if (!s) return '';
  if (s.error) return `The check for updates didn't work: ${s.error}`;
  if (s.state === 'available' || s.state === 'blocked' || s.state === 'unsupported') return `Version ${s.latest} is available${s.title ? ` (${s.title})` : ''}; this copy is ${version(s.current)}.`;
  if (!s.checked) return 'Updates have not been checked for yet.';
  if (!s.published) return `No update information has been published yet. This copy is ${version(s.current)}.`;
  return `pie-rs is up to date: this copy is ${version(s.current)}, as is the version online.`;
}

async function checkNow() {
  const s = await update.check();
  hidden = null;
  take(s);
  const kind = view(s);
  const more = [];
  if (!s.error && s.state === 'blocked') more.push(`It can't be installed automatically: ${s.why}. Update this copy with git pull, then cargo build --release.`);
  if (!s.error && s.state === 'unsupported') more.push(`It can't be installed from here: ${s.why}.`);
  if (kind === 'rebuild') more.push(`This copy's files are ${version(s.current)}, but the program running is ${version(s.built)}: it was updated without a restart, or its build failed.`);
  if (kind === 'failed') more.push(`The last update didn't work: ${s.why}`);
  if (!s.error && s.manual && (s.state === 'available' || kind === 'rebuild')) more.push(s.instructions || 'This copy doesn\'t update itself: close pie-rs, run git pull and cargo build --release in its folder, and start it again.');
  const can = !s.error && !s.manual && (s.state === 'available' || kind === 'rebuild');
  const answer = await openModal({
    title: 'Check for Updates', width: 480,
    body: h('div', { class: 'update-result' },
      h('p', null, updateSentence(s)),
      more.map((line) => h('p', null, line)),
      can && s.restarts ? h('p', { class: 'hint' }, 'Updating restarts the program: calculations in progress are stopped.') : null,
      h('p', { class: 'hint' }, `The program running was built from ${version(s.built)}. The server asks by itself after it starts and every ten minutes.`)),
    buttons: can
      ? [{ label: 'Later', value: false }, { label: kind === 'rebuild' ? 'Build and restart' : 'Update now', primary: true, value: true }]
      : [{ label: 'Close', primary: true, value: false }],
  }).result;
  if (answer === true) await startUpdate();
}

/** What the server last found, for Help > About; null if it cannot be asked. */
export const updateStatus = () => update.status().catch(() => null);

export function installUpdates() {
  document.head.append(h('link', { rel: 'stylesheet', href: 'update.css' }));
  banner = h('div', { class: 'update-banner', role: 'status', 'aria-live': 'polite', hidden: true });
  // A line of the frame, above the status line: it takes its own room and covers nothing.
  const statusLine = document.querySelector('footer.statusbar');
  if (statusLine) statusLine.before(banner);
  else document.body.append(banner);
  registerCommand({
    id: 'help.checkUpdates', title: 'Check for Updates', menu: 'Help', group: 6, order: 5,
    description: 'Asks whether a newer version of pie-rs was released, and installs it',
    run: checkNow,
  });
  // Never in the way of the page's start: the first question waits a moment, the second comes
  // when the server has read the version file for the first time.
  schedule(1500);
  setTimeout(() => { if (!status?.checked) ask(); }, 12_000);
}
