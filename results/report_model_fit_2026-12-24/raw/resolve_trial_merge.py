#!/usr/bin/env python3
"""Resolves the merge of theta-report-model-fit with theta-dead-rivers-test-bars-1223 (e091e7a8, which holds the train of
2026-12-24). In theta/, with the conflicts in the working tree:  python3 results/report_model_fit_2026-12-24/raw/resolve_trial_merge.py
Then record the ops_json golden again (GOLDEN_UPDATE=1 GOLDEN_FILTER=ops_json cargo test -p theta-cli --test golden_cli)."""
import re, subprocess
def hunks(p, choose):
    s = open(p).read()
    s, n = re.subn(r"<<<<<<< [^\n]*\n(.*?)=======\n(.*?)>>>>>>> [^\n]*\n", lambda m: choose(m.group(1), m.group(2)), s, flags=re.S)
    open(p, "w").write(s); print(p, n)
def edit(p, pairs):
    s = open(p).read()
    for a, b in pairs:
        assert s.count(a) == 1, (p, s.count(a), a)
        s = s.replace(a, b)
    open(p, "w").write(s)
SPOTS, STORAGE = "crates/theta-study/src/spots.rs", "crates/theta-study/src/spots/storage.rs"
# This branch's hunks: the tree is set up in set_up_tree, the storage chosen in storage::plan.
hunks(SPOTS, lambda ours, theirs: ours)
edit(SPOTS, [
    ("    e.set_unmerged_estimate(bunching.is_some() || !merges);\n", ""),
    ("    e.set_isomorphic_build(isomorphic);\n    e.set_defer_v4_payload(fast);\n", """    e.set_isomorphic_build(isomorphic);
    // Dead-card rivers: as the device asked for allows, or as the save being opened has them (its rows only fit that
    // tree; a kernel that does not take them builds them out when it starts, so the estimate counts that tree). Not
    // where a player model goes on afterwards: the nodelocks would build the merged rivers again, both trees at once.
    let merges = device::merges_dead_rivers(&device::requested_device(a.device.as_deref())) && storage::after() == storage::After::Any;
    e.set_dead_rivers(Some(a.dead_rivers.unwrap_or(merges)));
    e.set_unmerged_estimate(!merges || a.bunching.as_ref().is_some_and(|b| !b.is_null()));
    e.set_defer_v4_payload(fast);
"""),
    ("    let count = if isomorphic { &est.count_isomorphic } else { &est.count };\n", """    // The compact storage does not merge dead-card rivers.
    let count_of = |compact: bool| if isomorphic && compact { &est.count_isomorphic_unmerged } else if isomorphic { &est.count_isomorphic } else { &est.count };
"""),
    ("storage::parts(count,", "storage::parts(count_of(compact),")])
edit(STORAGE, [
    ("let compact_avg_bytes = memory(count,", "let compact_avg_bytes = memory(if isomorphic { &est.count_isomorphic_unmerged } else { count },"),
    # The train's new variants (dcfr-g3, dcfr-g4) let regrets go below 0 too: its test, not the old list.
    ("!matches!(CfrVariant::parse(v)?, CfrVariant::Dcfr | CfrVariant::DcfrPf | CfrVariant::Linear)", "CfrVariant::parse(v)?.clips_regrets()")])
# USAGE: their new paragraph, this branch's heading of the next one.
hunks("docs/USAGE.md", lambda ours, theirs: theirs[:theirs.index('**`storage: "compact_avg"`**')] + ours)
subprocess.run(["git", "checkout", "--theirs", "--", "crates/theta-cli/tests/golden/ops_json.txt"], check=True)
