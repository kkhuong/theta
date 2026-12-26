// Resolves the merge of theta-gpu-speed-1224 with theta-no-wgsl (../README.md, "Merge order"), after the preflop GPU branches or
// without them. In theta/, on the merge with its conflicts: node results/no_wgsl_2026-12-24/merge/resolve_speed.mjs, read git diff,
// commit. What it decides: every plan is proven before its first launch on every CubeCL runtime, 2-way and 3-way (the speed
// branch asked for it on CUDA only at first; for 3-way it does so itself since 1902f9ada), so 3-way is no longer refused on Vulkan for want of a proof; notes say plan-checked.
import { readFileSync, writeFileSync } from 'node:fs';
const load = f => readFileSync(f, 'utf8'), save = writeFileSync, P = 'crates/theta-postflop/';
const once = (s, a, b, f) => { const n = s.split(a).length - 1; if (n !== 1) throw new Error(`${f}: ${n} x ${a.slice(0, 80)}`); return s.replace(a, () => b); };
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
// Each conflict of `f` by the first rule whose mark one side holds: (the side with the mark, the other side) -> text.
const resolve = (f, rules) => save(f, load(f).replace(C, (w, a, b) => {
  for (const [mark, pick] of rules) if (a.includes(mark) !== b.includes(mark)) return a.includes(mark) ? pick(a, b) : pick(b, a);
  throw new Error(`${f}: which side? ${w.slice(0, 200)}`);
}));
const mine = x => x;
const between = (s, from, to, text, f) => { const a = s.indexOf(from), b = s.indexOf(to, a); if (a < 0 || b < 0) throw new Error(`${f}: ${from}`); return s.slice(0, a) + text + s.slice(b); };
resolve(P + 'Cargo.toml', [['vulkan_ab', (a, b) => `${a}required-features = ["gpu-cubecl"]\n\n[[example]]\n${b}`]]);
const G = P + 'src/gpu_cubecl.rs';
resolve(G, [
  ['const PERM_ROWS', (a, b) => a + b],
  ['compiled_as_offered', mine], // the device: this branch's, or cubecl_device.rs's once the preflop branches are in
  ['tests::tampered(plan)', (a, b) => `${b}        #[cfg(test)]\n        let plan = tests::tampered(plan);\n`],
  ['client.name().starts_with("cuda")', (a, b) => b],
  ['never resized (`iterate` remakes', a => a.replace('never resized (`iterate` remakes the value rows at `vrow_len`)', 'never resized (the value rows at `vrow_len`)')],
]);
save(G, between(load(G), "    pub fn checks(&self) -> &'static str {", '    /// Whether the launches skip', `    pub fn checks(&self) -> &'static str {
        if self.unchecked {
            "plan-checked, unchecked launch"
        } else {
            "plan-checked"
        }
    }

`, G));
resolve(P + 'src/subtree_plan/bounds.rs', [['NONE, PERM_ROWS, R8', a => a.replace('FOLD, LOCK', 'FOLD, LEAVES, LOCK')], ['launches, checked and unchecked', mine], ['a chance node with an 8-bit row', (a, b) => `${a}                    }\n${b}`]]);
const M = P + 'src/gpu_multiway_cubecl.rs';
if (!load(M).includes('Every runtime, release builds too')) save(M, once(load(M), `        // CubeCL's CUDA runtime checks no index (0.11.4): a plan with one out of range is refused before any launch.
        if client.name().starts_with("cuda") || cfg!(debug_assertions) {`, `        // CubeCL checks no index on CUDA and on Vulkan's SPIR-V (0.11.4): a plan with one out of range is refused before any launch.
        {`, M));
