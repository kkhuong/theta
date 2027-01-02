// The HTTP API of theta-website. Every calculation in the GUI goes through call()
// or, for the ones that take long, through jobs; files through fs.

import { make, GRACE } from './holders.js';
import { inView } from './answerunit.js';
import { ruleNow, withStopRule } from './stoprule.js';
import { OFFLINE, Problem, problemOf, written } from './problem.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** @import { FileStat, FolderInfo, JobStatus, Listing, LiveResult, LiveStatus, Operation, OperationInfo, Question, UpdateStatus, Work, WrittenFile } from '#types/server' */

/** A refused call: a Problem (what is wrong, what to do, the field, the technical text) with the HTTP status. */
export class ApiError extends Problem {}
const offline = () => new ApiError(OFFLINE.plain, { fix: OFFLINE.fix, code: 'offline', status: 0 });
/** @type {(body: unknown, status: number) => ApiError} */
const refused = (body, status) => { const p = problemOf(body, { status }); return new ApiError(p.plain, p); };

// The server's root, from where this module is served (/js/api.js): the same for a page at /
// (the classic interface) and one at /studio/ (Studio), which share this module.
const ROOT = new URL('../../', import.meta.url).href;

/** @type {(path: string, init?: RequestInit) => Promise<any>} (any: each of the calls below says what its path answers) */
async function request(path, init) {
  let response;
  try {
    response = await fetch(ROOT + path, init);
  } catch (e) {
    if (e instanceof Error && e.name === 'AbortError') throw e;
    throw offline();
  }
  let body;
  try {
    body = await response.json();
  } catch {
    throw refused(null, response.status);
  }
  if (!response.ok) throw refused(body, response.status);
  return body;
}

/** Asks the person whether what is there is replaced (`there`: "a.theta exists already."); the page's dialog (ui.js). @type {(there: string) => Promise<boolean>} */
let mayReplace = async () => false;
/** @param {(there: string) => Promise<boolean>} ask */
export const askBeforeReplacing = (ask) => { mayReplace = ask; };

/** `args` with `overwrite` beside the argument `field` names ("save", "export.file"; no operation has a file inside a list). @template Args @param {Args} args @param {string | null} field @returns {Args} */
function withOverwrite(args, field) {
  const inside = (field ?? '').split('.').slice(0, -1);
  /** @type {(value: any, path: string[]) => any} (any: arguments of whatever operation) */
  const put = (value, [name, ...rest]) => (name === undefined ? { ...value, overwrite: true } : { ...value, [name]: put(value[name], rest) });
  return put(args, inside);
}

/**
 * Does what may write over a file. Where one is there the server refuses before it starts; the person is asked, and on a yes it is done again with
 * leave to replace it (and asked again only for the file of another argument). On a no nothing was done: a Problem that is a note (isStop).
 * @template Args, Answer
 * @param {Args} args @param {(args: Args) => Promise<Answer>} send @returns {Promise<Answer>}
 */
export async function askingToReplace(args, send) {
  /** @type {Set<string | null>} */
  const said = new Set();
  for (;;) {
    try {
      return await send(args);
    } catch (e) {
      if (!(e instanceof Problem) || e.code !== 'file_there' || said.has(e.field)) throw e;
      if (!await mayReplace(e.plain)) throw new Problem('Not saved: what was there stays as it was.', { code: 'stopped' });
      said.add(e.field);
      args = withOverwrite(args, e.field);
    }
  }
}

/** @type {(value: unknown) => RequestInit} */
const json = (value) => ({ method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(value) });

/** @type {Promise<OperationInfo[]> | undefined} */
let operations;

/** Every operation, fetched once. @returns {Promise<OperationInfo[]>} */
export function getOperations() {
  operations ??= request('api/operations').then((body) => body.operations);
  return operations;
}

/** The input schema of one operation. @param {Operation} name */
export async function schemaOf(name) {
  const op = (await getOperations()).find((o) => o.name === name);
  if (!op) throw new ApiError('This page needs a newer Theta than the one running.', { fix: 'Restart Theta, then reload the page.', status: 404, details: `no operation "${name}"` });
  return op.input_schema;
}

