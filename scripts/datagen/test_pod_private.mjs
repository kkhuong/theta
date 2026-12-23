// Runs the pod's secret check against a local mock Hub (node only; the snake test_pod_check.sn covers the same
// script with more cases): a private dataset passes, a public one fails unless THETA_DATAGEN_ALLOW_PUBLIC=1, and
// the token is never printed.   node scripts/datagen/test_pod_private.mjs
import http from "node:http";
import { spawnSync, spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const POD = join(dirname(fileURLToPath(import.meta.url)), "../gpu-cloud/datagen_pod.sh");
const TOKEN = "hf_" + "mockTOKEN123456789";
let isPrivate = true;
const srv = http.createServer((req, res) => {
  const send = (c, b) => { res.writeHead(c, { "content-type": "application/json" }); res.end(JSON.stringify(b)); };
  if (req.headers.authorization !== `Bearer ${TOKEN}`) return send(401, {});
  if (req.url === "/api/whoami-v2") return send(200, { name: "owner", auth: { accessToken: { fineGrained: { scoped: [{ entity: { type: "dataset", name: "owner/data" }, permissions: ["repo.write"] }] } } } });
  if (req.url === "/api/datasets/owner/data/tree/main") return send(200, [{ path: "README.md" }]);
  if (req.url === "/api/datasets/owner/data") return send(200, { id: "owner/data", private: isPrivate });
  send(404, {});
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const endpoint = `http://127.0.0.1:${srv.address().port}`;
const run = (extra = {}) => new Promise((resolve) => {
  const p = spawn("bash", [POD, "--check-secret"], { env: { PATH: process.env.PATH, HOME: process.env.HOME || "/tmp", HF_ENDPOINT: endpoint, HF_DATASET: "owner/data", HF_TOKEN: TOKEN, ...extra } });
  let out = ""; p.stdout.on("data", (d) => (out += d)); p.stderr.on("data", (d) => (out += d));
  p.on("close", (code) => resolve({ code, out }));
});
let r = await run();
assert.equal(r.code, 0, r.out);
assert.match(r.out, /PASS private: owner\/data is a private dataset/);
assert.ok(!r.out.includes(TOKEN), "token printed");
isPrivate = false;
r = await run();
assert.notEqual(r.code, 0, r.out);
assert.match(r.out, /FAIL private: owner\/data is not private/);
r = await run({ THETA_DATAGEN_ALLOW_PUBLIC: "1" });
assert.equal(r.code, 0, r.out);
assert.match(r.out, /PASS private: .*PUBLIC/);
srv.close();
console.log("ok: test_pod_private");
