// theta-website on a free port with a folder of its own, for the checkers. Plain node:http: fetch gives up on an answer
// after five minutes, and a wide flop solve on a busy machine takes longer.
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';

export async function start(bin) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'why-hands-'));
  const server = spawn(bin, ['http', '--addr', '127.0.0.1:0', '--root', root], { env: { ...process.env, THETA_NO_UPDATE_CHECK: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
  const port = await new Promise((ok, no) => {
    let text = '';
    const read = (d) => { text += d; const m = text.match(/http:\/\/127\.0\.0\.1:(\d+)/); if (m) ok(Number(m[1])); };
    server.stdout.on('data', read);
    server.stderr.on('data', read);
    server.on('error', no);
    server.on('exit', (c) => no(new Error(`the server stopped (${c}): ${text}`)));
  });
  const agent = new http.Agent({ keepAlive: true, maxSockets: 1 });
  const post = (op, body) => new Promise((ok, no) => {
    const q = http.request({ agent, host: '127.0.0.1', port, path: `/api/${op}`, method: 'POST', headers: { 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) } }, (r) => {
      const list = [];
      r.on('data', (d) => list.push(d));
      r.on('end', () => ok(Buffer.concat(list).toString()));
      r.on('error', no);
    });
    q.on('error', no);
    q.end(body);
  });
  return {
    url: `http://127.0.0.1:${port}/`,
    async call(op, args) {
      const v = JSON.parse(await post(op, JSON.stringify(args)));
      if (v.error) throw new Error(`${op}: ${v.error}`);
      return { ...v.result, _text: v.text };
    },
    stop() { agent.destroy(); server.removeAllListeners('exit'); server.kill(); fs.rmSync(root, { recursive: true, force: true }); },
  };
}
