// Tests of the fleet Space (datagen/space): reading a public and a private dataset against a mock of the Hugging
// Face API with fixture status files, the token sent only to the hub, Sign in (PKCE, state, session storage), the
// numbers, and the Space folder itself (relative links only, no token).
//   node scripts/datagen/test_fleet_space.mjs
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const space = join(here, "../../datagen/space");
const F = await import(join(space, "fleet.js"));
const NOW = 1_800_000_000;
const EP = "https://huggingface.co";
const TOKEN = "hf_" + "oauthACCESS123"; // split: a fake token, kept out of the secret scan

const fixtures = JSON.parse(readFileSync(join(here, "../../datagen/fixtures/space_status.json"), "utf8"));
const mixes = JSON.parse(readFileSync(join(here, "../../datagen/mixes.json"), "utf8")).mixes;

function mockHub({ isPrivate }) {
  const calls = [];
  const fetchFn = async (url, opts = {}) => {
    const auth = (opts.headers || {}).Authorization || null;
    calls.push({ url, auth });
    const ok = !isPrivate || auth === "Bearer " + TOKEN;
    const res = (status, body, headers = {}) => ({ status, ok: status < 300, json: async () => body, headers: { get: (k) => headers[k.toLowerCase()] || null } });
    if (!url.startsWith(EP + "/")) return res(404, {});
    if (!ok) return res(401, { error: "unauthorized" });
    const u = new URL(url);
    if (u.pathname === "/api/datasets/kkhuong/theta/tree/main/status") {
      const all = Object.keys(fixtures).map((p) => ({ type: "file", path: p })).concat([{ type: "directory", path: "status/old" }]);
      const page = Number(u.searchParams.get("cursor") || 0);
      const next = all.length > (page + 1) * 2 ? { link: `<${EP}${u.pathname}?recursive=true&cursor=${page + 1}>; rel="next"` } : {};
      return res(200, all.slice(page * 2, page * 2 + 2), next);
    }
    const m = /^\/datasets\/kkhuong\/theta\/resolve\/main\/(.+)$/.exec(u.pathname);
    if (m && fixtures[m[1]] !== undefined) return res(200, fixtures[m[1]]);
    return res(404, {});
  };
  return { fetchFn, calls };
}

const cfg = { dataset: "kkhuong/theta", endpoint: EP };
let n = 0;
async function test(name, f) {
  await f();
  n++;
  console.log("ok", name);
}

await test("public dataset: read without a token, no Authorization anywhere", async () => {
  const hub = mockHub({ isPrivate: false });
  const r = await new F.Reader(cfg, hub.fetchFn, null).statuses();
  assert.equal(r.access, "ok");
  assert.equal(r.statuses.length, 3); // the 4th fixture file is not a status name; the directory is skipped
  assert.ok(hub.calls.every((c) => c.auth === null));
});

await test("private dataset: denied without a token, read with one, token only to the hub", async () => {
  const hub = mockHub({ isPrivate: true });
  assert.equal((await new F.Reader(cfg, hub.fetchFn, null).statuses()).access, "denied");
  const reader = new F.Reader(cfg, hub.fetchFn, TOKEN);
  const r = await reader.statuses();
  assert.equal(r.access, "ok");
  assert.equal(r.statuses.length, 3);
  assert.ok(hub.calls.filter((c) => c.auth).every((c) => c.url.startsWith(EP + "/")));
  assert.ok(hub.calls.every((c) => !c.url.includes(TOKEN)));
  assert.deepEqual(reader.headers("https://raw.githubusercontent.com/x"), {});
  assert.deepEqual(reader.headers("https://huggingface.co.evil.example/x"), {});
  assert.throws(() => new F.Reader({ dataset: "../x", endpoint: EP }, hub.fetchFn));
});

await test("the numbers: progress, rate, ETA, stale, skip and error rates", async () => {
  const hub = mockHub({ isPrivate: false });
  const { statuses } = await new F.Reader(cfg, hub.fetchFn, null).statuses();
  const f = F.summarize(statuses, mixes, NOW, 30);
  assert.deepEqual(f.mixes.map((m) => m.id), mixes.map((m) => m.id));
  const m1 = f.mixes[0];
  assert.equal(m1.records, 100 + 50); // done_before + done_run of both mix-1 workers
  assert.equal(m1.rate, 40); // the stale worker's rate does not count
  assert.ok(Math.abs(m1.etaHours - (200000 - 150) / 40) < 1e-9);
  assert.equal(f.stale, 1);
  const err = f.workers.find((w) => w.state === "error");
  assert.ok(Math.abs(err.errorRate - 3 / 10) < 1e-12);
  const w = f.workers.find((x) => x.mix === 1 && x.slot === 0);
  assert.ok(Math.abs(w.skipRate - 4 / 40) < 1e-12);
  assert.deepEqual(w.skippedBy, { unconverged: 3, "solve failed": 1 });
  assert.ok(Math.abs(F.workerEtaHours(w) - (Math.floor(16777216 / 2) - w.done) / 40) < 1e-9);
});

