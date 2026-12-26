// Resolves the merge of theta-3way-icm-gpu 82733e9df (tournament payoffs on the 3-way kernels; it refuses bunching) into the tree that has
// theta-no-wgsl and theta-gpu-speed-1224. In theta/, on the merge with its conflicts: node results/no_wgsl_2026-12-24/merge/resolve_3way_icm.mjs,
// read git diff, commit. Not theta-3way-icm-bunching: it holds theta-bunching-default. What it adds: the proof that the new kernel
// `pairs` stays inside its buffers (the branch is older than the 3-way proof), with broken plans in the tests.
import { readFileSync, writeFileSync } from 'node:fs';
const load = f => readFileSync(f, 'utf8'), save = writeFileSync, P = 'crates/theta-postflop/';
const once = (s, a, b, f) => { const n = s.split(a).length - 1; if (n !== 1) throw new Error(`${f}: ${n} x ${a.slice(0, 80)}`); return s.replace(a, () => b); };
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
// Each conflict of `f` by the first rule whose mark its text holds; every rule used once.
const resolve = (f, rules) => {
  const left = new Set(rules.map(r => r[0]));
  save(f, load(f).replace(C, (w, a, b) => {
    for (const [mark, pick] of rules) if (left.has(mark) && w.includes(mark)) { left.delete(mark); return pick(a, b); }
    throw new Error(`${f}: which side? ${w.slice(0, 200)}`);
  }));
  if (left.size) throw new Error(`${f}: not met: ${[...left]}`);
};
const O = 'crates/theta-cli/tests/golden/ops_json.txt'; // to be recorded again
save(O, load(O).replace(C, (w, a) => a));
resolve(P + 'examples/gpu3_common/mod.rs', [['let pays =', (a, b) => a.slice(0, a.indexOf('    let payoff =')) + b.slice(b.indexOf('    let pays ='))]]);
resolve(P + 'examples/gpu3_cubecl_bench.rs', [
  ['fn race(', (a, b) => a + '}\n\n' + b],
  ['one iteration a call', (a, b) => a + b.slice(b.indexOf('    if env("HASH")')).replace('gpu_iters + 1', '2 * gpu_iters + 1')],
  ['gpu profile', (a, b) => b.replaceAll('{:.4} s', '{:.6} s')],
]);
resolve(P + 'src/gpu_multiway.rs', [
  ['fn from_plan(', (a, b) => `        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let p = plan::build_within(game, df > 0, SCRATCH_BYTES, dev.recommendedMaxWorkingSetSize() as u64)?;
` + b.slice(b.indexOf('        Self::from_plan(game, p)'))],
  ['let pair_floats =', () => `        let plan::Room { slots, pair_slots, tab_floats, need } = p.room(SCRATCH_BYTES);
        let limit = dev.recommendedMaxWorkingSetSize() as u64;
        if need > limit / 2 {
            return Err(plan::too_large(need, limit));
        }
`],
  ['&self.tie]', (a, b) => '                pair_slots: self.pair_slots,\n' + a + '                pairs: self.pairs.as_ref(),\n'],
  ['[&\'a Pipeline; 7]', (a, b) => '    pair_slots: u32,\n' + a + '    pairs: Option<&\'a Pipeline>,\n'],
]);
{
  const f = P + 'src/gpu_multiway.rs';
  save(f, once(load(f), '        let (p, slots) = plan::build_within(game, df > 0, SCRATCH_BYTES, dev.recommendedMaxWorkingSetSize() as u64)?;\n', '', f));
}
const M = P + 'src/gpu_multiway_cubecl.rs';
resolve(M, [
  ['a buffer without room', a => a.replace('slots, tg:', 'slots, pair_slots, tg:')],
  ['fn df_off()', (a, b) => b.slice(0, b.indexOf('/// The runtimes to test')) + a],
]);
resolve(P + 'src/gpu_multiway_plan.rs', [['let tied =', (a, b) => a + '    }\n' + b]]);
resolve(P + 'src/lib.rs', [['mod gpu_multiway_pays', (a, b) => a + b]]);
resolve('docs/PLATFORMS.md', [['`Plan3::fused`', (a, b) => {
  const cut = b.indexOf('- **ICM, bounties, FGS**');
  const auto = 'Chip EV only: ICM, bounties and FGS stay on\n  the CPU under `auto`';
  if (cut < 0 || !b.includes(auto)) throw new Error('docs/PLATFORMS.md: the text on ICM');
  return once(a, 'the minimum was not changed.\n', 'the minimum was not changed.\n  ' + b.slice(b.indexOf('Chip EV only:'), cut), 'docs/PLATFORMS.md').replace('rank table, terminal tables)', 'rank table, terminal tables, suit twins, the pairs of opponents\' hands)') + b.slice(cut);
}]]);
resolve('docs/design/gpu_multiway_2026-12-21.md', [['kept equal by `tie`', (a, b) => {
  const icm = b.indexOf('- **ICM, bounties, FGS**'), not = '- **Not built**: nodelocking, tournament payoffs, 16-bit rows';
  return once(a, not, b.slice(icm, b.indexOf('- **Not built**')) + '- **Not built**: nodelocking, 16-bit rows', 'the design note');
}]]);
// The train's CPU showdowns got a route of their own for a traverser that has folded (`Route::Folded`, before part of `General`). Its payoff
// depends on the opponents' order too: left out, the compiler is content, CubeCL refuses those games (`one_class_payoffs`), and the native Metal kernel, which has no such check, would value them wrongly.
const N = P + 'src/gpu_multiway_plan.rs';
save(N, once(once(load(N), 'Route::Semi | Route::General)', 'Route::Semi { .. } | Route::Folded { .. } | Route::General)', N), '        fn down(&mut self, _: &Params) {}\n        fn term(', '        fn down(&mut self, _: &Params) {}\n        fn tie(&mut self, _: &Params) {}\n        fn term(', N));
// The proof. `tab` is the larger of the terminals' tables and the pairs'.
save(M, once(load(M), 'tab: slots as usize * table_floats, row: maxn', 'tab: tab_floats, pair_slots: pair_slots as usize, row: maxn', M));
const B = P + 'src/gpu_multiway_cubecl/bounds.rs';
let b = load(B);
b = once(b, 'and `tie`. The error names', '`tie` and `pairs`. The error names', B);
b = once(b, '    pub row: usize,\n', '    pub row: usize,\n    /// Terminals of one `pairs` launch at most.\n    pub pair_slots: usize,\n', B);
b = once(b, "//! chunks), local arrays", "//! chunks; `pairs`: 212 totals and 2 x 32 chunks), local arrays", B);
b = once(b, "    // The boards' tables: strengths of every combo;", `    // \`pairs\`: terminals, their payoffs' weights, their boards; four prefix tables and four values a hand in each slot. What it reads of a
    // board is what the terminals read (below): a hand's rank row in either opponent's table, card segments, strengths of combos.
    for &(a, b) in p.pair.iter().flatten() {
        of("pair", (a, b), &|v| p.kind[v] == TERM)?;
        for i in a as usize..b as usize {
            if (p.tpay[i] as usize * 3 + 3) * super::plan::PAIR_WORDS > p.ptab.len() || p.tctx[i] as usize >= nctx {
                return fail(format!("pair terminal {}: payoff {} of {}, board {} of {nctx}", p.list[i], p.tpay[i], p.ptab.len() / (3 * super::plan::PAIR_WORDS), p.tctx[i]));
            }
        }
    }
    if p.pair_terminals() > 0 && (own.pair_slots == 0 || own.tab < own.pair_slots * super::pairs::slot_values(p.tabg, p.maxn) * p.words()) {
        return fail(format!("{} floats of tables for the pairs of {} terminals", own.tab, own.pair_slots));
    }
    // The boards' tables: strengths of every combo;`, B);
