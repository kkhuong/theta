// New files in an older Theta: plain files must open there and say the same, version 2 files must be refused.
//   node older_program.mjs NEW_THETA NEW_THETA_WEBSITE OLD_THETA WORK_FOLDER
// Writes a file of every shape with the new program (tests/data/saves/make.mjs), and version 2 ones (a trusted read), then opens all with the old.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const [neu, server, old, work] = process.argv.slice(2, 6).map((p) => resolve(p));
const saves = resolve(dirname(fileURLToPath(import.meta.url)), '../../crates/theta-api/tests/data/saves/make.mjs');
const files = `${work}/plain`;
mkdirSync(`${work}/v2`, { recursive: true });
if (!existsSync(files)) execFileSync('node', [saves, neu, files], { stdio: 'inherit' });
// Version 2: a trusted read, and hands that do not learn (Pio's combo_lock_node). Several calls on one spot: through the MCP server.
const spot = { board: 'Kh9h5d2d', pot: 100, stack: 200, oop_range: 'QQ+,AKs,A5s', ip_range: 'QQ+,AKs', bets: { turn: { bet: '66' }, river: { bet: '66' } }, max_iterations: 40, accuracy: 0, threads: 1 };
const calls = [
  ['postflop_solve', { ...spot, handle: 'a' }],
  ['postflop_lock', { handle: 'a', line: 'r:0:c', strategy: { all: [1, 1] }, max_iterations: 40 }],
  ['postflop_trust', { handle: 'a', hero: 'oop', trust: 0.5 }],
  ['postflop_save', { handle: 'a', save: `${work}/v2/trusted-read.theta` }],
  ['postflop_solve', { ...spot, handle: 'b' }],
  ['upi', { handle: 'b', commands: `combo_lock_node r:0 ${Array.from({ length: 1326 }, (_, i) => (i % 3 ? 0 : 1)).join(' ')}` }],
  ['postflop_save', { handle: 'b', save: `${work}/v2/hands-that-do-not-learn.theta` }],
];
const mcp = spawn(server, ['mcp', '--root', work], { stdio: ['pipe', 'pipe', 'ignore'], env: { ...process.env, THETA_CACHE: 'off', THETA_TUNE: 'off' } });
const answers = createInterface({ input: mcp.stdout })[Symbol.asyncIterator]();
/** One call, and its answer before the next (the server works on several at once). */
const ask = async (id, method, params) => {
  mcp.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  for (;;) {
    const a = JSON.parse((await answers.next()).value);
    if (a.id === id) return a;
  }
};
await ask(0, 'initialize', { protocolVersion: '2025-03-26', capabilities: {}, clientInfo: { name: 'check', version: '1' } });
for (const [i, [name, args]] of calls.entries()) {
  const a = await ask(i + 1, 'tools/call', { name, arguments: args });
  if (a.error || a.result?.isError) console.log(`call ${name}: ${JSON.stringify(a.error || a.result.content).slice(0, 400)}`);
}
mcp.kill();
const version = (f) => readFileSync(f).readUInt16LE(8);
const plain = readdirSync(files).filter((f) => f.endsWith('.theta'));
console.log(`${plain.length} .theta files of the new program, versions ${[...new Set(plain.map((f) => version(`${files}/${f}`)))]}`);
try {
  process.stdout.write(execFileSync('node', [saves, '--check', old, files], { encoding: 'utf8' }));
} catch (e) {
  process.stdout.write(e.stdout);
}
for (const f of readdirSync(`${work}/v2`).filter((f) => f.endsWith('.theta'))) {
  const file = `${work}/v2/${f}`;
  let said;
  try {
    execFileSync(old, ['--json', 'call', 'postflop_load', JSON.stringify({ file })], { encoding: 'utf8', stdio: 'pipe', maxBuffer: 1 << 28 });
    said = 'OPENED: wrong';
  } catch (e) {
    said = `refused: ${String(e.stderr || e.stdout).trim().split('\n')[0].slice(0, 300)}`;
  }
  console.log(`version ${version(file)} ${f}: ${said}`);
}