/**
 * Runs an operation and resolves to {result, text}. Rejects with ApiError, or a Problem when its file was not written.
 * @template {Operation} Name
 * @param {Name} name @param {Arguments[Name]} args @param {{ signal?: AbortSignal }} [options]
 * @returns {Promise<{ result: Answers[Name], text: string }>}
 */
export function call(name, args, { signal } = {}) {
  return askingToReplace(args, (asked) => request('api/' + encodeURIComponent(name), { ...json(withStopRule(name, asked, ruleNow())), signal })).then((body) => { written(body.result); inView(name, args, body.result); return body; });
}

/**
 * The same, resolving to the result alone.
 * @template {Operation} Name
 * @param {Name} name @param {Arguments[Name]} args @param {{ signal?: AbortSignal }} [options]
 */
export const run = (name, args, options) => call(name, args, options).then((body) => body.result);

/** The question of each job, for the unit of its answer. @type {Map<number, [Operation, unknown]>} */
const started = new Map();
/** Tells the top bar that something began (running.js). */
const began = () => { globalThis.dispatchEvent?.(new Event('theta-began')); };
/** Background jobs (theta_api::control): start one, ask where it stands, stop it, forget it. */
export const jobs = {
  /** Everything the server works on or has not forgotten, the newest first; no arguments or results in it. @returns {Promise<Work[]>} */
  list: () => request('api/jobs').then((body) => body.jobs),
  /** What a job was asked, for a page that did not start it. @param {number} id @returns {Promise<{ operation: Operation, arguments: any }>} (any: of whichever operation it is) */
  async asked(id) {
    const body = await request(`api/jobs/${id}/arguments`);
    started.set(id, [body.operation, body.arguments]);
    return body;
  },
  /** @template {Operation} Name @param {Name} name @param {Arguments[Name]} args @returns {Promise<number>} */
  start: (name, args) => request('api/jobs/' + encodeURIComponent(name), json(withStopRule(name, args, ruleNow()))).then((body) => { started.set(body.job, [name, args]); began(); return body.job; }),
  /** @template {Operation} Name @param {number} id @param {Name} [_name] the operation it was started for @returns {Promise<JobStatus<Name>>} */
  status: async (id, _name) => {
    const s = await request(`api/jobs/${id}`);
    if (s.state === 'done') try { written(s.result); const [name, args] = started.get(id) || ['', null]; inView(name, args, s.result); started.delete(id); } catch (e) { jobs.forget(id); throw e; }
    return s;
  },
  /** @param {number} id */
  cancel: (id) => request(`api/jobs/${id}/cancel`, { method: 'POST' }),
  /** @param {number} id */
  forget: (id) => request(`api/jobs/${id}`, { method: 'DELETE' }).catch(() => {}),
};

/**
 * Updates of the program (crates/theta-server/src/update.rs; update.js draws the banner).
 * A refusal because calculations are running is an ApiError with status 409 and `body.running`.
 */
export const update = {
  /** What the last check found and where an update stands; never waits for the network. @returns {Promise<UpdateStatus>} */
  status: () => request('api/update'),
  /** Reads the public version file now. @returns {Promise<UpdateStatus>} */
  check: () => request('api/update/check', { method: 'POST' }),
  /** Starts the update; `force` also while calculations run. @returns {Promise<UpdateStatus>} */
  apply: (force = false) => request('api/update/apply', json({ force })),
};

/**
 * Live sessions (theta_api::live): hands the server keeps in memory. A session the server no
 * longer has answers 404 (ApiError.status); live.js rebuilds an enumerated one, mclive.js reads
 * a Monte Carlo hand again from its working file.
 */
