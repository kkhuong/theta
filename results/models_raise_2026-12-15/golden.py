"""Records the pre-corrections build's nash results with player models (no raise corrections),
for the test models::preflop::tests::models_without_corrections_are_bit_identical.
Usage: snake golden.py path/to/theta-of-commit-8849f60  (writes crates/theta-api/tests/data/models_v1.json)
Antes: HU cases BB ante 1bb posted by the big blind before the blind, from the stack (bb_ante_first);
4-handed case 0.125bb from every player (regular), from the stack. Chip EV."""
import json, os, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "..", ".."))
theta = sys.argv[1]
vault = json.load(open(os.path.join(root, "results/models_2026-12-15/e5_vault_population.json")))["profile"]
hu = {"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
      "equity": {"model": "chip_ev"}, "iterations": 150, "full": True,
      "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}}
hu_nolimp = dict(hu, tree={"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [0, 1, 0]})
four = {"stacks": [12, 12, 12, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "equity": {"model": "chip_ev"}, "iterations": 100, "full": True}
cases = {
    "hu_sb_nit": dict(hu, models={"seats": {"SB": "nit"}}),
    # A BB model where the SB can limp fails in that build ("children outweigh the node", fixed in
    # W32), so the BB cases use a tree without the SB's limp.
    "hu_bb_maniac_nolimp": dict(hu_nolimp, models={"seats": {"BB": "maniac"}}),
    "hu_sb_reg_trust": dict(hu, models={"seats": {"SB": "reg"}, "hero": "BB", "trust": 0.7}),
    "hu_bb_vault_nolimp": dict(hu_nolimp, models={"seats": {"BB": vault}}),
    "hu_sb_vault": dict(hu, models={"seats": {"SB": vault}, "hero": "BB", "trust": 0.9}),
    "four_pushfold": dict(four, models={"seats": {"BU": "maniac", "SB": vault}, "hero": "BB", "trust": 0.5}),
}
out = {}
# The same environment as `cargo test` (.cargo/config.toml): HRC compatibility mode, no cache, no tuning.
env = dict(os.environ, THETA_CACHE="off", THETA_COMPAT="hrc", THETA_TUNE="off")
for name, args in cases.items():
    r = subprocess.run([theta, "--json", "call", "nash", json.dumps(args)], capture_output=True, text=True, env=env, check=True)
    j = json.loads(r.stdout)
    out[name] = {"args": args, "nodes": j["nodes"], "ev": j["ev"], "models": j["models"]}
    print(name, len(r.stdout))
path = os.path.join(root, "crates/theta-api/tests/data/models_v1.json")
with open(path, "w") as f:
    json.dump(out, f, separators=(",", ":"))
print(path, os.path.getsize(path))
