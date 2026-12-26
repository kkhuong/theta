f="crates/theta-postflop/src/gpu_multiway_plan.rs"; t=open(f).read()
i=t.index("/// `build` for a GPU that holds `working_set` bytes"); j=t.index("/// `build`, with the terminals of a pass valued at once",i)
t=t[:i]+'''/// What a solve keeps on native Metal beside the plan: terminal tables a launch keeps in flight, terminals of one `pairs` launch
/// (tournament payoffs), the floats of the table buffer both use, and the bytes of every buffer together.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) struct Room {
    pub slots: u32,
    pub pair_slots: u32,
    pub tab_floats: usize,
    pub need: u64,
}

#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
impl Plan3 {
    /// The room for this plan with at most `scratch` bytes of tables in flight.
    pub(crate) fn room(&self, scratch: usize) -> Room {
        let per_slot = ((self.term_table_floats() + self.total_floats()) * 4).max(1);
        let terms = self.term.iter().chain(self.fused.iter().flatten()).map(|&(a, b)| b - a).max().unwrap_or(1).max(1) as usize;
        let slots = (scratch / per_slot).clamp(1, terms).min(65535) as u32;
        // `pairs`' slot: four prefix tables, 212 totals, four values per hand (the shader's layout).
        let pair_floats = (4 * self.tabg as usize + 212 + 4 * self.maxn as usize) * self.words();
        let pair_slots = (scratch / (pair_floats * 4)).max(1).min(self.pair_terminals() as usize).min(65535) as u32;
        let own = slots as usize * self.term_table_floats();
        let tab_floats = own.max(pair_slots as usize * pair_floats).max(1);
        Room { slots, pair_slots, tab_floats, need: self.bytes(slots as usize) + 4 * (tab_floats - own) as u64 }
    }
}

/// Why a solve of `need` bytes is refused on a GPU that holds `working_set`.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn too_large(need: u64, working_set: u64) -> String {
    format!("the 3-way GPU solve needs {} MB of GPU memory, over half the GPU's working set ({} MB)", need >> 20, working_set >> 20)
}

/// `build` for a GPU that holds `working_set` bytes, of which a solve takes at most half ([`Plan3::room`]). Terminals at once take
/// more memory (a turn: 396 against 209 MB): a tree too large for that is planned depth by depth before it is refused.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn build_within(game: &Game, df: bool, scratch: usize, working_set: u64) -> Result<Plan3, String> {
    let with = |mut p: Plan3| {
        p.df = df;
        let need = p.room(scratch).need;
        (p, need)
    };
    let (mut p, mut need) = with(build(game)?);
    if need > working_set / 2 && p.fused.is_some() {
        (p, need) = with(build_with(game, false)?);
    }
    if need > working_set / 2 {
        return Err(too_large(need, working_set));
    }
    Ok(p)
}

'''+t[j:]
a=t.index("        let g = crate::gpu_multiway_check::river_growing().game(false);\n        let scratch"); b=t.index('        assert!(fused(by_depth - 1).unwrap_err().contains("over half"));\n',a)
t=t[:a]+'''        // Chip EV, and a tournament payoff, whose pairs' tables count too.
        for g in [crate::gpu_multiway_check::river_growing().game(false), crate::gpu_multiway_pays::turn_mtt().game(false)] {
            let scratch = 256 << 20;
            let bytes = |fuse: bool| build_with(&g, fuse).unwrap().room(scratch).need;
            let (once, by_depth) = (bytes(true), bytes(false));
            assert!(by_depth < once, "{by_depth} and {once}");
            let fused = |half: u64| build_within(&g, true, scratch, 2 * half).map(|p| p.fused.is_some());
            assert_eq!(fused(once), Ok(true));
            assert_eq!(fused(once - 1), Ok(false));
            assert_eq!(fused(by_depth), Ok(false));
            assert!(fused(by_depth - 1).unwrap_err().contains("over half"));
        }
'''+t[b+len('        assert!(fused(by_depth - 1).unwrap_err().contains("over half"));\n'):]
open(f,"w").write(t)
