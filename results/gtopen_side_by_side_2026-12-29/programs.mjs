// Talking to the two programs. GTOpen: `solve-cli upi` (its documented text interface). Theta: `theta-website mcp`
// (its operations over stdin) for reading, `theta call postflop_solve` for timing.
import { spawn } from 'node:child_process';
import { STREETS } from './spots.mjs';

function lines(program, args, env) {
  const child = spawn(program, args, { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'inherit'] });
  let rest = '', waiting = null; const queue = [];
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', d => {
    const parts = (rest + d).split('\n'); rest = parts.pop();
    for (const p of parts) queue.push(p);
    if (waiting) { const w = waiting; waiting = null; w(); }
  });
  child.on('exit', () => { if (waiting) waiting(); });
  return { child, write: s => child.stdin.write(s + '\n'), async line() {
    while (!queue.length) { if (child.exitCode !== null) throw new Error(`${program} ended`); await new Promise(r => { waiting = r; }); }
    return queue.shift();
  } };
}

export function gtopen(program, env = {}, args = []) {
  const io = lines(program, ['upi', ...args], env);
  const ask = async command => {
    io.write(command); const out = [];
    for (;;) { const l = await io.line(); if (l === 'END') break; out.push(l); }
    if (out[0]?.startsWith('ERROR')) throw new Error(`${command.slice(0, 80)}: ${out[0]}`);
    return out;
  };
  return { ask, pid: io.child.pid, end: () => io.child.stdin.end() };
}
export function gtopenSetup(s, target) {
  const c = [`set_board ${s.board}`, `set_pot ${s.pot}`, `set_eff_stack ${s.stack}`, `set_range OOP ${s.oop}`, `set_range IP ${s.ip}`,
    'set_allin_threshold 100%', 'set_max_raises 10', `set_rake ${s.rake ? `${s.rake[0]}% ${s.rake[1]}` : '0% 0'}`, `set_accuracy ${target}%`];
  for (const st of STREETS) if (s[st]) for (const p of ['OOP', 'IP']) {
    const m = t => t.split(',').map(x => (x === 'a' ? x : `${x}%`)).join(' ');
    c.push(`set_bet_sizes ${p} ${st} bet ${m(s[st][0])}`, `set_bet_sizes ${p} ${st} raise ${m(s[st][1])}`);
  }
  // Theta's "a" turns the street's all-in on for leads into the last aggressor too: give GTOpen that lead
  const first = s.board.length / 2 - 3;
  STREETS.forEach((st, i) => { if (i > first && s[st]?.[0].split(',').includes('a')) c.push(`set_bet_sizes OOP ${st} donk a`); });
  return [...c, 'build_tree'];
}

export function theta(program, env = {}) {
  const io = lines(program, ['mcp'], env); let id = 0;
  const rpc = async (method, params) => {
    const n = ++id; io.write(JSON.stringify({ jsonrpc: '2.0', id: n, method, params }));
    for (;;) { const l = await io.line(); let m; try { m = JSON.parse(l); } catch { continue; } if (m.id === n) { if (m.error) throw new Error(JSON.stringify(m.error)); return m.result; } }
  };
  return { pid: io.child.pid, start: () => rpc('initialize', { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'compare', version: '1' } }),
    async call(name, args) { const r = await rpc('tools/call', { name, arguments: args }); const t = r.content.map(c => c.text).join('\n'); if (r.isError) throw new Error(t.slice(0, 400)); return r.structuredContent ?? JSON.parse(t); },
    end: () => io.child.stdin.end() };
}
export function thetaCall(s, target, more = {}) {
  const bets = {}; for (const st of STREETS) if (s[st]) bets[st] = { bet: s[st][0], raise: s[st][1], donk: '' };
  return { board: s.board, pot: s.pot, stack: s.stack, oop_range: s.oop, ip_range: s.ip, bets, cap: 10, chip_unit: 0.0001, bunching: 'none',
    device: 'cpu', cache: false, accuracy: target, accuracy_of: 'mean gain', max_iterations: 20000,
    ...(s.rake ? { rake: { fraction: s.rake[0] / 100, cap: s.rake[1] } } : {}), ...more };
}
