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
resolve(P + 'src/subtree_plan/bounds.rs', [['launches, checked and unchecked', mine], ['a chance node with an 8-bit row', (a, b) => `${a}                    }\n${b}`]]);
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