export const live = {
  /** Starts a session from `nash` arguments (or, Monte Carlo, from { path, work }); resolves to its id at once.
   *  @param {Arguments['nash'] | (Arguments['load'] & { work?: string | null, autosave_seconds?: number })} args @returns {Promise<string>} */
  create: (args) => request('api/live', json(withStopRule('nash', args, ruleNow()))).then((body) => { began(); return body.session; }),
  /** @type {(id: string) => Promise<LiveStatus>} */
  status: (id) => request(`api/live/${id}`),
  /** What a session was created from. @param {string} id @returns {Promise<{ operation: Operation, arguments: any }>} (any: `nash` arguments, or a file's) */
  asked: (id) => request(`api/live/${id}/arguments`),
  /** { steps, wait, view }: with wait the answer is the status after the steps, with view also `result`.
   *  @type {(id: string, body: object) => Promise<LiveStatus & Partial<LiveResult>>} */
  steps: (id, body) => request(`api/live/${id}/steps`, json(body)),
  /** { result, text, state, revision, iterations, progress } of the hand as it is, also during a run. `view`: arguments of load.
   *  @type {(id: string, view: object) => Promise<LiveResult>} */
  result: (id, view) => askingToReplace(view, (asked) => request(`api/live/${id}/result`, json(asked))),
  /** Monte Carlo: a run with load's arguments; with wait the answer has load's `result`.
   *  @type {(id: string, body: object) => Promise<LiveStatus & Partial<LiveResult>>} */
  run: (id, body) => request(`api/live/${id}/run`, json(body)),
  /** Monte Carlo: writes the hand ({ path, viewer, precision, overwrite }; nothing: the working file).
   *  @type {(id: string, body?: { path?: string, viewer?: boolean, precision?: string, overwrite?: boolean }) => Promise<LiveStatus & { path: string }>} */
  save: (id, body = {}) => askingToReplace(body, (asked) => request(`api/live/${id}/save`, json(asked))),
  /** @param {string} id */
  cancel: (id) => request(`api/live/${id}/cancel`, { method: 'POST' }),
  /** @param {string} id */
  close: (id) => request(`api/live/${id}`, { method: 'DELETE' }).catch(() => {}),
};

/** @type {(params: Record<string, string | boolean | null | undefined>) => string} */
const query = (params) => Object.entries(params).filter(([, v]) => v != null && v !== false)
  .map(([k, v]) => `${k}=${encodeURIComponent(v === true ? '1' : String(v))}`).join('&');

/** @type {Promise<FolderInfo> | undefined} */
let fsInfo;

/** Files on the machine the server runs on (see crates/theta-server/src/files.rs). */
export const fs = {
  /** Theta's folders, fetched once. @returns {Promise<FolderInfo>} */
  info() {
    fsInfo ??= request('api/fs/info');
    return fsInfo;
  },
  /** @type {(path: string | null, hidden?: boolean) => Promise<Listing>} */
  list: (path, hidden = false) => request('api/fs/list?' + query({ path, hidden })),
  /** @type {(path: string) => Promise<FileStat>} */
  stat: (path) => request('api/fs/stat?' + query({ path })),
  /** @param {string} path */
  downloadUrl: (path) => ROOT + 'api/fs/download?' + query({ path }),
  /** The text of a file. @param {string} path */
  async readText(path) {
    let response;
    try {
      response = await fetch(fs.downloadUrl(path));
    } catch {
      throw offline();
    }
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw refused(body, response.status);
    }
    return response.text();
  },
  /** Puts a File, Blob or string into the server's work directory under `name`; resolves to {path, size}.
   *  @type {(name: string, content: BodyInit) => Promise<WrittenFile>} */
  upload: (name, content) => request('api/fs/upload?' + query({ name }), { method: 'POST', body: content }),
  /** Writes a file at `path`; where one is there the person is asked first.
   *  @type {(path: string, content: BodyInit) => Promise<WrittenFile>} */
  write: (path, content) => askingToReplace({ path }, (asked) => request('api/fs/upload?' + query(asked), { method: 'POST', body: content })),
  /** @type {(path: string) => Promise<{ path: string }>} */
  mkdir: (path) => request('api/fs/mkdir', json({ path })),
  /** Deletes a file, or an empty folder, that a person chose. @param {string} path */
  delete: (path) => request('api/fs/delete', json({ path })),
  /** Moves or renames a file; status 409 where the new place has one. @type {(path: string, to: string) => Promise<{ path: string }>} */
  move: (path, to) => request('api/fs/move', json({ path, to })),
  /** Deletes a file of the work directory; never rejects. @param {string} path */
  remove: (path) => request('api/fs/remove', json({ path })).catch(() => {}),
};