// The tests' own tables: room for seven terminals' pairs too.
b = once(b, '        let tab = slots * (p.tabg + 53) as usize * 3 * p.words();\n', '        let tab = slots * ((p.tabg + 53) as usize * 3).max(super::super::pairs::slot_values(p.tabg, p.maxn)) * p.words();\n', B);
b = once(b, 'gstr: &gstr, slots, tab, row: p.maxn as usize,', 'gstr: &gstr, slots, tab, pair_slots: slots, row: p.maxn as usize,', B);
b = b.replaceAll('gstr: &gstr, slots: 7, tab, row: p.maxn as usize,', 'gstr: &gstr, slots: 7, tab, pair_slots: 7, row: p.maxn as usize,');
b = once(b, 'gstr, slots: 7, tab, row, regrets,', 'gstr, slots: 7, tab, pair_slots: 7, row, regrets,', B);
b = once(b, "    /// Suit twins' tables (`tie`)", `    /// The pairs' tables under tournament payoffs: sound ones pass, each broken in one entry is refused.
    #[test]
    fn a_3way_pair_out_of_range_is_refused() {
        let g = crate::gpu_multiway_pays::turn_mtt().game(false);
        let sound = || plan::build_with(&g, true).unwrap();
        let p = sound();
        assert!(p.pair_terminals() > 0, "no pairs in this game");
        own_check(&p, 7).unwrap();
        type Break = fn(&mut Plan3, usize);
        let breaks: [(&str, Break); 5] = [
            ("a decision among the pairs", |p, i| p.list[i] = 0),
            ("a node", |p, i| p.list[i] = p.nodes),
            ("a payoff", |p, i| p.tpay[i] = (p.ptab.len() / 15) as u32),
            ("a board", |p, i| p.tctx[i] = (p.ctxs.len() / 3) as u32),
            ("a list's end", |p, _| p.pair[2].last_mut().unwrap().1 = p.list.len() as u32 + 1),
        ];
        for (what, f) in breaks {
            let mut p = sound();
            let i = p.pair.iter().flatten().find(|r| r.1 > r.0).unwrap().0 as usize;
            f(&mut p, i);
            let e = own_check(&p, 7);
            assert!(e.is_err(), "{what}: not refused");
            eprintln!("{what}: {}", e.unwrap_err());
        }
        // A table one float short, and no slot at all.
        let (rank, rank_base, gstr) = rank_table(&p).unwrap();
        let (tab, len) = (7 * super::super::pairs::slot_values(p.tabg, p.maxn) * p.words(), p.state_len as usize);
        let run = |tab: usize, pair_slots: usize| check(&p, &Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, slots: 1, tab, pair_slots, row: p.maxn as usize, regrets: len, ssum: len });
        run(tab, 7).unwrap();
        assert!(run(tab - 1, 7).is_err() && run(tab, 0).is_err());
    }

    /// Suit twins' tables (\`tie\`)`, B);
