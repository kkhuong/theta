// Recent hands and spots of the Studio, kept per browser.

const KEY = 'studio.recent';
const MAX = 20;

export function recentList() {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) || '[]');
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

/** { name, path, kind, form, engine } */
export function remember(entry) {
  const list = recentList().filter((e) => e.path !== entry.path);
  list.unshift({ ...entry, at: Date.now() });
  try {
    localStorage.setItem(KEY, JSON.stringify(list.slice(0, MAX)));
  } catch {
    /* refused */
  }
}

export function forget(path) {
  try {
    localStorage.setItem(KEY, JSON.stringify(recentList().filter((e) => e.path !== path)));
  } catch {
    /* refused */
  }
}
