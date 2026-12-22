// The fleet page's logic, shared by the browser (app.js) and the tests (scripts/datagen/test_fleet_space.mjs):
// reading the dataset (public, or with a signed-in user's short-lived token), Sign in with Hugging Face (OAuth with
// PKCE, the token kept in session storage only), and the numbers on the page. No token is ever embedded here.

export const TOKEN_KEY = "theta-fleet-token";
const PKCE_KEY = "theta-fleet-pkce";

/** Reads files of a Hugging Face dataset. The token (if any) goes only to `endpoint` itself. */
export class Reader {
  constructor(cfg, fetchFn, token) {
    this.endpoint = cfg.endpoint.replace(/\/+$/, "");
    this.dataset = cfg.dataset;
    this.fetch = fetchFn;
    this.token = token || null;
    if (!/^[A-Za-z0-9_-][A-Za-z0-9_.-]*\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(this.dataset) || this.dataset.includes("..")) {
      throw new Error("config.json: dataset must be owner/name");
    }
  }

  headers(url) {
    const h = {};
    if (this.token && url.startsWith(this.endpoint + "/")) h.Authorization = "Bearer " + this.token;
    return h;
  }

  async get(url) {
    return this.fetch(url, { headers: this.headers(url), redirect: "follow", credentials: "omit" });
  }

  /** Files under `prefix` (one level of status files is all the page needs); null when the dataset cannot be read. */
  async list(prefix) {
    let url = `${this.endpoint}/api/datasets/${this.dataset}/tree/main/${prefix}?recursive=true&expand=false`;
    const out = [];
    while (url) {
      const r = await this.get(url);
      if (r.status === 404) return out;
      if (r.status === 401 || r.status === 403) return null;
      if (!r.ok) throw new Error(`listing ${prefix}: HTTP ${r.status}`);
      for (const e of await r.json()) if (e.type === "file") out.push(e.path);
      const link = (r.headers && r.headers.get && r.headers.get("link")) || "";
      const m = /<([^>]+)>;\s*rel="next"/.exec(link);
      url = m && m[1].startsWith(this.endpoint + "/") ? m[1] : null;
    }
    return out;
  }

  async read(path) {
    const r = await this.get(`${this.endpoint}/datasets/${this.dataset}/resolve/main/${path}`);
    if (!r.ok) return null;
    try {
      return await r.json();
    } catch {
      return null;
    }
  }

  /** Every worker's status file. {access: "ok" | "denied", statuses: [...]} */
  async statuses() {
    const files = await this.list("status");
    if (files === null) return { access: "denied", statuses: [] };
    const want = files.filter((p) => /^status\/\d+-\d+-\d+\.json$/.test(p));
    const got = await Promise.all(want.map((p) => this.read(p)));
    return { access: "ok", statuses: got.filter((s) => s && typeof s === "object") };
  }
}

// ---------------------------------------------------------------------------------------------------------------
// The numbers

/** Per mix and per worker, from the status files (and mixes.json for names and targets), at time `now` (seconds). */
/** The tags the page filters and groups by (every mix carries them; workers copy their mix's). */
export const TAG_KEYS = ["net", "pot_players", "table_size", "payoff", "game"];

/** "flop-leaf · 2 players to the flop · icm · mtt · 3-9 left": what kind of data, in one line. */
export function tagLabel(t) {
  if (!t) return "?";
  const parts = [t.net, `${t.pot_players} players to the flop`, t.payoff, t.game];
  if (t.table_size && t.table_size !== "any") parts.push(`${t.table_size}-handed`);
  if (Array.isArray(t.players_left)) parts.push(`${t.players_left[0]}-${t.players_left[1]} left`);
  return parts.join(" · ");
}

/** Rows (mixes or workers, each with `tags`) whose tags match every set filter ({key: value}; "" is any). */
export function filterRows(rows, filters) {
  return rows.filter((r) => TAG_KEYS.every((k) => { const v = (filters || {})[k]; return v === "" || v == null || String((r.tags || {})[k]) === String(v); }));
}

/** The values each tag takes in `rows` (for the filter menus). */
export function tagValues(rows) {
  const out = {};
  for (const k of TAG_KEYS) out[k] = [...new Set(rows.map((r) => String((r.tags || {})[k])))].sort();
  return out;
}

/** Mixes grouped by one tag: records, target, rate and workers summed per value. */
export function groupMixes(mixRows, workers, key) {
  const groups = new Map();
  for (const m of mixRows) {
    const v = String((m.tags || {})[key]);
    const g = groups.get(v) || { value: v, mixes: 0, records: 0, target: 0, rate: 0, workers: 0, stale: 0 };
    g.mixes += 1;
    g.records += m.records;
    g.target += m.target || 0;
    g.rate += m.rate;
    const ws = workers.filter((w) => w.mix === m.id);
    g.workers += ws.length;
    g.stale += ws.filter((w) => w.stale).length;
    groups.set(v, g);
  }
  return [...groups.values()].sort((a, b) => a.value.localeCompare(b.value));
}