save(B, b);
// Tournament payouts with bunching: each side right alone, wrong together once. This kernel has no weights: refused, with the reason,
// until theta-3way-icm-bunching (its merge replaces these two tests by its own against the CPU).
const W = P + 'src/gpu_multiway_route.rs';
save(W, once(load(W), "    /// `gpu` runs on this build's backend, `auto` there from its measured minimum;", `    /// Bunching, under ICM and in chips: every way to the GPU refuses it before it asks for a device, and the answer is the CPU's with
    /// the weights in it (they move it), never a GPU's without them.
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
    fn bunching_is_never_solved_without_its_weights() {
        use crate::{gpu_multiway_check::river_wide, gpu_multiway_pays::river_icm};
        // Folded hands with fewer aces and kings than random ones.
        let rho = |dead: u64| 1.0 / (1.0 + (dead >> 44).count_ones() as f64);
        let guard = crate::convergence::GuardConfig::for_last_iterate(false);
        let p = Plan { iterations: 20, every: 20, target_pct: 0.0, stop_at_target: false, pot: 12.0, mccfr_samples: 0, unlock_at: vec![], guard };
        for (name, spot) in [("ICM", river_icm as fn() -> crate::gpu_multiway_check::Spot), ("chips", river_wide)] {
            let make = |bunched: bool| {
                let mut g = spot().game(false);
                if bunched {
                    g.set_bunching(3, &rho);
                }
                g
            };
            let run = |bunched: bool, device: Device| solve(&mut make(bunched), &p, device, &mut || Ok(make(bunched)), &mut |_| {});
            let (cpu, plain) = (run(true, Device::Cpu).unwrap(), run(false, Device::Cpu).unwrap());
            assert_ne!(cpu.outcome.ev, plain.outcome.ev, "{name}: the weights should move this spot");
            for device in [Device::Gpu, Device::Auto] {
                let r = run(true, device).unwrap();
                assert!(r.backend == "cpu" && r.note.as_deref().unwrap().contains("bunching"), "{name} {device:?}: {} {:?}", r.backend, r.note);
                assert_eq!(r.outcome.ev, cpu.outcome.ev, "{name} {device:?}");
            }
            assert!(run(true, Device::GpuOnly).err().unwrap().contains("bunching"), "{name}");
            let g = make(true);
            assert!(start(&g).err().unwrap().contains("bunching"), "{name}");
            assert!(crate::gpu_multiway_plan::build(&g).err().unwrap().contains("bunching"), "{name}: the plan every kernel is built from");
            if let Ok((client, _)) = crate::gpu_cubecl::device() {
                let built = crate::gpu_multiway_cubecl::GpuMultiwayCubecl::with_options(client, &g, false);
                assert!(built.err().unwrap().contains("bunching"), "{name}: the kernel itself");
            }
        }
    }

    /// \`gpu\` runs on this build's backend, \`auto\` there from its measured minimum;`, W));