/** "dir/name.ext" -> {dir, name, stem, ext}. @param {string} path */
export function splitPath(path) {
  const at = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  const name = path.slice(at + 1);
  const dot = name.lastIndexOf('.');
  return {
    dir: at > 0 ? path.slice(0, at) : at === 0 ? path[0] : '',
    name,
    stem: dot > 0 ? name.slice(0, dot) : name,
    ext: dot > 0 ? name.slice(dot + 1).toLowerCase() : '',
  };
}

/** This window, also after a reload; another tab, a duplicated one too, is another window. For what one window may delete or close and
 *  another only looks at. */
export const windowId = (() => {
  try {
    const again = performance.getEntriesByType('navigation').some((x) => x instanceof PerformanceNavigationTiming && x.type === 'reload');
    const id = (again && sessionStorage.getItem('theta.window')) || `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    sessionStorage.setItem('theta.window', id);
    return id;
  } catch { return `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`; }
})();
/** Which windows show a work file or an open spot (holders.js). */
export const holders = make({ id: windowId, storage: globalThis.localStorage, locks: globalThis.navigator?.locks ?? null });
/** A new file for a 3-way solve, in the folder of the page's own (`work`/open, theta-server/src/files.rs). */
export const newWorkFile = async () => { const at = await fs.info(); return joinPath(at.open, `3way-${unique()}.theta`, at.separator); };
/** Such a file: by its folder and by its name. Never one a person named (Save… proposes `3way-BOARD`), wherever it is. @param {unknown} path */
export const ownWorkFile = (path) => /[\\/]open[\\/]3way-\d{13,}-[a-z0-9]{6}\.theta$/.test(String(path));
/** @param {string} t */
function clearThing(t) {
  const name = t.slice(5);
  if (t.startsWith('spot:')) return run('postflop_close', { handle: name }).catch(() => {});
  return ownWorkFile(name) ? fs.remove(name) : null;
}
/** @type {ReturnType<typeof setTimeout> | null} */
let looking = null;
/** What the pages show again when they open next: the last solves of this tab, and of any (ui.js store). */
const lastSolves = () => [sessionStorage, localStorage].flatMap((kept) => {
  /** @param {string} key */
  const of = (key) => { try { return JSON.parse(kept.getItem(`theta.${key}`) ?? 'null'); } catch { return null; } };
  return [`file:${of('multiway.last')?.file}`, `spot:${of('postflop.handle')}`];
});
/** A window whose lock is missing may only be reloading (holders.js): look again when it had the time to come back. */
function lookAgain() {
  if (looking || !holders.unsure()) return;
  looking = setTimeout(() => { looking = null; clearLeftBehind().catch(() => {}); }, GRACE + 1000);
}
/** Clears what closed windows left behind: 3-way work files, 2-way spots open in the server; not the last solves. */
export async function clearLeftBehind() {
  for (const t of await holders.sweep(lastSolves())) clearThing(t);
  lookAgain();
}
/** This window shows `thing` ("file:…", "spot:…") no more: it goes, unless another window shows it. Resolves when it is gone. @param {string} thing */
export async function letGo(thing) {
  await holders.release(thing);
  // (A window that opens reads the last solve and then says that it shows it: time for that. Not for a spot: its memory is what the next
  // solve is given, and a window that finds it closed says so.)
  if (!thing.startsWith('spot:')) await new Promise((r) => { setTimeout(r, 300); });
  for (const t of await holders.sweep([], thing)) await clearThing(t);
  lookAgain();
}
/** A name part that no other page or window uses, also one that asks in the same millisecond: files of the work folder. */
export const unique = () => `${Date.now()}-${Math.random().toString(36).slice(2, 8).padEnd(6, '0')}`;

/** @param {string} dir @param {string} name */
export function joinPath(dir, name, separator = '/') {
  return /[\\/]$/.test(dir) ? dir + name : dir + separator + name;
}