const R = P + 'src/gpu_multiway_route.rs';
save(R, between(load(R), "            // The 3-way kernel has no proof of its plan's indices here yet", '            Err(e) => Some(e),', `            Ok((client, info)) => crate::gpu_df_cube::df_refusal(&client).map(|why| format!("{}: {why}", info.text())),
`, R));
resolve(P + 'src/gpu_kernel.rs', [['s.checks()', mine]]);
resolve('docs/USAGE.md', [['CubeCL itself checks that on neither', mine]]);
resolve('docs/PLATFORMS.md', [['wgpu on Vulkan (SPIR-V)', mine]]);
const U = 'safety/unsafe_sites.toml';
resolve(U, [['are not relied on', mine]]);
save(U, load(U).replaceAll('gpu_cubecl_wgsl_', 'gpu_cubecl_wgpu_'));
// Its test of the new loop ran WGSL: on Vulkan that is not what solves run.
const T = P + 'src/gpu_cubecl/tests/solves.rs';
let t = load(T).replace(/((?:#\[[^\n]*\n)*)fn gpu_cubecl_wgsl_cut_and_flat_keep_the_bits\(\)/, (w, attrs) => `${attrs.includes('target_os') ? '' : '#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs\n'}${attrs}fn gpu_cubecl_wgpu_cut_and_flat_keep_the_bits()`);
save(T, once(t, 'cut_and_flat_keep_the_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>()', 'cut_and_flat_keep_the_bits::<cubecl::wgpu::WgpuRuntime>()', T));
// Dead-card rivers (in the train of 2026-12-24b) gave the table of hand permutations a seventh row per player. The speed branch's second
// walk has its own copy of that index, which git merges without a conflict: with 6, the second player's rows are the wrong ones in every
// suit-reduced tree.
const F = P + 'src/gpu_cubecl/flat.rs';
if (load(G).includes('const PERM_ROWS')) {
  save(F, once(load(F), '(c.ct as usize) * 6 +', '(c.ct as usize) * PERM_ROWS +', F));
  // Both together, in the test that holds the second walk to the first one's bits.
  const at = '    makes.push(("bunched river".into()';
  save(T, once(load(T), at, '    makes.push(("dead-card rivers, turn".into(), Box::new(|| crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c 4h", false, true))));\n    makes.push(("dead-card rivers, flop, low_memory".into(), Box::new(|| crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c", true, true))));\n' + at, T));
  const S = P + 'src/gpu_subtree.rs';
  resolve(S, [['PERM_ROWS', a => a.replace('#define NUNITS {}\\n', '#define NUNITS {}\\n#define TIERS {}\\n')]]);
}
// The 3-way kernel `tie` (suit twins, on the train) is younger than the speed branch's proof of the 3-way plans, which knows nothing of it.
const B3 = P + 'src/gpu_multiway_cubecl/bounds.rs';
if (load(M).includes('pub fn tie(') && !load(B3).includes('`tie`')) {
  const boards = "    // The boards' tables: strengths of every combo;", tests = "    /// Real plans pass, by depth and fused; each table broken in one entry is refused.";
  let b = once(load(B3), 'compute from `p` is in range. The error names', 'compute from `p` is in range, and `tie`. The error names', B3);
  b = once(b, boards, `    // \`tie\`: decisions, each with a row of the twins' table; a hand copies from a hand of the same player. Many decisions share a row.
    let mut rows = std::collections::HashSet::new();
    for &(a, b) in p.tie_q.iter().chain([&p.tie_all]) {
        of("twins", (a, b), &|v| p.kind[v] == ACTION)?;
        for i in a as usize..b as usize {
            let (q, at) = (p.player[p.list[i] as usize] as usize, p.tpay[i] as usize);
            if rows.insert((q, at)) && p.perm.get(at..at + n[q]).is_none_or(|t| t.iter().any(|&h| h as usize >= n[q])) {
                return fail(format!("decision {}: twins of player {q} at {at} of {}, or a hand of {} or more", p.list[i], p.perm.len(), n[q]));
            }
        }
    }
` + boards, B3);
  b = once(b, tests, `    /// Suit twins' tables (\`tie\`): sound ones pass, each broken in one entry is refused.
    #[test]
    fn a_3way_twin_out_of_range_is_refused() {
        let g = check3::turn_iso().game(false);
        let sound = || plan::build_with(&g, true).unwrap();
        let p = sound();
        assert!(p.tie_all.1 > p.tie_all.0, "no twins in this game");
        own_check(&p, 7).unwrap();
        type Break = fn(&mut Plan3, usize);
        let breaks: [(&str, Break); 4] = [
            ("a twin's hand", |p, i| { let at = p.tpay[i] as usize; p.perm[at] = p.n[p.player[p.list[i] as usize] as usize] }),
            ("a hand of no range", |p, i| { let at = p.tpay[i] as usize; p.perm[at] = plan::NONE }),
            ("a row past the table", |p, i| p.tpay[i] = p.perm.len() as u32 - 1),
            ("a terminal among the decisions", |p, i| p.list[i] = p.list[p.fused.unwrap()[1].0 as usize]),
        ];
        for (what, f) in breaks {
            let mut p = sound();
            let i = p.tie_all.0 as usize;
            f(&mut p, i);
            let e = own_check(&p, 7);
            assert!(e.is_err(), "{what}: not refused");
            eprintln!("{what}: {}", e.unwrap_err());
        }
    }

` + tests, B3);
  save(B3, b);
}
// Nothing of the merge may be left: without the train `scripts/gpu-cloud/runpod.sh` conflicts too, and this script does not know that file.
const { execSync } = await import('node:child_process');
const left = execSync('git diff --name-only --diff-filter=U --relative', { encoding: 'utf8' }).split('\n').filter(f => f && /^(<<<<<<<|>>>>>>>) /m.test(load(f)));
if (left.length) throw new Error(`conflicts left, to be resolved by hand: ${left.join(' ')}`);
