# theta-save

theta's own save of a hand solved with the Monte Carlo engine (layer 1, beside theta-preflop, as theta-postflop's own
save is inside that engine; [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)). Depends on theta-preflop only.

| Item | What |
|---|---|
| `Save`, `SavedNode`, `Body`, `DecisionData`, `EndData` | the save model: the hand's settings and state (JSON), the tree and each node's numbers in the engine's store layout |
| `Save::of_solver`, `Save::tree`, `Save::equities`, `is_complete`, `first_street` | a Monte Carlo solver into a save, the tree alone, the state's equities |
| `encode_action`, `decode_action`, `node_data_len` | an action as one 64-bit word, a node's data size (shared by both file formats) |
| `native` | the `.theta` format: zstd-compressed chunks with an index (`write_theta`, `read_theta`, `write_theta_file`, `Index` to read one node at a time); precision `f32` (lossless) or `strategy16` (16-bit strategies, for viewing) |

The model is the content of HRC's `.hrcz` too (`settings` and `state` are HRC's `settings.json` and `state.json`), so
the two formats convert without loss. Everything that reads or writes HRC's files or interprets HRC's settings
(`.hrcz` / `.hrcv`, reading a file of either format, `convert`, a solver from a saved hand, the viewer) is
[theta-hrc](../theta-hrc/README.md), which builds on this crate. Format reference: [docs/reference/solver.md](../../docs/reference/solver.md),
"theta's save format (`.theta`)".

Tests: `cargo test --profile fast-test -p theta-save`; the `.hrcz <-> .theta` round trips are theta-hrc's tests.
