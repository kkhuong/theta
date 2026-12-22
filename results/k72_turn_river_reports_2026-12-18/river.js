// Turn and river report data for the design canvas, read from the saved K72 solve (k72_C2.theta) through theta-website MCP.
// Usage: node report.js  -> out_C2/turn_bb.json, turn_btn.json, and river probes; log in out_C2/report_log.txt
const { spawn } = require('child_process'); const fs = require('fs'); const path = require('path');
const OUT = path.join(__dirname, 'out_C2');
const SERVER = process.env.THETA_WEBSITE || path.join(__dirname, '../../target/release/theta-website');
const logf = path.join(OUT, 'report_log.txt');
const log = (s) => { const l = `${new Date().toISOString().slice(11, 19)} ${s}`; console.log(l); fs.appendFileSync(logf, l + '\n'); };
const srv = spawn(SERVER, ['mcp', '--root', OUT], { stdio: ['pipe', 'pipe', 'pipe'], env: { ...process.env, THETA_MEMORY_MB: '6500' } });
srv.stderr.on('data', (d) => fs.appendFileSync(path.join(OUT, 'report_stderr.txt'), d));
let buf = '', id = 0; const waiting = new Map();
srv.stdout.on('data', (d) => { buf += d.toString(); let i; while ((i = buf.indexOf('\n')) >= 0) { const line = buf.slice(0, i); buf = buf.slice(i + 1); if (!line.trim()) continue; let m; try { m = JSON.parse(line); } catch (e) { continue; } if (m.id != null && waiting.has(m.id)) { waiting.get(m.id)(m); waiting.delete(m.id); } } });
const rpc = (method, params) => new Promise((res) => { const k = ++id; waiting.set(k, res); srv.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: k, method, params }) + '\n'); });
async function call(name, args, file) {
  const t0 = Date.now(); log(`call ${name} ${JSON.stringify(args).slice(0, 200)}`);
  const m = await rpc('tools/call', { name, arguments: args }); const s = ((Date.now() - t0) / 1000).toFixed(1);
  if (m.error || m.result?.isError) { log(`ERROR ${name} after ${s}s: ${JSON.stringify(m.error || m.result.content).slice(0, 800)}`); throw new Error(name); }
  const r = m.result.structuredContent ?? JSON.parse(m.result.content[0].text);
  if (file) fs.writeFileSync(path.join(OUT, file), JSON.stringify(r)); log(`done ${name} in ${s}s`); return r;
}
(async () => {
  await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'k72_river', version: '1' } });
  srv.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  await call('postflop_load', { file: 'k72_C2.theta', handle: 'k72' });
  const TURN = process.env.TURN_LINE || 'check, b120, call, 4h, check, bet 55, call';
  const chance = await call('postflop_node', { handle: 'k72', line: TURN, hands: false }, 'river_chance.json');
  const cards = (chance.cards || chance.chance?.cards || []).map((c) => typeof c === 'string' ? c : c.card);
  log(`river cards: ${cards.length}`);
  const out = { turn_line: TURN, bb: {}, btn: {} };
  for (const c of cards) {
    try { out.bb[c] = await call('postflop_node', { handle: 'k72', line: `${TURN}, ${c}`, hands: false }); } catch (e) {}
    try { out.btn[c] = await call('postflop_node', { handle: 'k72', line: `${TURN}, ${c}, check`, hands: false }); } catch (e) {}
  }
  fs.writeFileSync(path.join(OUT, 'river_nodes.json'), JSON.stringify(out));
  log('all done'); srv.kill();
})();
