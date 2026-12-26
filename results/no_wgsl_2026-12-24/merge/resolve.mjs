// Resolves the merge of theta-no-wgsl with theta-preflop-mc-gpu-fixes and theta-fgs-gpu (../README.md, "Merging"). In theta/, on the
// merge with its conflicts, after results/mac_no_wgsl_2026-12-24/merge/resolve.mjs: node results/no_wgsl_2026-12-24/merge/resolve.mjs,
// read git diff, commit. It stops with a message where a branch no longer holds the text it expects.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const load = f => readFileSync(f, 'utf8'), save = writeFileSync;
const once = (s, a, b, f) => { const n = s.split(a).length - 1; if (n !== 1) throw new Error(`${f}: ${n} x ${a.slice(0, 80)}`); return s.replace(a, () => b); };
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
// The side of a conflict that holds the first of `marks` only one side holds.
const side = (...marks) => (w, a, b) => { const m = marks.find(m => a.includes(m) !== b.includes(m)); if (!m) throw new Error('which side? ' + marks); return a.includes(m) ? a : b; };
// 1. The SPIR-V compiler wherever wgpu is built.
for (const f of ['crates/theta-runtime/Cargo.toml', 'crates/theta-preflop/Cargo.toml']) {
  const s = load(f);
  if (!s.includes('"wgpu-spirv"')) save(f, once(s, 'features = ["std", "wgpu"]', 'features = ["std", "wgpu-spirv"]', f));
}
// 2. The device: this branch's gpu_cubecl.rs (from before the merge) has SPIR-V or an error; cubecl_device.rs keeps their f64 probe.
const D = 'crates/theta-runtime/src/cubecl_device.rs', OFF = '#[cfg(not(target_os = "macos"))]\n';
let s = load(D);
if (!s.includes('const NO_SPIRV')) {
  const from = ['crates/theta-postflop/src/gpu_cubecl.rs', D]; // (D: an earlier merge moved it already)
  const ours = ['HEAD', 'MERGE_HEAD'].flatMap(r => from.map(f => { try { return execFileSync('git', ['show', `${r}:theta/${f}`], { encoding: 'utf8', maxBuffer: 1 << 26 }); } catch { return ''; } })).find(x => x.includes('const NO_SPIRV'));
  if (!ours) throw new Error('neither parent has the SPIR-V device');
  const cut = (from, to) => { const a = ours.indexOf(from), b = ours.indexOf(to, a); if (a < 0 || b < 0) throw new Error('gpu_cubecl.rs: ' + from); return ours.slice(a, b); };
  const rule = cut('/// Why a Vulkan device is refused', '/// Whether the adapter [`wgpu_client_minimal`] last chose');
  let make = cut('/// [`wgpu_client_minimal`] and the backend with its compiler', '/// The device a solver run uses');
  // (theta-preflop-mc-gpu-fixes and the goldens branch on it have no f64 probe: the device stays as it is here.)
  if (s.includes('static WGPU_F64')) make = once(make, 'wgpu::Backend::Dx12 => block_on(adapter.request_device(&wgpu::DeviceDescriptor {\n            label: Some("theta cubecl"),\n            required_features: wgpu::Features::empty(),\n            required_limits: adapter.limits(),\n            ..Default::default()\n        }))\n        .map_err(',
    '// Doubles in shaders where the adapter has them (FGS\'s kernel); no other optional feature.\n        wgpu::Backend::Dx12 => plain_if_refused(adapter.features() & wgpu::Features::SHADER_F64, |features| {\n            block_on(adapter.request_device(&wgpu::DeviceDescriptor {\n                label: Some("theta cubecl"),\n                required_features: features,\n                required_limits: adapter.limits(),\n                ..Default::default()\n            }))\n        })\n        .map(|(d, _)| d)\n        .map_err(', 'gpu_cubecl.rs');
  if (s.includes('static WGPU_F64')) make = once(make, '    let setup = cubecl::wgpu::WgpuSetup', '    WGPU_F64.store(device.features().contains(wgpu::Features::SHADER_F64), std::sync::atomic::Ordering::Relaxed);\n    let setup = cubecl::wgpu::WgpuSetup', 'gpu_cubecl.rs');
  s = once(s, '/// Whether the adapter [`wgpu_client_minimal`] last chose', rule + '/// Whether the adapter [`wgpu_client_minimal`] last chose', D);
  const a = s.indexOf('/// [`wgpu_client_minimal`] and the backend'), b = s.indexOf('/// The device a solver run uses');
  if (a < 0 || b < a) throw new Error(D + ': wgpu_client_minimal_backend');
  // What their function notes of the adapter beside its being software (since the merge of 2026-12-24b: an integrated GPU, whose buffers
  // count as the host's memory) stays: replacing the function would drop it without a conflict or an error.
  const notes = [...s.slice(a, b).matchAll(/^    WGPU_(?!SOFTWARE|F64)\w+\.store\([\s\S]*?\);\n/gm)].map(m => m[0]).filter(x => !make.includes(x));
  if (notes.length) make = once(make, '    let adapter = all.swap_remove(pick);\n', notes.join('') + '    let adapter = all.swap_remove(pick);\n', 'gpu_cubecl.rs');
  s = s.slice(0, a) + make + s.slice(b);
  s = s.replace(/\/\/\/ A client of CubeCL's wgpu runtime on a device Theta requests itself[\s\S]*?(?=#\[cfg|pub fn wgpu_client_minimal)/, () => cut('/// A client of CubeCL\'s wgpu runtime on the adapter', OFF + 'pub fn wgpu_client_minimal'));
  s = s.replace(/"wgpu-vulkan" \/ "wgpu-dx12"( \/ "wgpu-metal")?( \/ "wgpu-gl")?/, '"wgpu-vulkan-spirv" / "wgpu-dx12"').replace('else wgpu (Vulkan, DX12) on a device Theta requests with no optional features (`wgpu_client_minimal`)', 'else wgpu (`wgpu_client_minimal`: SPIR-V on Vulkan, WGSL on DX12)');
  save(D, s);
}
{ // Its unit test stays in theta-postflop.
  const G = 'crates/theta-postflop/src/gpu_cubecl.rs', line = 'pub use theta_runtime::cubecl_device::wgpu_client_minimal;\n';
  save(D, load(D).replace('\nfn compiled_as_offered(', '\npub fn compiled_as_offered('));
  const t = load(G);
  if (!t.includes('compiled_as_offered')) save(G, once(t, line, line + '#[cfg(all(test, not(target_os = "macos")))]\nuse theta_runtime::cubecl_device::compiled_as_offered;\n', G));
}
// 3. The preflop kernels do not run on Vulkan before they prove their indices (Monte Carlo's own unit tests still run it on software
// Vulkan; FGS's crash there, so they are refused too).
for (const [f, kernel, at] of [['crates/theta-preflop/src/mc_gpu/cubecl_backend.rs', 'preflop Monte Carlo', '        let (client, info) = device()?;\n'], ['crates/theta-preflop/src/fgs/gpu/cubecl_backend.rs', 'FGS', '        let (client, info) = device()?;\n']]) {
  if (!existsSync(f)) continue;
  const t = load(f);
  if (!t.includes('unproven_refusal')) save(f, once(t, at, at + `        // Remove with the kernel's bounds proof (results/no_wgsl_2026-12-24, "What a proof has to cover").
        if let Some(why) = theta_runtime::device::unproven_refusal("${kernel}", &info.runtime)${kernel === 'FGS' ? '' : '\n            .filter(|_| !cfg!(test))'}
        {
            return Err(format!("{}: {why}", info.text()));
        }
`, f));
}
// 4. The unsafe registry and the launcher.
const U = 'safety/unsafe_sites.toml', R = 'scripts/gpu-cloud/runpod.sh';
save(U, load(U).replace(C, (w, a, b) => side('cubecl_device.rs', 'CubeBuf::arg_wide', 'fgs/gpu/metal.rs', 'CubeBuf::empty')(w, a, b).replace('The launches that take it are CubeCL\'s checked ones.', 'The launches that take it are CubeCL\'s checked ones, which check nothing on SPIR-V: kernels without a bounds proof are refused there (`theta_runtime::device::unproven_refusal`).')));
// (THETA_CODE_MIRROR_PAIR, THETA_PATCH_B64_FILE: main's launcher after the train of 2026-12-24, which does all THETA_CODE_AT did.)
save(R, load(R).replace(C, side('-K - -H', 'THETA_CODE_MIRROR_PAIR', 'THETA_PATCH_B64_FILE')));
for (const f of [U, R, D]) if (load(f).includes('<<<<<<<')) throw new Error(f + ': a conflict is left');