const A = 'crates/theta-api/tests/gpu_multiway_payoffs.rs';
save(A, once(load(A), "/// A turn tree above `auto`'s smallest", `/// Tournament payouts with bunching, through the operation: the CPU's answer with the weights and the reason, an error under
/// \`gpu_only\`; never a solve that left the weights out.
#[test]
fn tournament_payoffs_with_bunching_stay_on_the_cpu() {
    let ask = |equity: &Value, device: &str, bunched: bool| {
        let mut a = spot(equity, device);
        a["iterations"] = json!(50);
        a["check_every"] = json!(50);
        if bunched {
            a["bunching"] = json!({"default": "8max", "in_pot": ["CO", "SB", "BB"], "depth_bb": 40});
        }
        theta_api::call("postflop_solve_multiway", &a).map(|r| r.json)
    };
    let evs = |r: &Value| (0..3).map(|p| r["players"][p]["ev"].as_f64().unwrap()).collect::<Vec<_>>();
    for (name, equity) in models() {
        let (cpu, plain) = (ask(&equity, "cpu", true).unwrap(), ask(&equity, "cpu", false).unwrap());
        assert_ne!(evs(&cpu), evs(&plain), "{name}: the weights should move this spot");
        for device in ["gpu", "auto"] {
            let r = ask(&equity, device, true).unwrap();
            assert!(r["run"]["device"] == "cpu" && r["run"]["device_note"].as_str().unwrap().contains("bunching"), "{name} {device}: {}", r["run"]);
            assert_eq!(evs(&r), evs(&cpu), "{name} {device}");
        }
        let e = ask(&equity, "gpu_only", true).unwrap_err();
        assert!(e.contains("bunching"), "{name}: {e}");
    }
}

/// A turn tree above \`auto\`'s smallest`, A));
