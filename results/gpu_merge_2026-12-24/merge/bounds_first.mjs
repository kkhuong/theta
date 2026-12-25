// Resolves the merge of theta-preflop-kernel-bounds (it holds theta-fgs-gpu) into a tree that has theta-no-wgsl. In theta/, on the merge
// with its conflicts: node results/no_wgsl_2026-12-24/merge/resolve_bounds.mjs, then results/mac_no_wgsl_2026-12-24/merge/resolve.mjs (it
// keeps wgpu's items out of a Mac build), read git diff, commit. Not resolve.mjs of this folder: it would put the refusal back that goes here.
import { readFileSync, writeFileSync } from 'node:fs';
const load = f => readFileSync(f, 'utf8'), save = writeFileSync;
const once = (s, a, b, f) => { const n = s.split(a).length - 1; if (n !== 1) throw new Error(`${f}: ${n} x ${a.slice(0, 80)}`); return s.replace(a, () => b); };
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
// 1. The device: SPIR-V's, with FGS's f64 probe.
const D = 'crates/theta-runtime/src/cubecl_device.rs', NAME = '/// [`wgpu_client_minimal`] and the backend';
let s = load(D).replace(C, (w, a, b) => {
  if (a.includes('const SWIFTSHADER')) return once(a, NAME, b.slice(0, b.indexOf(NAME)) + NAME, D);
  if (a.includes('try_request_vulkan_device')) return a;
  if (a.includes('host_memory') && b.includes('f64')) return a + b;
  // The guard's read, with the error in one line (theta-gpu-speed-metal-on).
  if (a.includes('device_error') && b.includes('offset_end') && b.includes('format!("CubeCL: {e:?}")')) return b.replace('format!("CubeCL: {e:?}")', 'device_error(&e)');
  throw new Error(`${D}: ${w.slice(0, 200)}`);
});
s = once(s, 'wgpu::Backend::Dx12 => block_on(adapter.request_device(&wgpu::DeviceDescriptor {\n            label: Some("theta cubecl"),\n            required_features: wgpu::Features::empty(),\n            required_limits: adapter.limits(),\n            ..Default::default()\n        }))\n        .map_err(',
  '// Doubles in shaders where the adapter has them (FGS\'s kernel); no other optional feature.\n        wgpu::Backend::Dx12 => plain_if_refused(adapter.features() & wgpu::Features::SHADER_F64, |features| {\n            block_on(adapter.request_device(&wgpu::DeviceDescriptor {\n                label: Some("theta cubecl"),\n                required_features: features,\n                required_limits: adapter.limits(),\n                ..Default::default()\n            }))\n        })\n        .map(|(d, _)| d)\n        .map_err(', D);
s = once(s, '    let setup = cubecl::wgpu::WgpuSetup', '    WGPU_F64.store(device.features().contains(wgpu::Features::SHADER_F64), std::sync::atomic::Ordering::Relaxed);\n    let setup = cubecl::wgpu::WgpuSetup', D);
save(D, s);
// 2. Both preflop kernels have their proof: no refusal on Vulkan (Monte Carlo's came with this branch).
for (const f of ['crates/theta-preflop/src/mc_gpu/cubecl_backend.rs', 'crates/theta-preflop/src/fgs/gpu/cubecl_backend.rs'])
  save(f, load(f).replace(/        \/\/ Remove with the kernel's bounds proof[^\n]*\n        if let Some\(why\) = theta_runtime::device::unproven_refusal\([\s\S]*?\n        }\n/, ''));
// A device the FGS tests make up: this branch's `DeviceInfo` has one field more (no conflict, only the test build fails).
const T = 'crates/theta-preflop/src/fgs/gpu/tests.rs';
save(T, once(load(T), '        software: false,\n        f64,\n', '        software: false,\n        host_memory: false,\n        f64,\n', T));
// 3. The registry of unsafe code, the docs.
const U = 'safety/unsafe_sites.toml';
save(U, load(U).replace(C, (w, a, b) => {
  if (!b.includes('CubeBuf::arg_wide')) throw new Error(`${U}: ${w.slice(0, 200)}`);
  return once(b, "The launches that take it are CubeCL's checked ones.", "The launches that take it are CubeCL's checked ones, which check nothing on SPIR-V and CUDA: every plan and batch is proven on the host first (`gpu_multiway_cubecl::bounds`, `mc_gpu::bounds`, `fgs::gpu::bounds`).", U);
}));
save('docs/reference/solver.md', load('docs/reference/solver.md').replace(C, (w, a, b) => a + '\n' + b));
const P = 'docs/PLATFORMS.md';
save(P, once(load(P), "the 3-way kernel now, the preflop kernels when they merge; what their proofs must cover is\nin results/no_wgsl_2026-12-24.", "the 3-way kernel now. The preflop kernels have their proofs\n(results/preflop_kernel_bounds_2026-12-24).", P));
// 4. CI: FGS in two programs: with SPIR-V one alone can run out of memory maps on lavapipe (Linux allows 65,530).
const Y = '.github/workflows/gpu.yml', cmd = '-p theta-preflop --features gpu-cubecl --lib -- fgs::gpu --nocapture --test-threads 1\n';
let y = load(Y);
const line = y.split('\n').find(l => (l + '\n').endsWith(cmd));
if (!line) throw new Error(Y + ': the FGS step');
const run = line.replace(/^ *run: /, '').replace('fgs::gpu --nocapture --test-threads 1', '');
save(Y, once(y, line + '\n', `        # Two programs: one alone can run out of memory maps on lavapipe (results/preflop_kernel_bounds_2026-12-24).\n        run: |\n          ${run}fgs::gpu --skip fgs::gpu::reference --nocapture --test-threads 1\n          ${run}fgs::gpu::reference --nocapture --test-threads 1\n`, Y));
