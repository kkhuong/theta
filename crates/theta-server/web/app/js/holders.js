// theta app: which windows show a work file or an open spot, so that it goes when no window shows it any more, and not before.
//
// The windows of a browser share the last solve (the store). Each has an id (api.js windowId) and holds a Web Lock with it for as long as it
// lives; the browser lets it go when the window closes or crashes. `theta.holders` lists per thing the ids that show it. A thing whose
// ids are all dead is nobody's: `sweep` clears it. A window that reloads has no lock for a moment, so a missing lock is only noted at first
// sight (`theta.holders.missing`: id -> since when); the window is dead when a look GRACE later, by whichever window, misses it still.
// Without Web Locks (a page over plain http from another computer) a window counts as alive: nothing of another one is removed, and what
// stays behind the server clears by age (theta-server/src/files.rs).
// No DOM; `make` takes the store and the locks, for node (tests/page_settings.rs).

const KEY = 'theta.holders';
const MISSING = 'theta.holders.missing';
/** How long a window's lock has to be missing before the window counts as closed, ms: longer than a reload takes. */
export const GRACE = 20000;
const lockName = (id) => `theta-window-${id}`;

/** `id`: this window; `storage`: localStorage's getItem / setItem; `locks`: navigator.locks, null where there are none; `now`: the clock. */
export function make({ id, storage, locks, now = Date.now }) {
  const read = (key = KEY) => { try { return JSON.parse(storage.getItem(key)) || {}; } catch { return {}; } };
  const write = (all, key = KEY) => { try { storage.setItem(key, JSON.stringify(all)); } catch { /* no store: nothing is shared either */ } };
  // One window at a time reads and writes the list.
  const alone = (f) => (locks ? locks.request('theta-holders', f) : Promise.resolve().then(f));
  const locked = locks ? new Promise((got) => { locks.request(lockName(id), () => { got(); return new Promise(() => {}); }).catch(() => got()); }) : Promise.resolve();
  // Back after a reload: what was noted while the lock was away says nothing of the next time it is, and the window shows nothing until its
  // page says so again (the last solve, which another window may have made meanwhile).
  const ready = locked.then(() => alone(() => {
    const [gone, all] = [read(MISSING), read()];
    if (id in gone) { delete gone[id]; write(gone, MISSING); }
    if (Object.values(all).flat().includes(id)) write(Object.fromEntries(Object.entries(all).map(([t, ids]) => [t, ids.filter((x) => x !== id)])));
  })).catch(() => {});
  /** Whether a window may still live, as a function of its id; notes since when the listed ones are missing. Inside `alone`. */
  const living = async (all) => {
    if (!locks) return () => true;
    const held = new Set((await locks.query()).held.map((l) => l.name));
    const [was, gone, t] = [read(MISSING), {}, now()];
    for (const x of new Set(Object.values(all).flat())) if (x !== id && !held.has(lockName(x))) gone[x] = Math.min(was[x] ?? t, t);
    write(gone, MISSING);
    return (x) => !(x in gone) || t - gone[x] < GRACE;
  };
  return {
    /** This window shows `thing` ("file:…", "spot:…"). */
    hold: async (thing) => { await ready; await alone(() => { const all = read(); all[thing] = [...new Set([...(all[thing] || []), id])]; write(all); }); },
    /** This window shows it no more. True: nobody else does, so it may go. False too while another's lock is missing for less than GRACE:
     *  a later `sweep` tells. */
    release: async (thing) => {
      await ready;
      return alone(async () => {
        const all = read();
        const alive = await living(all);
        const others = (all[thing] || []).filter((x) => x !== id && alive(x));
        if (others.length) all[thing] = others; else delete all[thing];
        write(all);
        return !others.length;
      });
    },
    /** The things nobody living shows, but for `keep` (what the next page to open would show again): off the list, for the caller to clear. */
    sweep: async (keep = []) => {
      await ready;
      return alone(async () => {
        const all = read();
        const alive = await living(all);
        const dead = Object.keys(all).filter((t) => !keep.includes(t) && !all[t].some(alive));
        for (const t of dead) delete all[t];
        if (dead.length) write(all);
        return dead;
      });
    },
    /** Whether a window's lock is missing for less than GRACE: look again after it. */
    unsure: () => Object.values(read(MISSING)).some((since) => now() - since < GRACE),
  };
}
