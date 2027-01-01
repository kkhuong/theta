const base = 'http://127.0.0.1:' + (process.env.GTP ?? 3791);
export const ask = async (p, body) => { const r = await fetch(base + p, body && { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }), t = await r.text(); if (!r.ok) throw new Error(`${p}: ${t.slice(0, 300)}`); return JSON.parse(t); };
export const done = async p => { for (;;) { const s = await ask(p); if (s.state !== 'running') { if (s.state !== 'done') throw new Error(`${p} ${s.state} ${s.error ?? ''}`); return s; } await new Promise(r => setTimeout(r, 30)); } };
