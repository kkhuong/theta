// The fleet page in the browser: reads config.json and mixes.json (beside this file), the dataset's status files
// (public, or after Sign in with Hugging Face for a private dataset) and the re-solve check results, and draws the
// tables. Read-only.
import { Reader, summarize, workerEtaHours, loginUrl, handleRedirect, storedToken, signOut, TAG_KEYS, tagLabel, filterRows, tagValues, groupMixes } from "./fleet.js";

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const num = (x, d = 0) => (x == null ? "-" : Number(x).toLocaleString("en-US", { maximumFractionDigits: d, minimumFractionDigits: d }));
const pct = (x) => (x == null ? "-" : (100 * x).toFixed(1) + " %");
const ago = (s) => (s < 7200 ? Math.floor(s / 60) + " min" : (s / 3600).toFixed(1) + " h");
const nowS = () => Date.now() / 1000;

async function getJson(url) {
  const r = await fetch(url, { credentials: "omit" });
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return r.json();
}

function oauthVars() {
  const v = (window.huggingface && window.huggingface.variables) || {};
  return { clientId: v.OAUTH_CLIENT_ID, scopes: v.OAUTH_SCOPES || "openid profile read-repos", provider: v.OPENID_PROVIDER_URL || "https://huggingface.co" };
}

function authBar(cfg, token, access) {
  const o = oauthVars();
  const el = $("auth");
  if (token) {
    el.innerHTML = '<span class="sub">Signed in (read-only)</span> <button id="out">Sign out</button>';
    $("out").onclick = () => {
      signOut(sessionStorage);
      location.reload();
    };
  } else if (access === "denied") {
    if (!o.clientId) {
      el.innerHTML = '<span class="bad">The dataset is private and sign-in is not set up (hf_oauth in the Space README).</span>';
      return;
    }
    el.innerHTML = '<span class="sub">The dataset is private.</span> <button id="in">Sign in with Hugging Face</button>';
    $("in").onclick = async () => {
      const redirectUri = location.origin + location.pathname;
      const url = await loginUrl({ clientId: o.clientId, scopes: o.scopes, redirectUri, endpoint: o.provider, storage: sessionStorage, crypto: window.crypto });
      // Inside the hf.co iframe the sign-in page needs its own tab (cookies); on the Space's own host, this tab.
      if (window.self !== window.top) window.open(url, "_blank");
      else location.href = url;
    };
  } else {
    el.innerHTML = "";
  }
}

// Filters and group-by on every tag, kept in the address (#net=flop-leaf&payoff=icm&group=pot_players).
const view = Object.fromEntries(new URLSearchParams(location.hash.slice(1)));
const TAG_NAMES = { net: "Net", pot_players: "Players in the pot", table_size: "Table size", payoff: "Payoff", game: "Game" };

function drawFilters(f, redraw) {
  const vals = tagValues(f.mixes);
  const sel = (id, label, options, value) =>
    `<label>${label} <select id="${id}">${options.map(([v, t]) => `<option value="${esc(v)}"${v === value ? " selected" : ""}>${esc(t)}</option>`).join("")}</select></label>`;
  $("filters").innerHTML =
    TAG_KEYS.map((k) => sel("f-" + k, TAG_NAMES[k], [["", "all"], ...vals[k].map((v) => [v, v])], view[k] || "")).join(" ") +
    " " + sel("f-group", "Group by", [["", "none"], ...TAG_KEYS.map((k) => [k, TAG_NAMES[k]])], view.group || "");
  for (const k of [...TAG_KEYS, "group"]) {
    $("f-" + k).onchange = (e) => {
      if (e.target.value) view[k] = e.target.value;
      else delete view[k];
      history.replaceState(null, "", location.pathname + location.search + "#" + new URLSearchParams(view));
      redraw();
    };
  }
}

function drawGroups(mixRows, workers) {
  if (!view.group) {
    $("groups").innerHTML = "";
    return;
  }
  const rows = groupMixes(mixRows, workers, view.group).map(
    (g) => `<tr><td>${esc(g.value)}</td><td class=n>${g.mixes}</td><td class=n>${num(g.records)}</td><td class=n>${g.target ? num(g.target) : "-"}</td><td class=n>${num(g.rate)}</td><td class=n>${g.workers}</td><td class=n>${g.stale}</td></tr>`,
  );
  $("groups").innerHTML = `<tr><th>${esc(TAG_NAMES[view.group])}</th><th class=n>Mixes</th><th class=n>Records</th><th class=n>Target</th><th class=n>Per hour</th><th class=n>Workers</th><th class=n>Stale</th></tr>` + rows.join("");
}

function drawMixes(f) {
  const rows = f.mixes.map((m) => {
    const bar = Math.round(100 * (m.share || 0));
    return `<tr><td>${m.id}</td><td>${esc(m.name)}</td><td title="${esc(JSON.stringify(m.tags))}">${esc(tagLabel(m.tags))}</td><td>${esc(m.status)}</td><td class=n>${num(m.records)}</td><td class=n>${m.target ? num(m.target) : "-"}</td>
      <td><div class=bar><i style="width:${bar}%"></i></div> ${pct(m.share)}</td><td class=n>${num(m.rate)}</td><td class=n>${m.etaHours == null ? "-" : num(m.etaHours, 1) + " h"}</td><td class=n>${pct(m.skipRate)}</td></tr>`;
  });
  $("mixes").innerHTML = "<tr><th>Mix</th><th>Name</th><th>Kind</th><th>Status</th><th class=n>Records</th><th class=n>Target</th><th>Progress</th><th class=n>Per hour</th><th class=n>ETA</th><th class=n>Skipped</th></tr>" + rows.join("");
}

