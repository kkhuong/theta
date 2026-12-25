// Resolves the merge of theta-mac-no-wgsl with theta-preflop-mc-gpu-fixes and theta-fgs-gpu, in either order (../README.md,
// "Merging"). In theta/, on the merge with its conflicts: node results/mac_no_wgsl_2026-12-24/merge/resolve.mjs, read git diff, commit.
// It stops with a message where a branch no longer holds the text it expects.
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
const load = f => readFileSync(f, 'utf8'), save = writeFileSync;
const once = (s, a, b, f) => { const n = s.split(a).length - 1; if (n !== 1) throw new Error(`${f}: ${n} x ${a.slice(0, 70)}`); return s.replace(a, () => b); };
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
// The side of a conflict that holds `mark` (which side is HEAD depends on the order of the merges).
const side = mark => (whole, a, b) => { if (a.includes(mark) === b.includes(mark)) throw new Error('which side? ' + mark); return a.includes(mark) ? a : b; };
const tables = who => `# CubeCL (${who}), pinned as in theta-postflop. Its runtime depends on the system: wgpu (Vulkan, DX12) off
# macOS, CubeCL's own Metal runtime on macOS, where wgpu is not in the build (scripts/check-mac-gpu.sh; never write
# \`cubecl/wgpu\` in a feature, it applies to every system).
[target.'cfg(not(target_os = "macos"))'.dependencies]
cubecl = { version = "=0.11.4", optional = true, default-features = false, features = ["std", "wgpu"] }

`;
const mac = 'cubecl = { version = "=0.11.4", optional = true, default-features = false, features = ["std", "metal-native"] }\n';
const R = 'crates/theta-runtime/Cargo.toml', P = 'crates/theta-preflop/Cargo.toml', O = 'crates/theta-postflop/Cargo.toml', A = 'crates/theta-api/Cargo.toml', G = 'crates/theta-postflop/src/gpu_cubecl.rs', D = 'crates/theta-runtime/src/cubecl_device.rs';
const M = "[target.'cfg(target_os = \"macos\")'.dependencies]\n";
let s = load(R);
if (s.includes('"cubecl/wgpu"')) {
  s = once(s, `# The CubeCL device (feature \`cubecl\`): pinned as in theta-postflop; rayon fills its upload buffers.\ncubecl = { version = "=0.11.4", optional = true, default-features = false, features = ["std"] }\n`, `# Fills the CubeCL device's upload buffers (feature \`cubecl\`).\n`, R);
  s = once(s, "[target.'cfg(unix)'.dependencies]\n", tables('feature `cubecl`') + "[target.'cfg(unix)'.dependencies]\n", R);
  s = once(s, 'cubecl = ["dep:cubecl", "cubecl/wgpu", "dep:rayon"]', 'cubecl = ["dep:cubecl", "dep:rayon"]', R);
  s = once(s, 'cubecl-metal = ["cubecl", "cubecl/metal-native"]', '# The same as `cubecl` (a Mac build has CubeCL\'s Metal runtime and no other).\ncubecl-metal = ["cubecl"]', R);
  save(R, once(s, M, M + mac, R));
}
s = load(P);
if (s.includes('"cubecl/wgpu"')) {
  s = once(s, 'gpu-cubecl = ["dep:cubecl", "cubecl/wgpu", "theta-runtime/cubecl"]', 'gpu-cubecl = ["dep:cubecl", "theta-runtime/cubecl"]', P);
  s = once(s, 'gpu-cubecl-metal = ["gpu-cubecl", "cubecl/metal-native", "theta-runtime/cubecl-metal"]', 'gpu-cubecl-metal = ["gpu-cubecl"]', P);
  s = s.replace(/# The CubeCL kernel's runtime and device choice[^\n]*\ncubecl = [^\n]*\n\n/, '');
  s = once(s, '[dev-dependencies]\n', tables('feature `gpu-cubecl`') + '[dev-dependencies]\n', P);
  save(P, once(s, M, M + mac, P));
}
s = load(O).replace(C, side('is the same as `gpu-cubecl`'));
if (!s.includes('theta-runtime/cubecl"')) {
  s = once(s, 'gpu-cubecl = ["dep:cubecl", "dep:bytemuck"]', 'gpu-cubecl = ["dep:cubecl", "dep:bytemuck", "theta-runtime/cubecl"]', O);
  s = once(s, 'gpu-cubecl-cuda = ["gpu-cubecl", "cubecl/cuda"]', 'gpu-cubecl-cuda = ["gpu-cubecl", "cubecl/cuda", "theta-runtime/cubecl-cuda"]', O);
}
save(O, s);
s = load(A); s = s.replace(C, (w, x, y) => { const a = side('On a Mac either name')(w, x, y), b = side('theta-preflop/gpu-cubecl')(w, x, y), k = b.split('\n').filter(l => /^gpu-cubecl/.test(l)); return a.split('\n').map(l => { const m = l.match(/^(gpu-cubecl[a-z-]*) =/); return m ? k.find(x => x.startsWith(m[1] + ' =')) : l; }).join('\n'); }); save(A, s);
s = load(G).replace(C, side('theta_runtime::cubecl_device'));
if (!s.includes('pub use theta_runtime::cubecl_device::wgpu_client_minimal;')) {
  s = once(s, 'runtimes, wgpu_client_minimal, AdapterKind', 'runtimes, AdapterKind', G);
  s = once(s, 'pub use theta_runtime::cubecl_device::{client,', '#[cfg(not(target_os = "macos"))] // no wgpu in a Mac build\npub use theta_runtime::cubecl_device::wgpu_client_minimal;\npub use theta_runtime::cubecl_device::{client,', G);
}
save(G, s);
s = load(D).replace(C, side('WGPU_F64'));
{
  // Each wgpu item off macOS only; every step is skipped where it is done already, so either branch may come first.
  const off = '#[cfg(not(target_os = "macos"))]\n';
  const cfg = (item, pad = '') => { const k = s.indexOf(pad + item); if (k < 0 || s.slice(0, k).endsWith(pad + off) || s.slice(0, k).endsWith(pad + off + pad + '#[test]\n')) return; s = s.slice(0, k) + pad + off + s.slice(k); };
  const sub = (a, b) => { if (s.includes(a)) s = once(s, a, b, D); };
  ['fn block_on<', 'pub fn wgpu_client_minimal()', 'static WGPU_SOFTWARE:', 'static WGPU_F64:', 'fn plain_if_refused<', 'fn wgpu_client_minimal_backend()'].forEach(x => cfg(x));
  sub('    /// A driver that lists f64 and refuses it: the plain device postflop\'s kernels had before f64 was asked for.\n    #[test]\n', '    /// A driver that lists f64 and refuses it: the plain device postflop\'s kernels had before f64 was asked for.\n    ' + off + '    #[test]\n');
  cfg('"wgpu" => std::panic', '        ');
  sub('("vulkan", "dx12", "metal", "gl")', '("vulkan", "dx12", "gl")');
  sub(' / "wgpu-metal" / "wgpu-gl"', ' / "wgpu-gl"');
  s = s.replace(/on macOS CubeCL's native Metal runtime\n\/\/\/ \(feature `gpu-cubecl-metal`\), else its wgpu runtime; elsewhere CUDA/, "on macOS CubeCL's native Metal runtime\n/// and nothing else (wgpu is not in a Mac build); elsewhere CUDA");
  s = s.replace(/    let mut v = vec!\[\];\n    if cfg!\(target_os = "macos"\) \{[\s\S]*?    v\.push\("wgpu"\);\n    v\n/, `    if cfg!(target_os = "macos") {\n        vec!["metal"]\n    } else if cfg!(feature = "cubecl-cuda") {\n        vec!["cuda", "wgpu"]\n    } else {\n        vec!["wgpu"]\n    }\n`);
  sub('not(any(feature = "cubecl-cuda", feature = "cubecl-metal"))', 'not(any(feature = "cubecl-cuda", target_os = "macos"))');
  sub('        #[cfg(feature = "cubecl-metal")]\n        "metal"', '        #[cfg(target_os = "macos")]\n        "metal"');
  if (!s.includes('wgpu_refusal(')) s = s.replace(/        other => Err\((format!\([\s\S]*?\n        \))\),\n/, (_, f) => `        other => Err(crate::device::wgpu_refusal("", other, cfg!(target_os = "macos")).unwrap_or_else(|| {\n            ${f}\n        })),\n`);
}
if (/\|\| \(r == "wgpu"/.test(s)) {
  s = s.replace(/\.any\(\|s\| lower\.contains\(s\)\)\s*\|\| \(r == "wgpu"\s*&& WGPU_SOFTWARE\.load\(std::sync::atomic::Ordering::Relaxed\)\);\n/, `.any(|s| lower.contains(s));
                    #[cfg(not(target_os = "macos"))]
                    let software = software
                        || (r == "wgpu"
                            && WGPU_SOFTWARE.load(std::sync::atomic::Ordering::Relaxed));\n`);
}
if (/f64: f64_listed\s*&& \(r != "wgpu"/.test(s)) {
  s = s.replace(/(                    let f64_listed = c[\s\S]*?;\n)/, `$1                    // (The device wgpu made may lack what its adapter lists.)
                    #[cfg(not(target_os = "macos"))]
                    let f64_listed = f64_listed
                        && (r != "wgpu" || WGPU_F64.load(std::sync::atomic::Ordering::Relaxed));\n`);
  s = s.replace(/f64: f64_listed\s*&& \(r != "wgpu"[^\n]*,\n/, 'f64: f64_listed,\n');
}
save(D, s);
