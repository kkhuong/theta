//! The Metal compile cache (feature `gpu`, macOS): compiled shader libraries and their pipelines, kept between
//! solves so that a report, a sweep or a size comparison that solves flop after flop on the GPU compiles each kernel
//! once instead of once per flop.
//!
//! The idea is GTOpen's (github.com/MatthewPDingle/GTOpen, Apache-2.0, 1.55.1, a61bd94a9 "quick-win GPU bundle":
//! keep the GPU context between flops instead of setting it up again). Re-implemented for theta, not copied: GTOpen
//! keeps a CUDA context, its module and its working buffers; on Apple silicon theta's buffers are the game's own
//! arenas (unified memory, `crate::gpu` wraps them without a copy), so there is little to keep but the compiled
//! code: Metal's `newLibraryWithSource` (MSL to AIR) and `newComputePipelineStateWithFunction` (AIR to the GPU's
//! code) are the set-up cost of every `GpuSolver::new` / `SubtreeSolver::new` (measured in
//! results/gtopen_port_2026-12-20).
//!
//! **Where it lives** (theta/CLAUDE.md: anything a long-running process keeps between calls is in a registry of
//! theta-runtime's resource manager, with a limit): the registry `gpu_pipelines`, keyed by the hash of the source and
//! the compile options, at most `THETA_GPU_PIPELINES` entries (default 16), least recently used dropped first, each
//! entry counted at `ENTRY_BYTES`. The subtree kernel compiles one source per tree shape (its threadgroup sizes are
//! `#define`s), the breadth-first kernel one per range size (`PS_MAXH`), so a report over flops of one tree reuses
//! one or two entries. The device itself is the system's (`MTLCreateSystemDefaultDevice` returns the same object
//! every time), so it is not cached here.
//!
//! The same results: a cached pipeline is the same compiled code as a new one (the source and options are the key),
//! so a solve gives the same bits with or without the cache (`tests::cached_pipelines_give_the_same_bits`).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCompileOptions, MTLDevice, MTLLibrary};
use theta_runtime::registry::{self, Limits, Registry};

use crate::gpu::Pipeline;

/// What one entry is counted as in the registry's report: a compiled library and its few pipelines live in the
/// driver's memory, not ours; this is an estimate for `report` (a library of the breadth-first shader is ~100 KB of
/// AIR, its pipelines a few hundred KB of GPU code).
pub const ENTRY_BYTES: u64 = 1 << 20;

/// A compiled library and the pipelines made from it so far, by function name.
pub struct Compiled {
    lib: Retained<ProtocolObject<dyn MTLLibrary>>,
    pipes: Mutex<Vec<(String, Pipeline)>>,
}

impl Compiled {
    /// The pipeline of kernel `name`, made once.
    pub fn pipeline(&self, dev: &ProtocolObject<dyn MTLDevice>, name: &str) -> Result<Pipeline, String> {
        let mut pipes = self.pipes.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, p)) = pipes.iter().find(|(n, _)| n == name) {
            return Ok(p.clone());
        }
        let f = self.lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
        let p = dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))?;
        pipes.push((name.to_string(), p.clone()));
        Ok(p)
    }
}

fn cache() -> &'static Registry<u64, Arc<Compiled>> {
    static R: OnceLock<&'static Registry<u64, Arc<Compiled>>> = OnceLock::new();
    R.get_or_init(|| {
        let max = registry::setting("GPU_PIPELINES", 16) as usize;
        Registry::new("gpu_pipelines", Limits { max_entries: max.max(1), max_bytes: 0, idle: None }).global()
    })
}

/// Whether solves reuse compiled pipelines (`THETA_GPU_PIPELINES=0` turns the cache off: every solve compiles, as
/// before; for the A/B and for a fault hunt).
fn enabled() -> bool {
    registry::setting("GPU_PIPELINES", 16) > 0
}

/// The library compiled from `src` (`fast_math` false: IEEE arithmetic, as the last-iterate and subtree kernels
/// need), from the cache when an entry has the same source and options.
pub fn library(dev: &ProtocolObject<dyn MTLDevice>, src: &str, fast_math: bool) -> Result<Arc<Compiled>, String> {
    let mut h = DefaultHasher::new();
    src.hash(&mut h);
    fast_math.hash(&mut h);
    let key = h.finish();
    if enabled() {
        if let Some(c) = cache().get(&key) {
            return Ok(c);
        }
    }
    let lib = if fast_math {
        dev.newLibraryWithSource_options_error(&NSString::from_str(src), None)
    } else {
        let opts = MTLCompileOptions::new();
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        dev.newLibraryWithSource_options_error(&NSString::from_str(src), Some(&opts))
    }
    .map_err(|e| format!("Metal shader: {}", e.localizedDescription()))?;
    let c = Arc::new(Compiled { lib, pipes: Mutex::new(Vec::new()) });
    if enabled() {
        cache().insert(key, c.clone(), ENTRY_BYTES);
    }
    Ok(c)
}

/// Entries in the cache now (for tests and `theta resources`).
pub fn entries() -> usize {
    cache().len()
}

#[cfg(test)]
mod tests {
    use objc2_metal::MTLCreateSystemDefaultDevice;

    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::{StreetSizes, TreeConfig};
    use crate::Game;

    /// A second library of the same source comes from the cache (the same object), and a solve on cached pipelines
    /// gives the bits of one on new pipelines.
    #[test]
    fn cached_pipelines_give_the_same_bits() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else { return };
        let src = "#include <metal_stdlib>\nusing namespace metal;\nkernel void k(device float *x [[buffer(0)]]) { x[0] = 1.0f; }\n// cache test";
        let a = library(&dev, src, false).unwrap();
        let b = library(&dev, src, false).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        let pa = a.pipeline(&dev, "k").unwrap();
        let pb = b.pipeline(&dev, "k").unwrap();
        assert!(std::ptr::eq(Retained::as_ptr(&pa), Retained::as_ptr(&pb)));
        assert!(entries() >= 1);
        // Two solves of the same river: the second compiles nothing new; both end with the same strategy sums.
        let run = || {
            let mut cfg = TreeConfig { board: parse_board("Ks9d5c2h2d").unwrap(), pot: 20.0, eff_stack: 40.0, ..Default::default() };
            for p in 0..2 {
                cfg.sizes[p][2] = StreetSizes { bet: vec![50.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
            let r = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
            let mut g = Game::new(cfg, [&r, &r]).unwrap();
            let mut s = crate::gpu::GpuSolver::new(&mut g).unwrap();
            s.iterate(20);
            s.finish(&mut g);
            g.exploitability_fast().0
        };
        let before = entries();
        let x = run();
        let mid = entries();
        let y = run();
        assert_eq!(entries(), mid, "the second solve compiled again (entries {before} -> {mid} -> {})", entries());
        assert_eq!(x.to_bits(), y.to_bits());
    }
}