await test("tags: every mix and worker says its kind; filters and group-by on every tag", async () => {
  const hub = mockHub({ isPrivate: false });
  const { statuses } = await new F.Reader(cfg, hub.fetchFn, null).statuses();
  const f = F.summarize(statuses, mixes, NOW, 30);
  assert.equal(F.tagLabel(f.mixes[1].tags), "flop-leaf · 2 players to the flop · icm · mtt · 3-9 left");
  assert.ok(f.workers.every((w) => w.tags && w.tags.net === "flop-leaf"));
  assert.deepEqual(F.filterRows(f.mixes, { payoff: "icm" }).map((m) => m.id), mixes.filter((m) => m.recipe.tags.payoff === "icm").map((m) => m.id));
  assert.deepEqual(F.filterRows(f.workers, { payoff: "chip", pot_players: "2" }).map((w) => w.mix), [1, 1]);
  assert.deepEqual(F.filterRows(f.workers, { pot_players: "3" }), []);
  assert.deepEqual(F.filterRows(f.mixes, { payoff: "" }).length, mixes.length);
  assert.deepEqual(F.tagValues(f.mixes).payoff, ["chip", "icm"]);
  const g = F.groupMixes(f.mixes, f.workers, "payoff");
  assert.deepEqual(g.map((x) => [x.value, x.mixes, x.records, x.workers, x.stale]), [["chip", 3, 150, 2, 1], ["icm", 4, 7, 1, 0]]);
  assert.equal(F.groupMixes(f.mixes, f.workers, "net").length, 1);
  for (const k of F.TAG_KEYS) assert.ok(k in f.mixes[0].tags, k);
});

function memStorage() {
  const m = new Map();
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k), map: m };
}

await test("sign in: PKCE S256, state checked, token in session storage with its expiry", async () => {
  const storage = memStorage();
  const url = new URL(await F.loginUrl({ clientId: "cid", scopes: "openid profile read-repos", redirectUri: "https://x.hf.space/", endpoint: EP, storage, crypto: globalThis.crypto }));
  assert.equal(url.origin + url.pathname, EP + "/oauth/authorize");
  const p = url.searchParams;
  assert.equal(p.get("client_id"), "cid");
  assert.equal(p.get("code_challenge_method"), "S256");
  assert.equal(p.get("scope"), "openid profile read-repos");
  const saved = JSON.parse(storage.getItem("theta-fleet-pkce"));
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(saved.verifier)));
  assert.equal(p.get("code_challenge"), Buffer.from(digest).toString("base64url"));
  assert.ok(!url.toString().includes(saved.verifier));
  // A wrong state is refused (and the saved verifier dropped).
  await assert.rejects(F.handleRedirect({ search: "?code=c1&state=nope", clientId: "cid", endpoint: EP, storage, fetchFn: async () => assert.fail("no exchange"), now: NOW }));
  // The right one: the code and verifier go to the token endpoint, the token comes back into storage.
  await F.loginUrl({ clientId: "cid", scopes: "s", redirectUri: "https://x.hf.space/", endpoint: EP, storage, crypto: globalThis.crypto });
  const s2 = JSON.parse(storage.getItem("theta-fleet-pkce"));
  let sent = null;
  const fetchFn = async (u, o) => {
    sent = { u, o };
    return { ok: true, status: 200, json: async () => ({ access_token: TOKEN, expires_in: 3600 }) };
  };
  const tok = await F.handleRedirect({ search: `?code=c2&state=${s2.state}`, clientId: "cid", endpoint: EP, storage, fetchFn, now: NOW });
  assert.equal(tok, TOKEN);
  assert.equal(sent.u, EP + "/oauth/token");
  const body = new URLSearchParams(sent.o.body);
  assert.equal(body.get("code_verifier"), s2.verifier);
  assert.equal(body.get("grant_type"), "authorization_code");
  assert.equal(storage.getItem("theta-fleet-pkce"), null);
  assert.equal(F.storedToken(storage, NOW + 100), TOKEN);
  assert.equal(F.storedToken(storage, NOW + 3600), null); // expired: dropped
  assert.equal(await F.handleRedirect({ search: "", clientId: "cid", endpoint: EP, storage, fetchFn, now: NOW }), null);
});

await test("the Space folder: relative links only, no token, read-only, oauth metadata", async () => {
  const files = readdirSync(space).filter((f) => /\.(html|js|css|md|json)$/.test(f));
  for (const f of files) {
    const t = readFileSync(join(space, f), "utf8");
    assert.ok(!/hf_[A-Za-z0-9]{8,}/.test(t), `${f}: a token-like string`);
    for (const m of t.matchAll(/(?:src|href)=["']([^"']+)["']/g)) assert.ok(m[1].startsWith("./") || m[1].startsWith("#"), `${f}: ${m[1]}`);
    assert.ok(!/localStorage/.test(t), `${f}: localStorage (the token stays in sessionStorage)`);
    assert.ok(!/method:\s*"(PUT|DELETE)"/.test(t), `${f}: a write`);
  }
  const readme = readFileSync(join(space, "README.md"), "utf8");
  assert.match(readme, /^sdk: static$/m);
  assert.match(readme, /^hf_oauth: true$/m);
  assert.match(readme, /- read-repos/);
});

console.log(`${n} tests passed`);

await test("device counts per region are summed over statuses", () => {
  const { deviceRegions } = F;
  const r = deviceRegions([{ device_by_region: { "a": { cpu: 2, gpu: 1 } } }, { device_by_region: { "a": { cpu: 3 }, "b": { gpu: 4 } } }]);
  assert.deepEqual(r, [{ region: "a", cpu: 5, gpu: 1 }, { region: "b", cpu: 0, gpu: 4 }]);
});