export function summarize(statuses, mixes, now, staleMinutes = 30) {
  const tagsOf = (id) => ((mixes.find((m) => m.id === id) || {}).recipe || {}).tags || null;
  const workers = statuses.map((s) => {
    const age = now - Number(s.heartbeat || 0);
    const state = String(s.state || "?");
    const stale = state === "running" && age > staleMinutes * 60;
    const made = Number(s.done_run || 0);
    const errors = Number(s.errors_run || 0);
    const skipped = Number(s.skipped_run || 0);
    return {
      mix: Number(s.mix), tags: s.tags || tagsOf(Number(s.mix)), block: Number(s.block), slot: Number(s.slot), of: Number(s.of || 0),
      machine: String(s.machine || ""), device: String(s.device || ""), version: String(s.git || "").slice(0, 12),
      state, stale, heartbeatAge: Math.max(0, Math.round(age)),
      rate: state === "running" && !stale ? Number(s.rate_per_hour || 0) : 0,
      done: Number(s.done_before || 0) + made, made, skipped, errors,
      skipRate: made ? skipped / made : 0, errorRate: errors / Math.max(1, made + errors),
      skippedBy: s.skipped_by_reason || {}, pending: Number(s.pending_shards || 0),
      lastError: s.last_error ? String(s.last_error).slice(0, 200) : "",
    };
  });
  workers.sort((a, b) => a.mix - b.mix || a.block - b.block || a.slot - b.slot);
  const out = [];
  for (const m of mixes) {
    if (m.recipe && m.recipe.kind === "legacy") continue;
    const ws = workers.filter((w) => w.mix === m.id);
    const records = ws.reduce((a, w) => a + w.done, 0);
    const rate = ws.reduce((a, w) => a + w.rate, 0);
    const target = Number(m.target_records || 0);
    const left = Math.max(0, target - records);
    out.push({
      id: m.id, name: m.name, tags: (m.recipe || {}).tags || null, status: m.status, records, target, share: target ? Math.min(1, records / target) : null,
      rate, etaHours: rate > 0 && target ? left / rate : null,
      skipRate: ws.reduce((a, w) => a + w.skipped, 0) / Math.max(1, ws.reduce((a, w) => a + w.made, 0)),
    });
  }
  return { mixes: out, workers, regions: deviceRegions(statuses), stale: workers.filter((w) => w.stale).length, errors: workers.reduce((a, w) => a + w.errors, 0) };
}

/** Records per region (SPR bucket / pot players / range size / payoff) and device, summed over the statuses. */
export function deviceRegions(statuses) {
  const out = new Map();
  for (const s of statuses) {
    for (const [region, by] of Object.entries(s.device_by_region || {})) {
      const r = out.get(region) || { region, cpu: 0, gpu: 0 };
      for (const [dev, n] of Object.entries(by || {})) r[dev === "gpu" ? "gpu" : "cpu"] += Number(n || 0);
      out.set(region, r);
    }
  }
  return [...out.values()].sort((a, b) => a.region.localeCompare(b.region));
}

/** Each worker's ETA to the end of its block (hours), from its rate: `of` slots share 2^24 numbers. */
export function workerEtaHours(w, blockSize = 16777216) {
  if (!w.rate || !w.of) return null;
  const perSlot = Math.floor(blockSize / w.of);
  return Math.max(0, perSlot - w.done) / w.rate;
}

// ---------------------------------------------------------------------------------------------------------------
// Sign in with Hugging Face (OAuth 2 with PKCE; static Spaces get the client id in window.huggingface.variables)

function b64url(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** The authorize URL; stores state and the PKCE verifier in `storage` (sessionStorage). */
export async function loginUrl({ clientId, scopes, redirectUri, endpoint, storage, crypto }) {
  const rand = (n) => b64url(crypto.getRandomValues(new Uint8Array(n)));
  const state = rand(24);
  const verifier = rand(48);
  const challenge = b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier))));
  storage.setItem(PKCE_KEY, JSON.stringify({ state, verifier, redirectUri }));
  const q = new URLSearchParams({ client_id: clientId, redirect_uri: redirectUri, scope: scopes, response_type: "code", state, code_challenge: challenge, code_challenge_method: "S256" });
  return `${endpoint.replace(/\/+$/, "")}/oauth/authorize?${q}`;
}

/**
 * After the redirect back: checks the state, exchanges the code (with the verifier) for an access token and keeps it
 * in `storage` with its expiry. Returns the token, or null when the URL holds no sign-in. Throws on a bad state.
 */
export async function handleRedirect({ search, clientId, endpoint, storage, fetchFn, now }) {
  const q = new URLSearchParams(search);
  const code = q.get("code");
  if (!code) return null;
  const saved = JSON.parse(storage.getItem(PKCE_KEY) || "null");
  storage.removeItem(PKCE_KEY);
  if (!saved || q.get("state") !== saved.state) throw new Error("sign-in: the state does not match (try again)");
  const body = new URLSearchParams({ grant_type: "authorization_code", code, redirect_uri: saved.redirectUri, client_id: clientId, code_verifier: saved.verifier });
  const r = await fetchFn(`${endpoint.replace(/\/+$/, "")}/oauth/token`, { method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" }, body: body.toString(), credentials: "omit" });
  if (!r.ok) throw new Error(`sign-in: token exchange HTTP ${r.status}`);
  const t = await r.json();
  if (!t.access_token) throw new Error("sign-in: no access token");
  storage.setItem(TOKEN_KEY, JSON.stringify({ token: t.access_token, expires: now + Number(t.expires_in || 3600) }));
  return t.access_token;
}

/** The signed-in token from `storage`, if not expired. */
export function storedToken(storage, now) {
  try {
    const t = JSON.parse(storage.getItem(TOKEN_KEY) || "null");
    if (t && t.token && t.expires > now + 30) return t.token;
  } catch {
    /* ignore */
  }
  storage.removeItem(TOKEN_KEY);
  return null;
}

export function signOut(storage) {
  storage.removeItem(TOKEN_KEY);
  storage.removeItem(PKCE_KEY);
}
