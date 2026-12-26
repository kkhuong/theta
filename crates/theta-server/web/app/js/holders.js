// theta app: which windows show a work file or an open spot, so that it goes when no window shows it any more, and not before.
//
// The windows of a browser share the last solve (the store). Each has an id (api.js windowId) and holds a Web Lock with it for as long as it
// lives; the browser lets it go when the window closes or crashes. `theta.holders` lists per thing the ids that show it. A thing whose
// ids are all dead is nobody's: `sweep` of the next window clears it. Without Web Locks (a page over plain http from another computer) a
// window counts as alive: nothing of another one is removed, and what stays behind the server clears by age (theta-server/src/files.rs).
// No DOM; `make` takes the store and the locks, for node (tests/page_settings.rs).

const KEY = 'theta.holders';
const lockName = (id) => `theta-window-${id}`;

/** `id`: this window; `storage`: localStorage's getItem / setItem; `locks`: navigator.locks, null where there are none. */
export function make({ id, storage, locks }) {
  const read = () => { try { return JSON.parse(storage.getItem(KEY)) || {}; } catch { return {}; } };
  const write = (all) => { try { storage.setItem(KEY, JSON.stringify(all)); } catch { /* no store: nothing is shared either */ } };
  // One window at a time reads and writes the list.
  const alone = (f) => (locks ? locks.request('theta-holders', f) : Promise.resolve().then(f));
  const ready = locks ? new Promise((got) => { locks.request(lockName(id), () => { got(); return new Promise(() => {}); }).catch(() => got()); }) : Promise.resolve();
  /** Whether a window lives, as a function of its id. */
  const living = async () => {
    if (!locks) return () => true;
    const held = new Set((await locks.query()).held.map((l) => l.name));
    return (x) => x === id || held.has(lockName(x));
  };
  return {
    /** This window shows `thing` ("file:…", "spot:…"). */
    hold: async (thing) => { await ready; await alone(() => { const all = read(); all[thing] = [...new Set([...(all[thing] || []), id])]; write(all); }); },
    /** This window shows it no more. True: nobody living does, so it may go. */
    release: async (thing) => {
      await ready;
      return alone(async () => {
        const alive = await living();
        const all = read();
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
        const alive = await living();
        const all = read();
        const dead = Object.keys(all).filter((t) => !keep.includes(t) && !all[t].some(alive));
        for (const t of dead) delete all[t];
        if (dead.length) write(all);
        return dead;
      });
    },
  };
}
