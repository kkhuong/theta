//! The CubeCL solver's plan, shape and bounds proof (split from gpu_cubecl.rs, 2026-12-22).

use theta_runtime::error::Error;
use theta_runtime::err;
use super::*;

/// The plan of `game` (after `subtree_plan::prepare`; `order` its pre-order) and exact bunching's tables, a
/// terminal's board matrix in its record's `roff` (unused by terminals otherwise).
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_of(game: &Game, order: &[subtree_plan::Flat], units: Option<usize>, cap: usize, li: bool, parallel: Option<usize>, tier: Option<(usize, usize)>, row: usize) -> Result<(Plan, Option<subtree_plan::BunchingTables>), Error> {
    let mut plan = Plan::build(game, order, PlanOptions { units, cap, arena_offsets: false, li, rows8: true, fp8_arena_offsets: false, rows16: true, parallel, tier, row })?;
    let bun = subtree_plan::bunching_tables(game, order, &plan)?;
    if let Some(b) = &bun {
        for (g, &m) in plan.nodes.iter_mut().zip(&b.term_mat) {
            if m != u32::MAX {
                g.roff = m;
            }
        }
    }
    Ok((plan, bun))
}

/// The kernel's shape for `plan` with `tg` threads of `hpt` hands, `nb` sets of sweep rows, `ncap` cached records, the
/// split terminal sums or f32 (`split`).
#[allow(clippy::too_many_arguments)]
pub(super) fn shape_of(plan: &Plan, bx: bool, tg: usize, hpt: usize, nb: usize, plane: bool, ncap: usize, poison: bool, split: bool, probe: u32, flat: bool) -> Shape {
    let maxh = plan.maxh;
    // The levels and the actions exact, not rounded up to share kernels between trees: larger arrays cost `flat` 8 to 41 %
    // on an RTX 4090 (results/gpu_speed_2026-12-24).
    let sweep = sweep_floats(maxh, split);
    let parts = (tg / 52).max(1);
    Shape {
        tg,
        hpt,
        maxh,
        amax: plan.amax,
        dmax: plan.depth + 2,
        nb,
        sweep,
        parts,
        nct: 52 * parts,
        ng: tg.div_ceil(32),
        li: plan.li,
        // Levels below a walk's start (a unit root, or the top tree's root), as the native kernel's DREL.
        levels: plan.drel,
        plane,
        nsg: tg / 32,
        ncb: 52usize.div_ceil((tg / 32).max(1)),
        ncap,
        wrows: nb * sweep / maxh.max(1),
        locks: !plan.lk.is_empty(),
        poison,
        r8: !plan.sc8.is_empty(),
        bx,
        mq: !plan.mq.is_empty(),
        r16: !plan.sc16.is_empty(),
        stoch: crate::tree::stochastic_mode() as u32 | (crate::tree::exact_dither() as u32) << 2,
        mr: mirrored(plan),
        split,
        probe,
        flat,
        cards: plan.topt.iter().any(|g| g.kp & LEAVES != 0),
    }
}

/// Whether `plan` is a reduced tree's (`Shape::mr`): left-out cards at chance nodes (`mir`) or orbits at decisions
/// (`orb`; a reduced tree without chance nodes still keeps its strategy symmetric through them).
pub(super) fn mirrored(plan: &Plan) -> bool {
    !plan.mir.is_empty() || !plan.orb.is_empty()
}

/// `bounds::check` for the CubeCL kernel's shape (and its sweep rows' length, which the shape derives from `maxh`).
pub(super) fn check(plan: &Plan, s: &Shape, bun: Option<&subtree_plan::BunchingTables>, lens: bounds::Lens) -> Result<(), Error> {
    if s.sweep != sweep_floats(s.maxh, s.split) || s.nct != 52 * s.parts || s.wrows * s.maxh.max(1) > s.nb * s.sweep {
        return Err(err!("the CubeCL kernel's bounds: shape {s:?}"));
    }
    // The split sums' second halves: `sweep_floats` gives them `lo_at` floats after the first ones' `lo_at`, and `t1`, `g`
    // and `ctot` are doubled (`halves`), so a second half is in range where its first is. `split_unit` puts one float of
    // each thread there.
    if s.split && s.tg > s.lo_at() {
        return Err(err!("the CubeCL kernel's bounds: {} threads in a second half of {} floats", s.tg, s.lo_at()));
    }
    let l = bounds::Limits { tg: s.tg, hpt: s.hpt, maxh: s.maxh, amax: s.amax, dmax: s.dmax, levels: s.levels, li: s.li, r8: s.r8, r16: s.r16, bx: s.bx, mq: s.mq, locks: s.locks, metal_layout: false };
    bounds::check(plan, &l, bun, lens)
}

/// The buffers' lengths a launch binds for `plan` (`fp8` u32 words, `sc8` floats, `bmat` floats as uploaded: exact
/// bunching's matrices or `Plan::mq`).
pub(super) fn lens_of(plan: &Plan, fp8: usize, sc8: usize, bmat: usize) -> bounds::Lens {
    bounds::Lens { regrets: plan.entries.max(1), ssum: if plan.li { 4 } else { plan.entries.max(1) }, vrow: (plan.slots as usize * plan.maxh).max(4), fp8, sc8, bmat }
}

