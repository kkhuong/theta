//! How the threads of a kernel are split up, for every kernel of the solvers.

use cubecl::prelude::*;

/// Threads of a workgroup.
const GROUP: u32 = 64;

/// Workgroups for `threads`, in two dimensions, as one holds no more than 65,535.
pub(super) fn groups(threads: usize) -> CubeCount {
    let n = threads.div_ceil(GROUP as usize) as u32;
    let wide = n.min(65_535);
    CubeCount::Static(wide, n.div_ceil(wide), 1)
}

pub(super) fn group() -> CubeDim {
    CubeDim::new_1d(GROUP)
}
