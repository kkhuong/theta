// 40bb BTN vs BB SRP (GTOW library MTTGeneral 40.125, ante 0.125bb each from the stack), flop ranges from the
// GTOW fixture's flop root. Report tree (small): flop BB b33 + check, BTN b20 / b33 / b75 after a check, raises
// all-in only; turn and river b75 + all-in. Chips: 1bb = 100.
const fs = require('fs');
const fx = JSON.parse(fs.readFileSync('/Users/kkhuong/Code/theta/fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json', 'utf8'));
const root = fx.nodes['flop root'];
const oop = root.range.find((r) => r.oop_ip === 'OOP'), ip = root.range.find((r) => r.oop_ip === 'IP');
const B20 = (100 * 120 / 610).toFixed(4), B33 = (100 * 200 / 610).toFixed(4);
const spot = {
  pot: Math.round(root.pot * 100), stack: 3770,
  oop_range: { combos: oop.range }, ip_range: { combos: ip.range },
  bets: { oop: { flop: { bet: B33, donk: '', raise: 'a' }, turn: { bet: '75,a', donk: '', raise: 'a' }, river: { bet: '75,a', donk: '', raise: 'a' } },
          ip: { flop: { bet: `${B20},${B33},75`, raise: 'a' }, turn: { bet: '75,a', raise: 'a' }, river: { bet: '75,a', raise: 'a' } } },
  cap: 3, allin_commit: { flop: 0.65, turn: 0.65 }, accuracy: 1.5, max_iterations: 300, memory_mb: 4500
};
const req = { spot, flops: process.argv[2] || 'flops44', threads: 6, estimate_only: process.argv[3] === 'est' };
fs.writeFileSync('req.json', JSON.stringify(req));
console.log('ranges', oop.range.length, ip.range.length, 'pot', spot.pot);