function drawWorkers(f) {
  const rows = f.workers.map((w) => {
    const cls = w.stale ? "stale" : w.state === "error" ? "err" : "";
    const why = Object.entries(w.skippedBy).map(([k, v]) => `${k} ${v}`).join(", ");
    const eta = workerEtaHours(w);
    return `<tr class="${cls}" title="${esc(w.lastError)}"><td>${w.mix}</td><td>${esc(tagLabel(w.tags))}</td><td>${w.block}</td><td>${w.slot}/${w.of}</td><td>${esc(w.machine)}</td><td>${esc(w.device)}</td>
      <td>${esc(w.state)}${w.stale ? " (stale)" : ""}</td><td class=n>${num(w.done)}</td><td class=n>${num(w.rate)}</td><td class=n>${eta == null ? "-" : num(eta, 0) + " h"}</td>
      <td class=n title="${esc(why)}">${pct(w.skipRate)}</td><td class=n>${pct(w.errorRate)}</td><td class=n>${w.pending}</td><td>${ago(w.heartbeatAge)}</td><td><code>${esc(w.version)}</code></td></tr>`;
  });
  $("workers").innerHTML = "<tr><th>Mix</th><th>Kind</th><th>Block</th><th>Slot</th><th>Machine</th><th>Device</th><th>State</th><th class=n>Done</th><th class=n>Per hour</th><th class=n>Block ETA</th><th class=n>Skipped</th><th class=n>Upload errors</th><th class=n>Waiting</th><th>Heartbeat</th><th>Version</th></tr>" + rows.join("");
}

function drawRegions(regions) {
  const rows = (regions || []).map((r) => `<tr><td>${esc(r.region)}</td><td class=n>${num(r.cpu)}</td><td class=n>${num(r.gpu)}</td></tr>`);
  $("regions").innerHTML = "<tr><th>Region</th><th class=n>CPU</th><th class=n>GPU</th></tr>" + (rows.join("") || '<tr><td class="sub" colspan=3>None yet.</td></tr>');
}

function drawChecks(c) {
  if (!c) {
    $("checks").innerHTML = '<tr><td class="sub">No re-solve check yet.</td></tr>';
    return;
  }
  const rows = Object.entries(c.mixes || {}).map(([m, x]) => {
    const refused = Object.entries(x.refused || {}).map(([k, v]) => `${esc(k)} ${v}`).join(", ") || "none";
    const worst = (x.worst || []).slice(0, 3).map((w) => `${w.n} (${num(w.diff, 3)})`).join(", ");
    return `<tr><td>${esc(m)}</td><td class=n>${num(x.validated)}</td><td>${refused}</td><td class=n>${num(x.resolved)}</td><td class="n ${x.disagreements ? "bad" : ""}">${num(x.disagreements)}</td><td>${esc(worst)}</td></tr>`;
  });
  $("checks").innerHTML = `<tr><th>Mix</th><th class=n>Validated</th><th>Refused</th><th class=n>Re-solved</th><th class=n>Disagree</th><th>Largest differences (number, share of the pot)</th></tr>${rows.join("")}
    <tr><td colspan=6 class=sub>Checked ${new Date(1000 * c.generated).toISOString().slice(0, 16).replace("T", " ")} UTC with code ${esc(String(c.git || "").slice(0, 12))}</td></tr>`;
}

async function main() {
  const cfg = await getJson("./config.json");
  const mixes = (await getJson("./mixes.json")).mixes;
  const o = oauthVars();
  try {
    if (o.clientId && (await handleRedirect({ search: location.search, clientId: o.clientId, endpoint: o.provider, storage: sessionStorage, fetchFn: fetch.bind(window), now: nowS() }))) {
      history.replaceState(null, "", location.pathname); // the code leaves the address bar
    }
  } catch (e) {
    $("sub").textContent = e.message;
  }
  const token = storedToken(sessionStorage, nowS());
  const reader = new Reader(cfg, fetch.bind(window), token);
  const { access, statuses } = await reader.statuses();
  authBar(cfg, token, access);
  const all = summarize(statuses, mixes, nowS(), cfg.stale_minutes || 30);
  const redraw = () => {
    const f = { ...all, mixes: filterRows(all.mixes, view), workers: filterRows(all.workers, view) };
    drawFilters(all, redraw);
    drawGroups(f.mixes, f.workers);
    drawMixes(f);
    drawWorkers(f);
    drawRegions(all.regions);
  };
  redraw();
  const f = all;
  let checks = null;
  if (cfg.checks_url) checks = await getJson(cfg.checks_url).catch(() => null);
  drawChecks(checks);
  $("sub").textContent = access === "denied" ? "Sign in to read the dataset." : `${cfg.dataset} · ${f.workers.length} workers · ${f.stale} stale · ${f.errors} upload errors · updated ${new Date().toISOString().slice(11, 16)} UTC`;
}

main().catch((e) => ($("sub").textContent = "Error: " + e.message));
setInterval(() => main().catch(() => {}), 5 * 60 * 1000);
